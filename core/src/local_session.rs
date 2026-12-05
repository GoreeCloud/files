// SPDX-License-Identifier: GPL-3.0-or-later
//! Trusted local-client root lifecycle. No consent UI, network or credentials.
//! Only trusted host code can prepare, approve and close a root session.
use crate::{
    access::{GrantId, GrantSpec, PolicyError, PrincipalId, ProviderId, Registry},
    gateway::{self, MAX_WIRE_DEPTH, MAX_WIRE_ENTRIES, MAX_WIRE_SCAN},
    provider::{Capabilities, Capability},
    scoped::ScopedRoot,
    Limits,
};
use std::{
    path::{Component, Path, PathBuf},
    time::Duration,
};

const LOCAL_TTL: Duration = Duration::from_secs(30 * 60);

/// Holds an opened directory without granting metadata discovery.
pub struct PendingLocalRoot {
    registry: Registry,
    path: PathBuf,
    provider: ProviderId,
    grant: GrantId,
    principal: PrincipalId,
}

impl PendingLocalRoot {
    /// Trusted host supplies an explicitly selected absolute directory.
    /// Reject the whole-host root, relative paths and parent traversal.
    /// Existing ScopedRoot policy rejects symlinks and magic links.
    pub fn prepare(path: &Path, provider: ProviderId, grant: GrantId) -> Result<Self, PolicyError> {
        if !path.is_absolute()
            || !path.components().any(|c| matches!(c, Component::Normal(_)))
            || path.components().any(|c| matches!(c, Component::ParentDir))
        {
            return Err(PolicyError::InvalidRequest);
        }
        let mut registry = Registry::default();
        registry.register(provider.clone(), path)?;
        Ok(Self {
            registry,
            path: path.to_path_buf(),
            provider,
            grant,
            principal: PrincipalId::new("native-local")?,
        })
    }

    /// Call only after affirmative owner consent. Recheck the displayed path's
    /// identity, then keep the original pinned handle, not the reopened one.
    /// The caller must prevent reuse of provider/grant labels across sessions.
    pub fn approve(mut self) -> Result<LocalRootSession, PolicyError> {
        let pinned = self.registry.provider_identity(&self.provider)?;
        let current = ScopedRoot::open(&self.path)
            .and_then(|root| root.identity())
            .map_err(|_| PolicyError::Unavailable)?;
        if pinned != current {
            return Err(PolicyError::Conflict);
        }
        self.registry.issue(GrantSpec {
            id: self.grant,
            principal: self.principal.clone(),
            provider: self.provider,
            allowed: Capabilities::new([
                Capability::List,
                Capability::Inspect,
                Capability::FilenameSearch,
            ]),
            max_limits: Limits {
                entries: MAX_WIRE_ENTRIES,
                scanned: MAX_WIRE_SCAN,
                depth: MAX_WIRE_DEPTH,
            },
            allow_hidden: false,
            ttl: LOCAL_TTL,
        })?;
        Ok(LocalRootSession {
            registry: Some(self.registry),
            principal: self.principal,
        })
    }

    /// Declining (or dropping the pending object) releases the handle.
    pub fn decline(self) {}
}

/// One non-reopenable read-only session. No persisted permission or root path.
/// Grant expiry uses the existing monotonic registry clock.
pub struct LocalRootSession {
    registry: Option<Registry>,
    principal: PrincipalId,
}

