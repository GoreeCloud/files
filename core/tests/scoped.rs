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

#[test]
fn scoped_browse_preserves_names_and_does_not_follow_symlinks() {
    use gc_files_core::{Kind, Limits};
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};
    let t = Fixture::new();
    let outside = Fixture::new();
    fs::write(outside.0.join("secret"), b"synthetic outside").unwrap();
    fs::create_dir(t.0.join("nested")).unwrap();
    fs::write(t.0.join("nested/report"), b"hello").unwrap();
    fs::write(t.0.join(".hidden"), b"x").unwrap();
    let raw = OsString::from_vec(b"raw-\xff".to_vec());
    fs::write(t.0.join(&raw), b"raw").unwrap();
    symlink(&outside.0, t.0.join("escape")).unwrap();
    symlink("missing", t.0.join("dangling")).unwrap();
    let root = ScopedRoot::open(&t.0).unwrap();
    let report = root
        .list_relative(Path::new("."), false, Limits::default())
        .unwrap();
    assert_eq!(report.entries.len(), 4);
    assert_eq!(report.scanned, 5);
    assert_eq!(report.skipped_errors, 0);
    assert!(!report.truncated);
    assert!(report
        .entries
        .iter()
        .any(|e| e.path == Path::new(&raw) && e.bytes == Some(3)));
    assert_eq!(
        root.inspect_relative(Path::new("escape")).unwrap().kind,
        Kind::Symlink
    );
    assert_eq!(
        root.inspect_relative(Path::new("dangling")).unwrap().kind,
        Kind::Symlink
    );
    assert!(root.inspect_relative(Path::new("escape/secret")).is_err());
    assert!(root
        .list_relative(Path::new("escape"), true, Limits::default())
        .is_err());
    let nested = root
        .list_relative(Path::new("nested"), false, Limits::default())
        .unwrap();
    assert_eq!(nested.entries[0].path, Path::new("nested/report"));
    assert_eq!(nested.entries[0].bytes, Some(5));
    assert_eq!(
        root.inspect_relative(Path::new(".")).unwrap().kind,
        Kind::Directory
    );
}

#[test]
fn scoped_browse_limits_and_canonical_paths() {
    use gc_files_core::Limits;
    let t = Fixture::new();
    for i in 0..5 {
        fs::write(t.0.join(format!("file{i}")), b"x").unwrap();
    }
    let root = ScopedRoot::open(&t.0).unwrap();
    for path in [
        "", "..", "../other", "/etc", "./file0", "file0/", "file0/.", "a//b", "a/../b",
    ] {
        assert!(root.inspect_relative(Path::new(path)).is_err());
        assert!(root
            .list_relative(Path::new(path), true, Limits::default())
            .is_err());
    }
    let out = root
        .list_relative(
            Path::new("."),
            true,
            Limits {
                entries: 2,
                ..Limits::default()
            },
        )
        .unwrap();
    assert_eq!(out.entries.len(), 2);
    assert!(out.truncated);
    let out = root
        .list_relative(
            Path::new("."),
            true,
            Limits {
                scanned: 2,
                ..Limits::default()
            },
        )
        .unwrap();
    assert_eq!(out.scanned, 2);
    assert!(out.truncated);
    assert!(root
        .list_relative(
            Path::new("."),
            true,
            Limits {
                entries: 0,
                ..Limits::default()
            }
        )
        .is_err());
    // Repeated listing must not reuse an exhausted directory cursor.
    assert_eq!(
        root.list_relative(Path::new("."), true, Limits::default())
            .unwrap()
            .entries
            .len(),
        5
    );
    assert_eq!(
        root.list_relative(Path::new("."), true, Limits::default())
            .unwrap()
            .entries
            .len(),
        5
    );
}

#[test]
fn scoped_browse_remains_anchored_after_selected_root_rename() {
    use gc_files_core::Limits;
    let t = Fixture::new();
    let old = t.0.join("root");
    let moved = t.0.join("moved");
    fs::create_dir(&old).unwrap();
    fs::write(old.join("original"), b"original").unwrap();
    let root = ScopedRoot::open(&old).unwrap();
    fs::rename(&old, &moved).unwrap();
    fs::create_dir(&old).unwrap();
    fs::write(old.join("replacement"), b"replacement").unwrap();
    let report = root
        .list_relative(Path::new("."), true, Limits::default())
        .unwrap();
    assert_eq!(report.entries.len(), 1);
    assert_eq!(report.entries[0].path, Path::new("original"));
    assert_eq!(
        root.inspect_relative(Path::new("original")).unwrap().bytes,
        Some(8)
    );
    assert!(root.inspect_relative(Path::new("replacement")).is_err());
}

