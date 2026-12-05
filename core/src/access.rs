// SPDX-License-Identifier: GPL-3.0-or-later
//! In-process read-only grant enforcement. The caller MUST authenticate the principal
//! and own registry administration. Not a remote endpoint or authentication mechanism.
use crate::{
    provider::{Capabilities, Capability, LocalProvider, ReadProvider},
    scoped::browse_path,
    Entry, Limits, Report,
};
use std::{
    collections::BTreeMap,
    path::Path,
    time::{Duration, Instant},
};

const MAX_PROVIDERS: usize = 64;
const MAX_GRANTS: usize = 1024;
const MAX_TTL: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolicyError {
    InvalidRequest,
    Denied,
    Unavailable,
    Conflict,
    Capacity,
}

// IDs are labels, not secrets or credentials. Separate types prevent accidental mixing.
macro_rules! id_type {
    ($name:ident) => {
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
        pub struct $name(String);
        impl $name {
            pub fn new(value: &str) -> Result<Self, PolicyError> {
                if !(1..=64).contains(&value.len())
                    || !value
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
                {
                    return Err(PolicyError::InvalidRequest);
                }
                Ok(Self(value.to_owned()))
            }
        }
    };
}
id_type!(PrincipalId);
id_type!(ProviderId);
id_type!(GrantId);
id_type!(SessionId);

/// Trusted administrator's input, never accepted from an untrusted request.
pub struct GrantSpec {
    pub id: GrantId,
    pub principal: PrincipalId,
    pub provider: ProviderId,
    pub allowed: Capabilities,
    pub max_limits: Limits,
    pub allow_hidden: bool,
    pub ttl: Duration,
}

struct Grant {
    spec: GrantSpec,
    expires: Instant,
    revoked: bool,
}

pub enum Operation<'a> {
    Inspect {
        path: &'a Path,
    },
    List {
        path: &'a Path,
        include_hidden: bool,
        limits: Limits,
    },
    Search {
        path: &'a Path,
        query: &'a str,
        include_hidden: bool,
        limits: Limits,
    },
}

impl Operation<'_> {
    pub(crate) fn capability(&self) -> Capability {
        match self {
            Self::Inspect { .. } => Capability::Inspect,
            Self::List { .. } => Capability::List,
            Self::Search { .. } => Capability::FilenameSearch,
        }
    }
    fn validate(&self, grant: &GrantSpec) -> Result<(), PolicyError> {
        let (path, hidden, limits) = match self {
            Self::Inspect { path } => (*path, false, None),
            Self::List {
                path,
                include_hidden,
                limits,
            } => (*path, *include_hidden, Some(*limits)),
            Self::Search {
                path,
                query,
                include_hidden,
                limits,
            } => {
                if query.is_empty() || query.len() > 1024 || query.as_bytes().contains(&0) {
                    return Err(PolicyError::InvalidRequest);
                }
                (*path, *include_hidden, Some(*limits))
            }
        };
        browse_path(path).map_err(|_| PolicyError::InvalidRequest)?;
        // Explicit hidden paths cannot bypass the discovery filter.
        let hidden_path = path.components().any(|c| match c {
            std::path::Component::Normal(name) => crate::hidden(name),
            _ => false,
        });
        if (hidden || hidden_path) && !grant.allow_hidden {
            return Err(PolicyError::Denied);
        }
        if let Some(limits) = limits {
            limits.validate().map_err(|_| PolicyError::InvalidRequest)?;
            if limits.entries > grant.max_limits.entries
                || limits.scanned > grant.max_limits.scanned
                || limits.depth > grant.max_limits.depth
            {
                return Err(PolicyError::Denied);
            }
        }
        Ok(())
    }
}

/// Request contains no ambient host path, new provider configuration or grant permissions.
pub struct Request<'a> {
    pub provider: &'a ProviderId,
    pub grant: &'a GrantId,
    pub operation: Operation<'a>,
}

#[derive(Debug)]
pub enum Response {
    Entry(Entry),
    Report(Report),
}

