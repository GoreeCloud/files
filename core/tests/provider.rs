// SPDX-License-Identifier: GPL-3.0-or-later
use gc_files_core::provider::{Capabilities, Capability};

#[test]
fn capability_names_are_unique_and_round_trip() {
    let set = Capabilities::new(Capability::ALL);
    assert_eq!(set.iter().count(), Capability::ALL.len());
    for cap in Capability::ALL {
        assert_eq!(cap.name().parse::<Capability>().unwrap(), cap);
    }
    assert!("unknown".parse::<Capability>().is_err());
    assert!("LIST".parse::<Capability>().is_err());
}

#[test]
fn negotiation_deduplicates_and_fails_missing_requirements() {
    let caps = Capabilities::new([Capability::List, Capability::Inspect, Capability::List]);
    let result = caps.negotiate(&[
        Capability::List,
        Capability::Delete,
        Capability::List,
        Capability::AtomicRename,
        Capability::Delete,
    ]);
    assert_eq!(result.supported, [Capability::List]);
    assert_eq!(
        result.missing,
        [Capability::Delete, Capability::AtomicRename]
    );
    assert!(!result.satisfied());
    assert!(caps.negotiate(&[]).satisfied());
    assert!(caps.negotiate(&[Capability::Inspect]).satisfied());
    assert!(!Capabilities::default()
        .negotiate(&[Capability::List])
        .satisfied());
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use gc_files_core::{
        provider::{LocalProvider, ReadProvider},
        Kind, Limits,
    };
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
                let path = std::env::temp_dir().join(format!(
                    "gc-files-provider-{}-{}",
                    std::process::id(),
                    NEXT.fetch_add(1, Ordering::Relaxed)
                ));
                match fs::create_dir(&path) {
                    Ok(()) => return Self(path),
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
    fn local_provider_advertises_only_implemented_read_discovery() {
        let t = Fixture::new();
        let p = LocalProvider::open(&t.0).unwrap();
        let provider: &dyn ReadProvider = &p;
        assert_eq!(provider.kind(), "local-linux-scoped");
        let supported: Vec<_> = provider.capabilities().iter().collect();
        assert_eq!(
            supported,
            [
                Capability::List,
                Capability::Inspect,
                Capability::FilenameSearch
            ]
        );
        assert!(!provider
            .capabilities()
            .negotiate(&[Capability::CopyNew])
            .satisfied());
        assert!(!provider
            .capabilities()
            .negotiate(&[Capability::ReadContent])
            .satisfied());
    }

    #[test]
    fn provider_preserves_scope_and_partial_reports_without_mutation() {
        let t = Fixture::new();
        let root = t.0.join("root");
        let outside = t.0.join("outside");
        fs::create_dir_all(root.join("nested")).unwrap();
        fs::create_dir(&outside).unwrap();
        fs::write(root.join("nested/REPORT"), b"fixture").unwrap();
        fs::write(outside.join("REPORT"), b"outside").unwrap();
        symlink(&outside, root.join("alias")).unwrap();
        let p = LocalProvider::open(&root).unwrap();
        let provider: &dyn ReadProvider = &p;
        assert_eq!(
            provider.inspect(Path::new("alias")).unwrap().kind,
            Kind::Symlink
        );
        assert!(provider.inspect(Path::new("alias/REPORT")).is_err());
        assert!(provider
            .list(Path::new(".."), false, Limits::default())
            .is_err());
        let report = provider
            .search(Path::new("."), "report", false, Limits::default())
            .unwrap();
        assert_eq!(report.entries.len(), 1);
        assert_eq!(report.entries[0].path, Path::new("nested/REPORT"));
        assert_eq!(report.entries[0].bytes, Some(7));
        assert!(
            provider
                .list(
                    Path::new("."),
                    false,
                    Limits {
                        entries: 1,
                        ..Limits::default()
                    }
                )
                .unwrap()
                .truncated
        );
        fs::rename(&root, t.0.join("moved")).unwrap();
        fs::create_dir(&root).unwrap();
        fs::write(root.join("replacement"), b"new").unwrap();
        assert!(provider.inspect(Path::new("replacement")).is_err());
        assert_eq!(
            provider.inspect(Path::new("nested/REPORT")).unwrap().bytes,
            Some(7)
        );
        assert_eq!(
            fs::read(t.0.join("moved/nested/REPORT")).unwrap(),
            b"fixture"
        );
        assert!(LocalProvider::open(&t.0.join("moved/alias")).is_err());
    }
}