#[test]
fn scoped_search_matches_names_not_contents_and_hides_subtrees() {
    use gc_files_core::{Kind, Limits};
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};
    let t = Fixture::new();
    let outside = Fixture::new();
    fs::write(outside.0.join("REPORT-outside"), b"fixture").unwrap();
    fs::create_dir_all(t.0.join("nested/deep")).unwrap();
    fs::create_dir(t.0.join(".hidden")).unwrap();
    fs::write(t.0.join("nested/REPORT.pdf"), b"fixture").unwrap();
    let raw = OsString::from_vec(b"report-\xff".to_vec());
    fs::write(t.0.join("nested/deep").join(&raw), b"fixture").unwrap();
    fs::write(t.0.join(".hidden/report.txt"), b"fixture").unwrap();
    fs::write(t.0.join("unrelated"), b"REPORT").unwrap();
    symlink(&outside.0, t.0.join("escape")).unwrap();
    symlink("missing", t.0.join("report-link")).unwrap();
    let root = ScopedRoot::open(&t.0).unwrap();
    let r = root
        .search_relative(Path::new("."), "report", false, Limits::default())
        .unwrap();
    assert!(!r.truncated && r.skipped_errors == 0);
    assert_eq!(r.entries.len(), 3);
    assert!(r
        .entries
        .iter()
        .any(|e| e.path == Path::new("report-link") && e.kind == Kind::Symlink));
    assert!(r
        .entries
        .iter()
        .any(|e| e.path == Path::new("nested/deep").join(&raw)));
    assert!(!r
        .entries
        .iter()
        .any(|e| e.path.starts_with("escape") || e.path.starts_with(".hidden")));
    assert_eq!(
        root.search_relative(Path::new("."), "REPORT", true, Limits::default())
            .unwrap()
            .entries
            .len(),
        4
    );
    assert_eq!(
        root.search_relative(Path::new("nested"), "report", false, Limits::default())
            .unwrap()
            .entries
            .len(),
        2
    );
    assert!(root
        .search_relative(Path::new("escape"), "report", true, Limits::default())
        .is_err());
}

#[test]
fn scoped_search_bounds_are_global_and_depth_is_relative_to_start() {
    use gc_files_core::Limits;
    let t = Fixture::new();
    for name in ["a", "b"] {
        fs::create_dir_all(t.0.join(name).join("deep")).unwrap();
        fs::write(t.0.join(name).join("match"), b"x").unwrap();
        fs::write(t.0.join(name).join("deep/match"), b"x").unwrap();
    }
    let root = ScopedRoot::open(&t.0).unwrap();
    let depth = root
        .search_relative(
            Path::new("."),
            "match",
            false,
            Limits {
                depth: 1,
                ..Limits::default()
            },
        )
        .unwrap();
    assert_eq!(depth.entries.len(), 2);
    assert!(depth.truncated);
    let exact = root
        .search_relative(
            Path::new("."),
            "match",
            false,
            Limits {
                entries: 4,
                scanned: 8,
                ..Limits::default()
            },
        )
        .unwrap();
    assert_eq!(exact.entries.len(), 4);
    assert_eq!(exact.scanned, 8);
    assert!(!exact.truncated);
    let limited = root
        .search_relative(
            Path::new("."),
            "match",
            false,
            Limits {
                entries: 1,
                ..Limits::default()
            },
        )
        .unwrap();
    assert_eq!(limited.entries.len(), 1);
    assert!(limited.truncated);
    let scanned = root
        .search_relative(
            Path::new("."),
            "absent",
            false,
            Limits {
                scanned: 3,
                ..Limits::default()
            },
        )
        .unwrap();
    assert_eq!(scanned.scanned, 3);
    assert!(scanned.truncated && scanned.entries.is_empty());
    let no_match = root
        .search_relative(Path::new("."), "absent", false, Limits::default())
        .unwrap();
    assert!(no_match.entries.is_empty() && !no_match.truncated);
    assert!(root
        .search_relative(Path::new("."), "", false, Limits::default())
        .is_err());
    assert!(root
        .search_relative(Path::new("."), &"x".repeat(1025), false, Limits::default())
        .is_err());
    assert!(root
        .search_relative(Path::new("../a"), "match", false, Limits::default())
        .is_err());
}

#[test]
fn scoped_search_pins_selected_root_and_rejects_ancestor_symlinks() {
    use gc_files_core::Limits;
    let t = Fixture::new();
    let old = t.0.join("root");
    let moved = t.0.join("moved");
    fs::create_dir_all(old.join("nested")).unwrap();
    fs::write(old.join("nested/report-original"), b"x").unwrap();
    let root = ScopedRoot::open(&old).unwrap();
    fs::rename(&old, &moved).unwrap();
    fs::create_dir_all(old.join("nested")).unwrap();
    fs::write(old.join("nested/report-replacement"), b"x").unwrap();
    symlink(&old, moved.join("alias")).unwrap();
    let r = root
        .search_relative(Path::new("."), "report", true, Limits::default())
        .unwrap();
    assert_eq!(r.entries.len(), 1);
    assert_eq!(r.entries[0].path, Path::new("nested/report-original"));
    assert!(root
        .search_relative(Path::new("alias/nested"), "report", true, Limits::default())
        .is_err());
}