/// A trusted host registers immutable provider bindings, then issues individual grants.
/// Administration and dispatch must remain separated at the eventual transport boundary.
/// No grant ID reuse during this registry's lifetime, including revoked/expired grants.
/// Synchronous only: no concurrent administration, no interruptible in-flight operation.
#[derive(Default)]
pub struct Registry {
    providers: BTreeMap<ProviderId, LocalProvider>,
    grants: BTreeMap<GrantId, Grant>,
}

impl Registry {
    pub(crate) fn provider_identity(&self, id: &ProviderId) -> Result<(u64, u64), PolicyError> {
        self.providers
            .get(id)
            .ok_or(PolicyError::Denied)?
            .identity()
            .map_err(|_| PolicyError::Unavailable)
    }
    pub fn register(&mut self, id: ProviderId, root: &Path) -> Result<(), PolicyError> {
        if self.providers.contains_key(&id) {
            return Err(PolicyError::Conflict);
        }
        if self.providers.len() >= MAX_PROVIDERS {
            return Err(PolicyError::Capacity);
        }
        let provider = LocalProvider::open(root).map_err(|_| PolicyError::Unavailable)?;
        self.providers.insert(id, provider);
        Ok(())
    }

    pub fn issue(&mut self, spec: GrantSpec) -> Result<(), PolicyError> {
        self.issue_at(spec, Instant::now())
    }

    fn issue_at(&mut self, spec: GrantSpec, now: Instant) -> Result<(), PolicyError> {
        if self.grants.contains_key(&spec.id) {
            return Err(PolicyError::Conflict);
        }
        if self.grants.len() >= MAX_GRANTS {
            return Err(PolicyError::Capacity);
        }
        spec.max_limits
            .validate()
            .map_err(|_| PolicyError::InvalidRequest)?;
        if spec.ttl.is_zero() || spec.ttl > MAX_TTL || spec.allowed.iter().next().is_none() {
            return Err(PolicyError::InvalidRequest);
        }
        let provider = self
            .providers
            .get(&spec.provider)
            .ok_or(PolicyError::Denied)?;
        if !provider
            .capabilities()
            .negotiate(&spec.allowed.iter().collect::<Vec<_>>())
            .satisfied()
        {
            return Err(PolicyError::Denied);
        }
        let expires = now
            .checked_add(spec.ttl)
            .ok_or(PolicyError::InvalidRequest)?;
        self.grants.insert(
            spec.id.clone(),
            Grant {
                spec,
                expires,
                revoked: false,
            },
        );
        Ok(())
    }

    pub fn revoke(&mut self, id: &GrantId) -> Result<(), PolicyError> {
        let grant = self.grants.get_mut(id).ok_or(PolicyError::Denied)?;
        grant.revoked = true;
        Ok(())
    }

    /// principal MUST come from a verified trusted caller, not a request field.
    /// Check expiry again before returning data, so an expired operation returns no payload.
    pub fn execute(
        &self,
        principal: &PrincipalId,
        request: Request<'_>,
    ) -> Result<Response, PolicyError> {
        self.execute_with_clock(principal, request, Instant::now)
    }

    fn execute_with_clock(
        &self,
        principal: &PrincipalId,
        request: Request<'_>,
        clock: impl Fn() -> Instant,
    ) -> Result<Response, PolicyError> {
        self.execute_with_clock_mapped(principal, request, clock, Ok)
    }

    pub(crate) fn execute_mapped<T>(
        &self,
        principal: &PrincipalId,
        request: Request<'_>,
        map: impl FnOnce(Response) -> Result<T, PolicyError>,
    ) -> Result<T, PolicyError> {
        self.execute_with_clock_mapped(principal, request, Instant::now, map)
    }

