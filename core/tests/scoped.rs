// SPDX-License-Identifier: GPL-3.0-or-later
#![cfg(target_os = "linux")]
use gc_files_core::scoped::{CopyReceipt, ScopedRoot};
use std::{
    fs,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};
static NEXT: AtomicUsize = AtomicUsize::new(0);
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        loop {
            let p = std::env::temp_dir().join(format!(
                "gc-files-scoped-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&p) {
                Ok(()) => return Self(p),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("{e}"),
            }
        }
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[test]
fn copies_bytes_without_touching_source() {
    let t = Fixture::new();
    fs::create_dir(t.0.join("nested")).unwrap();
    fs::write(t.0.join("nested/source"), b"synthetic\0bytes").unwrap();
    let root = ScopedRoot::open(&t.0).unwrap();
    assert_eq!(
        root.copy_new(Path::new("nested/source"), Path::new("copy"), 100)
            .unwrap(),
        CopyReceipt::Published { bytes: 15 }
    );
    assert_eq!(fs::read(t.0.join("copy")).unwrap(), b"synthetic\0bytes");
    assert_eq!(
        fs::read(t.0.join("nested/source")).unwrap(),
        b"synthetic\0bytes"
    );
}
#[test]
fn collision_and_symlink_destination_never_overwritten() {
    let t = Fixture::new();
    fs::write(t.0.join("source"), b"new").unwrap();
    fs::write(t.0.join("existing"), b"old").unwrap();
    symlink(t.0.join("existing"), t.0.join("link")).unwrap();
    let root = ScopedRoot::open(&t.0).unwrap();
    for name in ["existing", "link", "source"] {
        assert!(root
            .copy_new(Path::new("source"), Path::new(name), 100)
            .is_err());
    }
    assert_eq!(fs::read(t.0.join("existing")).unwrap(), b"old");
    assert_eq!(fs::read(t.0.join("source")).unwrap(), b"new");
    assert!(fs::symlink_metadata(t.0.join("link")).unwrap().is_symlink());
    assert_eq!(fs::read_dir(&t.0).unwrap().count(), 3);
}
#[test]
fn traversal_symlink_and_limits_fail_closed() {
    let t = Fixture::new();
    let outside = Fixture::new();
    fs::write(outside.0.join("outside"), b"secret").unwrap();
    fs::write(t.0.join("source"), b"data").unwrap();
    symlink(&outside.0, t.0.join("escape")).unwrap();
    let root = ScopedRoot::open(&t.0).unwrap();
    for source in [
        Path::new("../outside"),
        outside.0.join("outside").as_path(),
        Path::new("escape/outside"),
        Path::new("escape"),
        Path::new("."),
    ] {
        assert!(root.copy_new(source, Path::new("new"), 100).is_err());
    }
    for dest in ["../new", "a/b", ".", ""] {
        assert!(root
            .copy_new(Path::new("source"), Path::new(dest), 100)
            .is_err());
    }
    assert!(root
        .copy_new(Path::new("source"), Path::new("new"), 3)
        .is_err());
    assert!(!t.0.join("new").exists());
    assert_eq!(fs::read_dir(&t.0).unwrap().count(), 2);
    assert!(ScopedRoot::open(&t.0.join("escape")).is_err());
}
#[test]
fn opened_root_remains_anchor_after_rename() {
    let t = Fixture::new();
    let old = t.0.join("root");
    let moved = t.0.join("moved");
    fs::create_dir(&old).unwrap();
    fs::write(old.join("source"), b"anchored").unwrap();
    let root = ScopedRoot::open(&old).unwrap();
    fs::rename(&old, &moved).unwrap();
    fs::create_dir(&old).unwrap();
    fs::write(old.join("source"), b"replacement").unwrap();
    root.copy_new(Path::new("source"), Path::new("copy"), 100)
        .unwrap();
    assert_eq!(fs::read(moved.join("copy")).unwrap(), b"anchored");
    assert!(!old.join("copy").exists());
}
#[test]
fn nonregular_source_rejected_without_opening_for_io() {
    let t = Fixture::new();
    fs::create_dir(t.0.join("dir")).unwrap();
    rustix::fs::mknodat(
        rustix::fs::CWD,
        t.0.join("fifo"),
        rustix::fs::FileType::Fifo,
        rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR,
        0,
    )
    .unwrap();
    let root = ScopedRoot::open(&t.0).unwrap();
    for source in ["dir", "fifo"] {
        assert!(root
            .copy_new(Path::new(source), Path::new("copy"), 100)
            .is_err());
    }
    assert!(!t.0.join("copy").exists());
}

#[test]
fn plan_is_read_only_and_reports_conflicts_without_following_links() {
    let t = Fixture::new();
    fs::write(t.0.join("source"), b"fixture").unwrap();
    fs::write(t.0.join("existing"), b"prior").unwrap();
    fs::create_dir(t.0.join("directory")).unwrap();
    symlink("missing-target", t.0.join("dangling")).unwrap();
    rustix::fs::mknodat(
        rustix::fs::CWD,
        t.0.join("fifo"),
        rustix::fs::FileType::Fifo,
        rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR,
        0,
    )
    .unwrap();
    let root = ScopedRoot::open(&t.0).unwrap();
    let plan = root
        .plan_copy_new(Path::new("source"), Path::new("free"), 100)
        .unwrap();
    assert_eq!(plan.source_bytes, 7);
    assert!(!plan.destination_occupied);
    for dest in ["source", "existing", "directory", "dangling", "fifo"] {
        assert!(
            root.plan_copy_new(Path::new("source"), Path::new(dest), 100)
                .unwrap()
                .destination_occupied
        );
    }
    assert_eq!(fs::read_dir(&t.0).unwrap().count(), 5);
    assert_eq!(fs::read(t.0.join("existing")).unwrap(), b"prior");
    assert!(!t.0.join("free").exists());
}

#[test]
fn plan_rejects_invalid_scope_and_does_not_reserve_name() {
    let t = Fixture::new();
    fs::write(t.0.join("source"), b"fixture").unwrap();
    symlink("source", t.0.join("alias")).unwrap();
    let root = ScopedRoot::open(&t.0).unwrap();
    for source in ["../source", "alias", "missing"] {
        assert!(root
            .plan_copy_new(Path::new(source), Path::new("free"), 100)
            .is_err());
    }
    for dest in ["../free", "free/", "free/.", "a/b", "."] {
        assert!(root
            .plan_copy_new(Path::new("source"), Path::new(dest), 100)
            .is_err());
    }
    assert!(root
        .plan_copy_new(Path::new("source"), Path::new("free"), 6)
        .is_err());
    assert!(
        !root
            .plan_copy_new(Path::new("source"), Path::new("free"), 7)
            .unwrap()
            .destination_occupied
    );
    fs::write(t.0.join("free"), b"concurrent").unwrap();
    assert!(root
        .copy_new(Path::new("source"), Path::new("free"), 100)
        .is_err());
    assert_eq!(fs::read(t.0.join("free")).unwrap(), b"concurrent");
}
