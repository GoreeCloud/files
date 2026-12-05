// SPDX-License-Identifier: GPL-3.0-or-later
//! Private synthetic native preview helper. One request, one response, no real root.
#[cfg(target_os = "linux")]
fn main() -> std::io::Result<()> {
    use gc_files_core::{
        access::{GrantId, GrantSpec, PrincipalId, ProviderId, Registry},
        gateway::dispatch,
        provider::{Capabilities, Capability},
        Limits,
    };
    use std::{
        ffi::OsString,
        fs::{self, DirBuilder},
        io::{Read, Write},
        os::unix::{
            ffi::OsStringExt,
            fs::{symlink, DirBuilderExt},
        },
        path::PathBuf,
        time::Duration,
    };
    if std::env::args_os().len() != 1 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "no arguments accepted",
        ));
    }
    // Atomic private directory creation, never reuse an existing path.
    struct Fixture(PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let mut fixture = None;
    for i in 0..128 {
        let path = std::env::temp_dir().join(format!("gc-files-native-{}-{i}", std::process::id()));
        match DirBuilder::new().mode(0o700).create(&path) {
            Ok(()) => {
                fixture = Some(Fixture(path));
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    let fixture = fixture.ok_or_else(|| std::io::Error::other("fixture unavailable"))?;
    let root = &fixture.0;
    for folder in [
        "Documents",
        "Pictures",
        "Downloads",
        "Projects",
        "Empty",
        "Documents/Reference",
    ] {
        fs::create_dir(root.join(folder))?;
    }
    for (name, bytes) in [
        ("Welcome.txt", 2048),
        ("Documents/Reading list.pdf", 183674),
        ("Documents/Reference/Guide.pdf", 943182),
        ("Pictures/Landscape.jpg", 2984192),
        ("Downloads/Manual.pdf", 1024000),
        ("Projects/Ideas.md", 721),
        ("Family budget.xlsx", 48312),
        ("A <sample> & notes.txt", 765),
        (".hidden-example", 2),
    ] {
        fs::File::create(root.join(name))?.set_len(bytes)?;
    }
    fs::write(root.join(OsString::from_vec(b"raw-\xff".to_vec())), b"raw")?;
    symlink("Documents", root.join("Sample link"))?;
    let principal = PrincipalId::new("native-fixture").unwrap();
    let provider = ProviderId::new("sample-local").unwrap();
    let mut registry = Registry::default();
    registry
        .register(provider.clone(), root)
        .map_err(|_| std::io::Error::other("fixture unavailable"))?;
    registry
        .issue(GrantSpec {
            id: GrantId::new("sample-read").unwrap(),
            principal: principal.clone(),
            provider,
            allowed: Capabilities::new([
                Capability::Inspect,
                Capability::List,
                Capability::FilenameSearch,
            ]),
            max_limits: Limits {
                entries: 64,
                scanned: 10000,
                depth: 16,
            },
            allow_hidden: false,
            ttl: Duration::from_secs(30),
        })
        .map_err(|_| std::io::Error::other("fixture unavailable"))?;
    let mut body = Vec::new();
    std::io::stdin()
        .take((gc_files_core::gateway::MAX_REQUEST_BYTES + 1) as u64)
        .read_to_end(&mut body)?;
    let result = dispatch(&registry, &principal, &body);
    std::io::stdout().write_all(&result)?;
    Ok(())
}
#[cfg(not(target_os = "linux"))]
fn main() {
    std::process::exit(1);
}