    fn execute_with_clock_mapped<T>(
        &self,
        principal: &PrincipalId,
        request: Request<'_>,
        clock: impl Fn() -> Instant,
        map: impl FnOnce(Response) -> Result<T, PolicyError>,
    ) -> Result<T, PolicyError> {
        let grant = self.grants.get(request.grant).ok_or(PolicyError::Denied)?;
        if grant.revoked
            || clock() >= grant.expires
            || &grant.spec.principal != principal
            || &grant.spec.provider != request.provider
            || !grant.spec.allowed.supports(request.operation.capability())
        {
            return Err(PolicyError::Denied);
        }
        let provider = self
            .providers
            .get(request.provider)
            .ok_or(PolicyError::Denied)?;
        if !provider
            .capabilities()
            .supports(request.operation.capability())
        {
            return Err(PolicyError::Denied);
        }
        request.operation.validate(&grant.spec)?;
        let response = match request.operation {
            Operation::Inspect { path } => provider.inspect(path).map(Response::Entry),
            Operation::List {
                path,
                include_hidden,
                limits,
            } => provider
                .list(path, include_hidden, limits)
                .map(Response::Report),
            Operation::Search {
                path,
                query,
                include_hidden,
                limits,
            } => provider
                .search(path, query, include_hidden, limits)
                .map(Response::Report),
        };
        // Map backend errors before serialization; retain only the fixed policy error.
        let response = response.map_err(|_| PolicyError::Unavailable).and_then(map);
        if clock() >= grant.expires {
            return Err(PolicyError::Denied);
        }
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        cell::Cell,
        fs,
        os::unix::fs::symlink,
        path::PathBuf,
        sync::atomic::{AtomicUsize, Ordering},
    };
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            loop {
                let path = std::env::temp_dir().join(format!(
                    "gc-files-grant-{}-{}",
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

    fn principal() -> PrincipalId {
        PrincipalId::new("alice").unwrap()
    }
    fn provider() -> ProviderId {
        ProviderId::new("local-a").unwrap()
    }
    fn grant() -> GrantId {
        GrantId::new("grant-a").unwrap()
    }
    fn spec() -> GrantSpec {
        GrantSpec {
            id: grant(),
            principal: principal(),
            provider: provider(),
            allowed: Capabilities::new([
                Capability::Inspect,
                Capability::List,
                Capability::FilenameSearch,
            ]),
            max_limits: Limits {
                entries: 10,
                scanned: 30,
                depth: 2,
            },
            allow_hidden: false,
            ttl: Duration::from_secs(60),
        }
    }
    fn setup() -> (Fixture, Registry) {
        let f = Fixture::new();
        fs::create_dir(f.0.join("a")).unwrap();
        fs::create_dir(f.0.join("b")).unwrap();
        fs::create_dir(f.0.join("a/.hidden")).unwrap();
        fs::write(f.0.join("a/report"), b"fixture").unwrap();
        fs::write(f.0.join("a/.hidden/report"), b"hidden").unwrap();
        fs::write(f.0.join("b/report"), b"other").unwrap();
        symlink(f.0.join("b"), f.0.join("a/alias")).unwrap();
        let mut registry = Registry::default();
        registry.register(provider(), &f.0.join("a")).unwrap();
        registry
            .register(ProviderId::new("local-b").unwrap(), &f.0.join("b"))
            .unwrap();
        (f, registry)
    }
    fn inspect<'a>(p: &'a ProviderId, g: &'a GrantId, path: &'a str) -> Request<'a> {
        Request {
            provider: p,
            grant: g,
            operation: Operation::Inspect {
                path: Path::new(path),
            },
        }
    }
    #[test]
    fn labels_and_missing_grants_fail_closed() {
        for bad in ["", "../a", "a/b", "a b", "x\n", "é"] {
            assert!(PrincipalId::new(bad).is_err());
            assert!(ProviderId::new(bad).is_err());
            assert!(GrantId::new(bad).is_err());
        }
        assert!(GrantId::new(&"x".repeat(65)).is_err());
        let (_f, r) = setup();
        assert_eq!(
            r.execute(&principal(), inspect(&provider(), &grant(), "report"))
                .unwrap_err(),
            PolicyError::Denied
        );
    }
    #[test]
    fn exact_principal_and_provider_binding_and_no_rebinding() {
        let (f, mut r) = setup();
        r.issue(spec()).unwrap();
        let p = provider();
        let g = grant();
        assert!(
            matches!(r.execute(&principal(), inspect(&p, &g, "report")).unwrap(),
            Response::Entry(e) if e.bytes == Some(7))
        );
        assert_eq!(
            r.execute(&PrincipalId::new("bob").unwrap(), inspect(&p, &g, "report"))
                .unwrap_err(),
            PolicyError::Denied
        );
        assert_eq!(
            r.execute(
                &principal(),
                inspect(&ProviderId::new("local-b").unwrap(), &g, "report")
            )
            .unwrap_err(),
            PolicyError::Denied
        );
        assert_eq!(
            r.register(p.clone(), &f.0.join("b")).unwrap_err(),
            PolicyError::Conflict
        );
        assert_eq!(r.issue(spec()).unwrap_err(), PolicyError::Conflict);
        assert_eq!(
            r.execute(&principal(), inspect(&p, &g, "alias/report"))
                .unwrap_err(),
            PolicyError::Unavailable
        );
    }
    #[test]
    fn unsupported_grants_and_non_granted_operations_denied() {
        let (_f, mut r) = setup();
        let mut s = spec();
        s.allowed = Capabilities::new([Capability::Delete]);
        assert_eq!(r.issue(s).unwrap_err(), PolicyError::Denied);
        let mut s = spec();
        s.allowed = Capabilities::default();
        assert_eq!(r.issue(s).unwrap_err(), PolicyError::InvalidRequest);
        let mut s = spec();
        s.allowed = Capabilities::new([Capability::List]);
        r.issue(s).unwrap();
        assert_eq!(
            r.execute(&principal(), inspect(&provider(), &grant(), "report"))
                .unwrap_err(),
            PolicyError::Denied
        );
    }
    #[test]
    fn invalid_paths_hidden_paths_and_excess_limits_denied() {
        let (_f, mut r) = setup();
        r.issue(spec()).unwrap();
        let p = provider();
        let g = grant();
        for path in [
            "",
            "../b/report",
            "/etc/passwd",
            "a//b",
            "./report",
            "report/",
            "a/../b",
        ] {
            assert_eq!(
                r.execute(&principal(), inspect(&p, &g, path)).unwrap_err(),
                PolicyError::InvalidRequest
            );
        }
        assert_eq!(
            r.execute(&principal(), inspect(&p, &g, ".hidden/report"))
                .unwrap_err(),
            PolicyError::Denied
        );
        let list = |hidden, limits| Request {
            provider: &p,
            grant: &g,
            operation: Operation::List {
                path: Path::new("."),
                include_hidden: hidden,
                limits,
            },
        };
        assert_eq!(
            r.execute(&principal(), list(true, spec().max_limits))
                .unwrap_err(),
            PolicyError::Denied
        );
        for limits in [
            Limits {
                entries: 11,
                ..spec().max_limits
            },
            Limits {
                scanned: 31,
                ..spec().max_limits
            },
            Limits {
                depth: 3,
                ..spec().max_limits
            },
        ] {
            assert_eq!(
                r.execute(&principal(), list(false, limits)).unwrap_err(),
                PolicyError::Denied
            );
        }
        assert_eq!(
            r.execute(
                &principal(),
                list(
                    false,
                    Limits {
                        entries: 0,
                        ..spec().max_limits
                    }
                )
            )
            .unwrap_err(),
            PolicyError::InvalidRequest
        );
        let report = r
            .execute(
                &principal(),
                list(
                    false,
                    Limits {
                        entries: 1,
                        ..spec().max_limits
                    },
                ),
            )
            .unwrap();
        assert!(
            matches!(report, Response::Report(report) if report.truncated && report.entries.len()==1)
        );
    }
    #[test]
    fn search_hidden_opt_in_and_malformed_query() {
        let (_f, mut r) = setup();
        let mut s = spec();
        s.allow_hidden = true;
        r.issue(s).unwrap();
        let p = provider();
        let g = grant();
        let search = |query, hidden| Request {
            provider: &p,
            grant: &g,
            operation: Operation::Search {
                path: Path::new("."),
                query,
                include_hidden: hidden,
                limits: spec().max_limits,
            },
        };
        assert!(
            matches!(r.execute(&principal(), search("report", false)).unwrap(), Response::Report(r) if r.entries.len()==1)
        );
        assert!(
            matches!(r.execute(&principal(), search("report", true)).unwrap(), Response::Report(r) if r.entries.len()==2)
        );
        for query in ["", "a\0"] {
            assert_eq!(
                r.execute(&principal(), search(query, false)).unwrap_err(),
                PolicyError::InvalidRequest
            );
        }
        assert_eq!(
            r.execute(&principal(), search(&"x".repeat(1025), false))
                .unwrap_err(),
            PolicyError::InvalidRequest
        );
    }
    #[test]
    fn expiry_boundary_and_post_operation_expiry_discard_payload() {
        let (_f, mut r) = setup();
        let now = Instant::now();
        r.issue_at(spec(), now).unwrap();
        let p = provider();
        let g = grant();
        let request = || inspect(&p, &g, "report");
        assert!(r
            .execute_with_clock(&principal(), request(), || now)
            .is_ok());
        let end = now + spec().ttl;
        assert_eq!(
            r.execute_with_clock(&principal(), request(), || end)
                .unwrap_err(),
            PolicyError::Denied
        );
        let calls = Cell::new(0);
        assert_eq!(
            r.execute_with_clock(&principal(), request(), || {
                let count = calls.get();
                calls.set(count + 1);
                if count == 0 {
                    now
                } else {
                    end
                }
            })
            .unwrap_err(),
            PolicyError::Denied
        );
        assert_eq!(calls.get(), 2);
    }
    #[test]
    fn expiry_during_response_mapping_discards_encoded_payload() {
        let (_f, mut r) = setup();
        let now = Instant::now();
        r.issue_at(spec(), now).unwrap();
        let mapped = Cell::new(false);
        let end = now + spec().ttl;
        let result = r.execute_with_clock_mapped(
            &principal(),
            inspect(&provider(), &grant(), "report"),
            || if mapped.get() { end } else { now },
            |_| {
                mapped.set(true);
                Ok(vec![1, 2, 3])
            },
        );
        assert!(mapped.get());
        assert_eq!(result.unwrap_err(), PolicyError::Denied);
    }

    #[test]
    fn revoked_ids_not_reusable_and_bad_ttl_denied() {
        let (_f, mut r) = setup();
        for ttl in [Duration::ZERO, MAX_TTL + Duration::from_secs(1)] {
            let mut s = spec();
            s.ttl = ttl;
            assert_eq!(r.issue(s).unwrap_err(), PolicyError::InvalidRequest);
        }
        r.issue(spec()).unwrap();
        r.revoke(&grant()).unwrap();
        r.revoke(&grant()).unwrap();
        assert_eq!(
            r.execute(&principal(), inspect(&provider(), &grant(), "report"))
                .unwrap_err(),
            PolicyError::Denied
        );
        assert_eq!(r.issue(spec()).unwrap_err(), PolicyError::Conflict);
    }
    #[test]
    fn capacity_is_bounded_including_revoked_grants() {
        let (f, mut r) = setup();
        for i in 2..MAX_PROVIDERS {
            r.register(ProviderId::new(&format!("p-{i}")).unwrap(), &f.0.join("a"))
                .unwrap();
        }
        assert_eq!(
            r.register(ProviderId::new("overflow").unwrap(), &f.0.join("a"))
                .unwrap_err(),
            PolicyError::Capacity
        );
        for i in 0..MAX_GRANTS {
            let mut s = spec();
            s.id = GrantId::new(&format!("g-{i}")).unwrap();
            let id = s.id.clone();
            r.issue(s).unwrap();
            r.revoke(&id).unwrap();
        }
        assert_eq!(r.issue(spec()).unwrap_err(), PolicyError::Capacity);
    }
    #[test]
    fn pinned_provider_does_not_follow_replaced_host_path() {
        let (f, mut r) = setup();
        r.issue(spec()).unwrap();
        fs::rename(f.0.join("a"), f.0.join("moved")).unwrap();
        fs::create_dir(f.0.join("a")).unwrap();
        fs::write(f.0.join("a/report"), b"replacement").unwrap();
        assert!(
            matches!(r.execute(&principal(), inspect(&provider(), &grant(), "report")).unwrap(),
            Response::Entry(e) if e.bytes == Some(7))
        );
        assert_eq!(fs::read(f.0.join("moved/report")).unwrap(), b"fixture");
    }
}
