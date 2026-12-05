// SPDX-License-Identifier: GPL-3.0-or-later
//! Emit synthetic, real gateway responses for independent client qualification.
#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use gc_files_core::{
        access::{GrantId, GrantSpec, PrincipalId, ProviderId, Registry, SessionId},
        gateway::{dispatch_reader, SessionBinding},
        provider::{Capabilities, Capability},
        Limits,
    };
    use serde_json::json;
    use std::{ffi::OsString, fs, os::unix::ffi::OsStringExt, path::PathBuf, time::Duration};
    struct Fixture(PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let dir = std::env::temp_dir().join(format!("gc-files-client-fixture-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let fixture = Fixture(dir);
    fs::write(fixture.0.join("report"), b"fixture")?;
    fs::write(
        fixture.0.join(OsString::from_vec(b"raw-\xff".to_vec())),
        b"raw",
    )?;
    fs::create_dir(fixture.0.join("folder"))?;
    fs::write(fixture.0.join("folder/REPORT"), b"nested")?;
    let principal = PrincipalId::new("fixture-user").unwrap();
    let provider = ProviderId::new("local-a").unwrap();
    let grant = GrantId::new("grant-a").unwrap();
    let session = SessionId::new("fixture-session").unwrap();
    let mut registry = Registry::default();
    registry.register(provider.clone(), &fixture.0).unwrap();
    registry
        .issue(GrantSpec {
            id: grant,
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
            ttl: Duration::from_secs(60),
        })
        .unwrap();
    let mut cases = vec![
        json!({"name":"inspect","request":{"version":1,"operation":"inspect","provider":"local-a","grant":"grant-a","path_hex":"7265706f7274"},"status":"ok","bytes":"7"}),
        json!({"name":"raw filename","request":{"version":1,"operation":"inspect","provider":"local-a","grant":"grant-a","path_hex":"7261772dff"},"status":"ok","bytes":"3"}),
        json!({"name":"list","request":{"version":1,"operation":"list","provider":"local-a","grant":"grant-a","path_hex":"2e","include_hidden":false,"entries":64,"scanned":10000,"depth":0},"status":"ok","incomplete":false}),
        json!({"name":"partial","request":{"version":1,"operation":"list","provider":"local-a","grant":"grant-a","path_hex":"2e","include_hidden":false,"entries":1,"scanned":10000,"depth":0},"status":"ok","incomplete":true}),
        json!({"name":"search","request":{"version":1,"operation":"search","provider":"local-a","grant":"grant-a","path_hex":"2e","include_hidden":false,"entries":64,"scanned":10000,"depth":2,"query":"report"},"status":"ok","incomplete":false}),
        json!({"name":"denied","request":{"version":1,"operation":"inspect","provider":"local-a","grant":"missing","path_hex":"7265706f7274"},"status":"error"}),
    ];
    for case in &mut cases {
        let input = serde_json::to_vec(&case["request"])?;
        let response = dispatch_reader(&registry, &mut input.as_slice(), |_| {
            Ok(SessionBinding::new(principal.clone(), session.clone()))
        });
        case["response"] = json!(String::from_utf8(response)?);
    }
    println!("{}", serde_json::to_string(&cases)?);
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("Linux fixture only");
    std::process::exit(1);
}