impl LocalRootSession {
    pub fn dispatch(&self, request: &[u8]) -> Vec<u8> {
        match &self.registry {
            Some(registry) => gateway::dispatch(registry, &self.principal, request),
            None => br#"{"version":1,"status":"error","code":"denied"}"#.to_vec(),
        }
    }
    /// Release the pinned directory and all grants. No reopening or renewal.
    pub fn close(&mut self) {
        self.registry.take();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use std::{
        fs,
        os::unix::fs::{symlink, DirBuilderExt},
        sync::atomic::{AtomicUsize, Ordering},
    };
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let p = std::env::temp_dir().join(format!(
                "gc-local-session-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::DirBuilder::new().mode(0o700).create(&p).unwrap();
            fs::create_dir(p.join("root")).unwrap();
            fs::write(p.join("root/original"), b"old").unwrap();
            fs::write(p.join("root/.private"), b"hidden").unwrap();
            fs::create_dir(p.join("outside")).unwrap();
            fs::write(p.join("outside/secret"), b"outside").unwrap();
            symlink(p.join("outside"), p.join("root/link")).unwrap();
            Self(p)
        }
        fn pending(&self) -> PendingLocalRoot {
            PendingLocalRoot::prepare(
                &self.0.join("root"),
                ProviderId::new("fixture-provider").unwrap(),
                GrantId::new("fixture-grant").unwrap(),
            )
            .unwrap()
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn request(op: &str, path: &str) -> Value {
        let mut v = json!({"version":1,"operation":op,"provider":"fixture-provider","grant":"fixture-grant","path_hex":path});
        if op != "inspect" {
            v["include_hidden"] = json!(false);
            v["entries"] = json!(64);
            v["scanned"] = json!(10000);
            v["depth"] = json!(if op == "list" { 0 } else { 16 });
        }
        if op == "search" {
            v["query"] = json!("original");
        }
        v
    }
    fn call(s: &LocalRootSession, v: Value) -> Value {
        serde_json::from_slice(&s.dispatch(&serde_json::to_vec(&v).unwrap())).unwrap()
    }
    #[test]
    fn prepare_refuses_ambient_and_symlink_roots() {
        let f = Fixture::new();
        for path in [
            PathBuf::from("/"),
            PathBuf::from("."),
            f.0.join("root/../outside"),
        ] {
            assert!(matches!(
                PendingLocalRoot::prepare(
                    &path,
                    ProviderId::new("p").unwrap(),
                    GrantId::new("g").unwrap()
                ),
                Err(PolicyError::InvalidRequest)
            ));
        }
        assert!(PendingLocalRoot::prepare(
            &f.0.join("root/link"),
            ProviderId::new("p").unwrap(),
            GrantId::new("g").unwrap()
        )
        .is_err());
        f.pending().decline();
    }
    #[test]
    fn replacement_before_approval_is_refused() {
        let f = Fixture::new();
        let pending = f.pending();
        fs::rename(f.0.join("root"), f.0.join("moved")).unwrap();
        fs::create_dir(f.0.join("root")).unwrap();
        assert!(matches!(pending.approve(), Err(PolicyError::Conflict)));
    }
    #[test]
    fn approved_handle_stays_pinned_across_path_replacement() {
        let f = Fixture::new();
        let session = f.pending().approve().unwrap();
        fs::rename(f.0.join("root"), f.0.join("moved")).unwrap();
        fs::create_dir(f.0.join("root")).unwrap();
        fs::write(f.0.join("root/replacement"), b"new").unwrap();
        let r = call(&session, request("list", "2e"));
        assert_eq!(r["status"], "ok");
        assert!(r["entries"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["path_hex"] == "6f726967696e616c"));
        assert_eq!(
            call(&session, request("inspect", "6f726967696e616c"))["entry"]["bytes"],
            "3"
        );
        assert_eq!(
            call(&session, request("inspect", "7265706c6163656d656e74"))["code"],
            "unavailable"
        );
    }
    #[test]
    fn local_scope_hidden_and_mutation_restrictions() {
        let f = Fixture::new();
        let s = f.pending().approve().unwrap();
        assert_eq!(
            call(&s, request("search", "2e"))["entries"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            call(&s, request("inspect", "2e70726976617465"))["code"],
            "denied"
        );
        assert_eq!(
            call(&s, request("inspect", "6c696e6b2f736563726574"))["code"],
            "unavailable"
        );
        assert_eq!(
            call(&s, request("inspect", "2e2e"))["code"],
            "invalid_request"
        );
        let mut r = request("list", "2e");
        r["root"] = json!("/");
        assert_eq!(call(&s, r)["code"], "invalid_request");
        let mut r = request("list", "2e");
        r["grant"] = json!("other");
        assert_eq!(call(&s, r)["code"], "denied");
        let mut r = request("inspect", "2e");
        r["operation"] = json!("delete");
        assert_eq!(call(&s, r)["code"], "invalid_request");
    }
    #[test]
    fn close_is_terminal_and_idempotent() {
        let f = Fixture::new();
        let mut s = f.pending().approve().unwrap();
        assert_eq!(call(&s, request("list", "2e"))["status"], "ok");
        s.close();
        s.close();
        assert_eq!(
            call(&s, request("list", "2e")),
            json!({"version":1,"status":"error","code":"denied"})
        );
        assert_eq!(fs::read(f.0.join("root/original")).unwrap(), b"old");
    }
}
