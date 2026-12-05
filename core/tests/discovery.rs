// SPDX-License-Identifier: GPL-3.0-or-later
use gc_files_core::{inspect, list, search, Kind, Limits};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};
static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        loop {
            let p = std::env::temp_dir().join(format!(
                "gc-files-test-{}-{}",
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
fn list_metadata_and_hidden() {
    let t = Fixture::new();
    fs::write(t.0.join("report.txt"), b"hello").unwrap();
    fs::write(t.0.join(".private"), b"x").unwrap();
    fs::create_dir(t.0.join("folder")).unwrap();
    let r = list(&t.0, false, Limits::default()).unwrap();
    assert_eq!(r.entries.len(), 2);
    assert_eq!(inspect(&t.0.join("report.txt")).unwrap().bytes, Some(5));
    assert_eq!(inspect(&t.0.join("folder")).unwrap().kind, Kind::Directory);
    assert_eq!(
        list(&t.0, true, Limits::default()).unwrap().entries.len(),
        3
    );
    assert!(!r.truncated);
}
#[test]
fn search_is_recursive_and_hides_subtrees() {
    let t = Fixture::new();
    fs::create_dir(t.0.join("nested")).unwrap();
    fs::create_dir(t.0.join(".hidden")).unwrap();
    fs::write(t.0.join("nested/REPORT.PDF"), b"").unwrap();
    fs::write(t.0.join(".hidden/report.txt"), b"").unwrap();
    let r = search(&t.0, "report", false, Limits::default()).unwrap();
    assert_eq!(r.entries.len(), 1);
    assert!(r.entries[0].path.ends_with("nested/REPORT.PDF"));
    assert_eq!(
        search(&t.0, "report", true, Limits::default())
            .unwrap()
            .entries
            .len(),
        2
    );
}
#[test]
fn bounds_and_errors_are_visible() {
    let t = Fixture::new();
    for i in 0..5 {
        fs::write(t.0.join(format!("file{i}")), b"").unwrap();
    }
    let r = list(
        &t.0,
        true,
        Limits {
            entries: 2,
            ..Limits::default()
        },
    )
    .unwrap();
    assert_eq!(r.entries.len(), 2);
    assert!(r.truncated);
    let r = search(
        &t.0,
        "absent",
        true,
        Limits {
            scanned: 1,
            ..Limits::default()
        },
    )
    .unwrap();
    assert_eq!(r.scanned, 1);
    assert!(r.truncated);
    assert!(search(&t.0, "", false, Limits::default()).is_err());
    assert!(list(&t.0.join("absent"), false, Limits::default()).is_err());
    assert!(list(
        &t.0,
        false,
        Limits {
            entries: 0,
            ..Limits::default()
        }
    )
    .is_err());
}
#[test]
fn depth_limit_is_reported() {
    let t = Fixture::new();
    fs::create_dir(t.0.join("child")).unwrap();
    fs::write(t.0.join("child/report"), b"").unwrap();
    let r = search(
        &t.0,
        "report",
        false,
        Limits {
            depth: 0,
            ..Limits::default()
        },
    )
    .unwrap();
    assert!(r.entries.is_empty() && r.truncated);
}
#[cfg(unix)]
#[test]
fn symlinks_are_not_traversed_and_non_utf8_survives() {
    use std::{
        ffi::OsString,
        os::unix::{ffi::OsStringExt, fs::symlink},
    };
    let t = Fixture::new();
    let outside = Fixture::new();
    fs::write(outside.0.join("secret-report"), b"synthetic").unwrap();
    symlink(&outside.0, t.0.join("link")).unwrap();
    symlink(t.0.join("missing"), t.0.join("dangling")).unwrap();
    assert_eq!(inspect(&t.0.join("dangling")).unwrap().kind, Kind::Symlink);
    assert!(search(&t.0, "secret", true, Limits::default())
        .unwrap()
        .entries
        .is_empty());
    assert!(list(&t.0.join("link"), true, Limits::default()).is_err());
    let raw = OsString::from_vec(b"report-\xff".to_vec());
    fs::write(t.0.join(&raw), b"").unwrap();
    let r = search(&t.0, "report", true, Limits::default()).unwrap();
    assert_eq!(r.entries[0].path.file_name(), Some(raw.as_os_str()));
}
