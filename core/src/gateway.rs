// SPDX-License-Identifier: GPL-3.0-or-later
//! Bounded development JSON boundary for trusted in-process dispatch only.
//! No listener, authentication, session establishment or administrative commands.
use crate::{
    access::{
        GrantId, Operation, PolicyError, PrincipalId, ProviderId, Registry, Request, Response,
        SessionId,
    },
    provider::Capability,
    scoped::browse_path,
    Entry, Kind, Limits,
};
use serde_core::de::{self, Deserialize, Deserializer, MapAccess, Visitor};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    ffi::OsString,
    fmt,
    io::Read,
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
};

pub const MAX_REQUEST_BYTES: usize = 16 * 1024;
pub const MAX_RESPONSE_BYTES: usize = 1024 * 1024;
pub const MAX_WIRE_ENTRIES: usize = 64;
pub const MAX_WIRE_SCAN: usize = 10_000;
pub const MAX_WIRE_DEPTH: usize = 16;
const VERSION: u64 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DecodeError {
    Invalid,
    TooLarge,
    Version,
}

enum Scalar {
    Text(String),
    Number(u64),
    Bool(bool),
}

impl<'de> Deserialize<'de> for Scalar {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct ScalarVisitor;
        impl Visitor<'_> for ScalarVisitor {
            type Value = Scalar;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a string, unsigned integer or boolean")
            }
            fn visit_str<E: de::Error>(self, value: &str) -> Result<Scalar, E> {
                Ok(Scalar::Text(value.to_owned()))
            }
            fn visit_string<E: de::Error>(self, value: String) -> Result<Scalar, E> {
                Ok(Scalar::Text(value))
            }
            fn visit_u64<E: de::Error>(self, value: u64) -> Result<Scalar, E> {
                Ok(Scalar::Number(value))
            }
            fn visit_bool<E: de::Error>(self, value: bool) -> Result<Scalar, E> {
                Ok(Scalar::Bool(value))
            }
        }
        d.deserialize_any(ScalarVisitor)
    }
}

struct Fields(BTreeMap<String, Scalar>);
impl<'de> Deserialize<'de> for Fields {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct FieldsVisitor;
        impl<'de> Visitor<'de> for FieldsVisitor {
            type Value = Fields;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("one flat discovery request object")
            }
            fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Fields, M::Error> {
                let mut fields = BTreeMap::new();
                while let Some(key) = map.next_key::<String>()? {
                    if !matches!(
                        key.as_str(),
                        "version"
                            | "operation"
                            | "provider"
                            | "grant"
                            | "path_hex"
                            | "include_hidden"
                            | "entries"
                            | "scanned"
                            | "depth"
                            | "query"
                    ) || fields.contains_key(&key)
                    {
                        return Err(de::Error::custom("unknown or duplicate request field"));
                    }
                    fields.insert(key, map.next_value::<Scalar>()?);
                }
                Ok(Fields(fields))
            }
        }
        d.deserialize_map(FieldsVisitor)
    }
}

impl Fields {
    fn text(&mut self, key: &str) -> Result<String, DecodeError> {
        match self.0.remove(key) {
            Some(Scalar::Text(value)) => Ok(value),
            _ => Err(DecodeError::Invalid),
        }
    }
    fn number(&mut self, key: &str) -> Result<u64, DecodeError> {
        match self.0.remove(key) {
            Some(Scalar::Number(value)) => Ok(value),
            _ => Err(DecodeError::Invalid),
        }
    }
    fn boolean(&mut self, key: &str) -> Result<bool, DecodeError> {
        match self.0.remove(key) {
            Some(Scalar::Bool(value)) => Ok(value),
            _ => Err(DecodeError::Invalid),
        }
    }
    fn limits(&mut self) -> Result<Limits, DecodeError> {
        let entries = usize::try_from(self.number("entries")?).map_err(|_| DecodeError::Invalid)?;
        let scanned = usize::try_from(self.number("scanned")?).map_err(|_| DecodeError::Invalid)?;
        let depth = usize::try_from(self.number("depth")?).map_err(|_| DecodeError::Invalid)?;
        if !(1..=MAX_WIRE_ENTRIES).contains(&entries)
            || !(1..=MAX_WIRE_SCAN).contains(&scanned)
            || depth > MAX_WIRE_DEPTH
        {
            return Err(DecodeError::Invalid);
        }
        Ok(Limits {
            entries,
            scanned,
            depth,
        })
    }
}

fn decode_path(text: &str) -> Result<PathBuf, DecodeError> {
    if text.is_empty() || text.len() > 8192 || text.len() % 2 != 0 {
        return Err(DecodeError::Invalid);
    }
    fn nibble(b: u8) -> Result<u8, DecodeError> {
        match b {
            b'0'..=b'9' => Ok(b - b'0'),
            b'a'..=b'f' => Ok(b - b'a' + 10),
            _ => Err(DecodeError::Invalid),
        }
    }
    let mut raw = Vec::with_capacity(text.len() / 2);
    for pair in text.as_bytes().chunks_exact(2) {
        raw.push(nibble(pair[0])? * 16 + nibble(pair[1])?);
    }
    let path = PathBuf::from(OsString::from_vec(raw));
    browse_path(&path).map_err(|_| DecodeError::Invalid)?;
    Ok(path)
}

fn encode_path(path: &Path) -> Result<String, PolicyError> {
    browse_path(path).map_err(|_| PolicyError::Unavailable)?;
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let raw = path.as_os_str().as_bytes();
    let mut out = String::with_capacity(raw.len() * 2);
    for byte in raw {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 15) as usize] as char);
    }
    Ok(out)
}

enum Command {
    Inspect,
    List {
        hidden: bool,
        limits: Limits,
    },
    Search {
        hidden: bool,
        limits: Limits,
        query: String,
    },
}
struct Decoded {
    provider: ProviderId,
    grant: GrantId,
    path: PathBuf,
    command: Command,
}
impl Decoded {
    fn request(&self) -> Request<'_> {
        let operation = match &self.command {
            Command::Inspect => Operation::Inspect { path: &self.path },
            Command::List { hidden, limits } => Operation::List {
                path: &self.path,
                include_hidden: *hidden,
                limits: *limits,
            },
            Command::Search {
                hidden,
                limits,
                query,
            } => Operation::Search {
                path: &self.path,
                include_hidden: *hidden,
                limits: *limits,
                query,
            },
        };
        Request {
            provider: &self.provider,
            grant: &self.grant,
            operation,
        }
    }
}

fn decode(input: &[u8]) -> Result<Decoded, DecodeError> {
    if input.len() > MAX_REQUEST_BYTES {
        return Err(DecodeError::TooLarge);
    }
    let mut fields: Fields = serde_json::from_slice(input).map_err(|_| DecodeError::Invalid)?;
    if fields.number("version")? != VERSION {
        return Err(DecodeError::Version);
    }
    let provider = ProviderId::new(&fields.text("provider")?).map_err(|_| DecodeError::Invalid)?;
    let grant = GrantId::new(&fields.text("grant")?).map_err(|_| DecodeError::Invalid)?;
    let path = decode_path(&fields.text("path_hex")?)?;
    let command = match fields.text("operation")?.as_str() {
        "inspect" => Command::Inspect,
        "list" => {
            let hidden = fields.boolean("include_hidden")?;
            let limits = fields.limits()?;
            // List cannot recursively traverse; reject ambiguous depth.
            if limits.depth != 0 {
                return Err(DecodeError::Invalid);
            }
            Command::List { hidden, limits }
        }
        "search" => {
            let hidden = fields.boolean("include_hidden")?;
            let limits = fields.limits()?;
            let query = fields.text("query")?;
            if query.is_empty() || query.len() > 1024 || query.as_bytes().contains(&0) {
                return Err(DecodeError::Invalid);
            }
            Command::Search {
                hidden,
                limits,
                query,
            }
        }
        _ => return Err(DecodeError::Invalid),
    };
    if !fields.0.is_empty() {
        return Err(DecodeError::Invalid);
    }
    Ok(Decoded {
        provider,
        grant,
        path,
        command,
    })
}

fn encode_entry(entry: Entry) -> Result<Value, PolicyError> {
    let kind = match entry.kind {
        Kind::File => "file",
        Kind::Directory => "directory",
        Kind::Symlink => "symlink",
        Kind::Other => "other",
    };
    // Decimal string keeps the full u64 exact for JavaScript clients.
    Ok(json!({"path_hex": encode_path(&entry.path)?, "kind": kind,
        "bytes": entry.bytes.map(|b| b.to_string())}))
}

fn encode(response: Response) -> Result<Vec<u8>, PolicyError> {
    let value = match response {
        Response::Entry(entry) => {
            json!({"version": VERSION, "status":"ok", "entry":encode_entry(entry)?})
        }
        Response::Report(report) => {
            if report.entries.len() > MAX_WIRE_ENTRIES || report.scanned > MAX_WIRE_SCAN {
                return Err(PolicyError::Unavailable);
            }
            let entries = report
                .entries
                .into_iter()
                .map(encode_entry)
                .collect::<Result<Vec<_>, _>>()?;
            json!({"version":VERSION,"status":"ok","entries":entries,
                "scanned":report.scanned,"skipped_errors":report.skipped_errors,"truncated":report.truncated,
                "incomplete":report.truncated || report.skipped_errors != 0})
        }
    };
    // All fields and entry count/path lengths are bounded before serialization.
    let bytes = serde_json::to_vec(&value).map_err(|_| PolicyError::Unavailable)?;
    if bytes.len() > MAX_RESPONSE_BYTES {
        return Err(PolicyError::Unavailable);
    }
    Ok(bytes)
}

fn error(code: &'static str) -> Vec<u8> {
    // Fixed error names only, no request or backend data.
    format!(r#"{{"version":1,"status":"error","code":"{code}"}}"#).into_bytes()
}

/// Decode one bounded JSON document and dispatch under an already authenticated
/// principal supplied by the trusted caller. Not a network endpoint.
/// Expiry is rechecked by Registry after response serialization and before returning.
pub fn dispatch(registry: &Registry, principal: &PrincipalId, input: &[u8]) -> Vec<u8> {
    let decoded = match decode(input) {
        Ok(value) => value,
        Err(DecodeError::Invalid) => return error("invalid_request"),
        Err(DecodeError::TooLarge) => return error("request_too_large"),
        Err(DecodeError::Version) => return error("unsupported_version"),
    };
    match registry.execute_mapped(principal, decoded.request(), encode) {
        Ok(bytes) => bytes,
        Err(PolicyError::InvalidRequest) => error("invalid_request"),
        Err(PolicyError::Denied) => error("denied"),
        Err(_) => error("unavailable"),
    }
}

/// The trusted verifier must independently establish current authentication and
/// exact Files target permission. This is an application contract, not a token.
#[derive(Clone, PartialEq, Eq)]
pub struct SessionBinding {
    principal: PrincipalId,
    session: SessionId,
}

impl SessionBinding {
    /// Construct only from a trusted verifier's authenticated result.
    pub fn new(principal: PrincipalId, session: SessionId) -> Self {
        Self { principal, session }
    }
}

/// Minimized authorization target; deliberately excludes path and search text.
pub struct DiscoveryTarget<'a> {
    pub provider: &'a ProviderId,
    pub grant: &'a GrantId,
    pub capability: Capability,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerificationError {
    Denied,
    Unavailable,
}

enum ReadError {
    TooLarge,
    Unavailable,
}

/// Read one already framed, EOF-delimited body. Never buffer more than the
/// protocol cap plus one sentinel byte; do not retry read failures indefinitely.
/// The caller owns actual framing, deadlines and connection lifecycle.
fn read_body(reader: &mut impl Read) -> Result<Vec<u8>, ReadError> {
    let mut body = Vec::with_capacity(MAX_REQUEST_BYTES);
    let mut chunk = [0u8; 1024];
    loop {
        let remaining = MAX_REQUEST_BYTES + 1 - body.len();
        let window = remaining.min(chunk.len());
        let n = reader
            .read(&mut chunk[..window])
            .map_err(|_| ReadError::Unavailable)?;
        if n == 0 {
            return Ok(body);
        }
        if n > window {
            return Err(ReadError::Unavailable);
        }
        if n > MAX_REQUEST_BYTES - body.len() {
            return Err(ReadError::TooLarge);
        }
        body.extend_from_slice(&chunk[..n]);
    }
}

/// Transport-neutral development harness. The verifier is supplied exclusively
/// by trusted host code and must check current exact-target authorization,
/// issuer/audience/client/session validity and revocation on each invocation.
/// There is no permissive default. Never construct its result from client claims.
/// No HTTP framing, listener, real Identity integration or delivery guarantee.
pub fn dispatch_reader(
    registry: &Registry,
    reader: &mut impl Read,
    mut verify: impl FnMut(&DiscoveryTarget<'_>) -> Result<SessionBinding, VerificationError>,
) -> Vec<u8> {
    let body = match read_body(reader) {
        Ok(body) => body,
        Err(ReadError::TooLarge) => return error("request_too_large"),
        Err(ReadError::Unavailable) => return error("unavailable"),
    };
    let decoded = match decode(&body) {
        Ok(value) => value,
        Err(DecodeError::Invalid) => return error("invalid_request"),
        Err(DecodeError::TooLarge) => return error("request_too_large"),
        Err(DecodeError::Version) => return error("unsupported_version"),
    };
    let target = DiscoveryTarget {
        provider: &decoded.provider,
        grant: &decoded.grant,
        capability: decoded.request().operation.capability(),
    };
    let initial = match verify(&target) {
        Ok(binding) => binding,
        Err(_) => return error("denied"),
    };
    // The registry checks the grant before dispatch and again after mapping.
    // Map only a successful result; discard it if the exact session changes,
    // is revoked, or current verification becomes unavailable.
    let result = registry.execute_mapped(&initial.principal, decoded.request(), |response| {
        let payload = encode(response)?;
        match verify(&target) {
            Ok(binding) if binding == initial => Ok(payload),
            _ => Err(PolicyError::Denied),
        }
    });
    match result {
        Ok(bytes) => bytes,
        Err(PolicyError::InvalidRequest) => error("invalid_request"),
        Err(PolicyError::Denied) => error("denied"),
        Err(_) => error("unavailable"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        access::GrantSpec,
        provider::{Capabilities, Capability},
        Report,
    };
    use std::{
        fs,
        os::unix::fs::symlink,
        sync::atomic::{AtomicUsize, Ordering},
        time::Duration,
    };
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            loop {
                let path = std::env::temp_dir().join(format!(
                    "gc-files-codec-{}-{}",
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
        PrincipalId::new("fixture-user").unwrap()
    }
    fn setup() -> (Fixture, Registry) {
        let f = Fixture::new();
        fs::create_dir(f.0.join("root")).unwrap();
        fs::create_dir(f.0.join("other")).unwrap();
        fs::write(f.0.join("root/report"), b"fixture").unwrap();
        fs::write(f.0.join("root/.hidden"), b"secret").unwrap();
        fs::write(
            f.0.join("root")
                .join(OsString::from_vec(b"raw-\xff".to_vec())),
            b"raw",
        )
        .unwrap();
        fs::write(f.0.join("other/report"), b"outside").unwrap();
        symlink(f.0.join("other"), f.0.join("root/alias")).unwrap();
        let mut r = Registry::default();
        let p = ProviderId::new("local-a").unwrap();
        r.register(p.clone(), &f.0.join("root")).unwrap();
        r.register(ProviderId::new("local-b").unwrap(), &f.0.join("other"))
            .unwrap();
        r.issue(GrantSpec {
            id: GrantId::new("grant-a").unwrap(),
            principal: principal(),
            provider: p,
            allowed: Capabilities::new([
                Capability::Inspect,
                Capability::List,
                Capability::FilenameSearch,
            ]),
            max_limits: Limits {
                entries: MAX_WIRE_ENTRIES,
                scanned: MAX_WIRE_SCAN,
                depth: MAX_WIRE_DEPTH,
            },
            allow_hidden: false,
            ttl: Duration::from_secs(60),
        })
        .unwrap();
        (f, r)
    }
    fn inspect() -> Value {
        json!({"version":1,"operation":"inspect","provider":"local-a","grant":"grant-a","path_hex":"7265706f7274"})
    }
    fn list() -> Value {
        json!({"version":1,"operation":"list","provider":"local-a","grant":"grant-a","path_hex":"2e",
            "include_hidden":false,"entries":64,"scanned":10000,"depth":0})
    }
    fn send(r: &Registry, p: &PrincipalId, value: &Value) -> Value {
        serde_json::from_slice(&dispatch(r, p, &serde_json::to_vec(value).unwrap())).unwrap()
    }
    fn code(r: &Registry, raw: &[u8], expected: &str) {
        let bytes = dispatch(r, &principal(), raw);
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value, json!({"version":1,"status":"error","code":expected}));
    }

    #[test]
    fn strict_json_shape_duplicate_unknown_wrong_types_and_trailing_data() {
        let (_f, r) = setup();
        let raw = serde_json::to_string(&inspect()).unwrap();
        for suffix in [
            r#","grant":"grant-a"}"#,
            r#","gr\u0061nt":"grant-a"}"#,
            r#","principal":"fixture-user"}"#,
            r#","root":"/tmp"}"#,
            r#","include_hidden":false}"#,
            r#","query":"report"}"#,
        ] {
            let bad = format!("{}{suffix}", &raw[..raw.len() - 1]);
            code(&r, bad.as_bytes(), "invalid_request");
        }
        for bad in [
            b"null".as_slice(),
            b"[]",
            b"{}",
            b"\xff",
            b"{\"version\":1}{}",
            b"{\"version\":[]}",
        ] {
            code(&r, bad, "invalid_request");
        }
        let mut bad = inspect();
        for value in [
            json!("1"),
            json!(1.0),
            json!(-1),
            json!(null),
            json!({"n":1}),
        ] {
            bad["version"] = value;
            code(&r, &serde_json::to_vec(&bad).unwrap(), "invalid_request");
        }
        bad["version"] = json!(2);
        code(
            &r,
            &serde_json::to_vec(&bad).unwrap(),
            "unsupported_version",
        );
    }

    #[test]
    fn limits_and_query_validation_fail_closed() {
        let (_f, r) = setup();
        for (key, value) in [
            ("entries", json!(65)),
            ("entries", json!(0)),
            ("scanned", json!(10001)),
            ("depth", json!(1)),
            ("depth", json!(17)),
            ("include_hidden", json!("false")),
            ("entries", json!(18446744073709551615u64)),
        ] {
            let mut bad = list();
            bad[key] = value;
            code(&r, &serde_json::to_vec(&bad).unwrap(), "invalid_request");
        }
        let mut search = list();
        search["operation"] = json!("search");
        for query in [json!(""), json!("x".repeat(1025)), json!("a\0b"), json!([])] {
            search["query"] = query;
            code(&r, &serde_json::to_vec(&search).unwrap(), "invalid_request");
        }
        search["query"] = json!("report");
        search["depth"] = json!(17);
        code(&r, &serde_json::to_vec(&search).unwrap(), "invalid_request");
        code(&r, &vec![b' '; MAX_REQUEST_BYTES + 1], "request_too_large");
        let mut padded = serde_json::to_vec(&inspect()).unwrap();
        padded.resize(MAX_REQUEST_BYTES, b' ');
        assert_eq!(
            serde_json::from_slice::<Value>(&dispatch(&r, &principal(), &padded)).unwrap()
                ["status"],
            "ok"
        );
        padded.push(b' ');
        code(&r, &padded, "request_too_large");
    }

    #[test]
    fn canonical_byte_paths_and_no_hidden_or_symlink_bypass() {
        let (_f, r) = setup();
        let mut req = inspect();
        for path in [
            "",
            "0",
            "GG",
            "2E",
            "00",
            "2f",
            "2e2e",
            "612f2f62",
            "612f2e",
            "7265706f72742f",
        ] {
            req["path_hex"] = json!(path);
            code(&r, &serde_json::to_vec(&req).unwrap(), "invalid_request");
        }
        req["path_hex"] = json!("2e".repeat(4097));
        code(&r, &serde_json::to_vec(&req).unwrap(), "invalid_request");
        req["path_hex"] = json!("2e68696464656e");
        code(&r, &serde_json::to_vec(&req).unwrap(), "denied");
        req["path_hex"] = json!("616c6961732f7265706f7274");
        code(&r, &serde_json::to_vec(&req).unwrap(), "unavailable");
        req["path_hex"] = json!("7261772dff");
        let result = send(&r, &principal(), &req);
        assert_eq!(
            result["entry"],
            json!({"path_hex":"7261772dff","kind":"file","bytes":"3"})
        );
    }

    #[test]
    fn grant_binding_and_revocation_are_preserved() {
        let (_f, mut r) = setup();
        let mut req = inspect();
        req["provider"] = json!("local-b");
        code(&r, &serde_json::to_vec(&req).unwrap(), "denied");
        req["provider"] = json!("local-a");
        req["grant"] = json!("missing");
        code(&r, &serde_json::to_vec(&req).unwrap(), "denied");
        assert_eq!(
            send(&r, &PrincipalId::new("other-user").unwrap(), &inspect())["code"],
            "denied"
        );
        let mut hidden = list();
        hidden["include_hidden"] = json!(true);
        code(&r, &serde_json::to_vec(&hidden).unwrap(), "denied");
        r.revoke(&GrantId::new("grant-a").unwrap()).unwrap();
        code(&r, &serde_json::to_vec(&inspect()).unwrap(), "denied");
    }

    #[test]
    fn typed_responses_preserve_metadata_and_partial_results() {
        let (f, r) = setup();
        let result = send(&r, &principal(), &inspect());
        assert_eq!(
            result,
            json!({"version":1,"status":"ok","entry":{"path_hex":"7265706f7274","kind":"file","bytes":"7"}})
        );
        let mut req = list();
        req["entries"] = json!(1);
        let partial = send(&r, &principal(), &req);
        assert_eq!(partial["entries"].as_array().unwrap().len(), 1);
        assert_eq!(partial["incomplete"], true);
        assert_eq!(partial["truncated"], true);
        req["operation"] = json!("search");
        req["entries"] = json!(64);
        req["query"] = json!("REPORT");
        req["depth"] = json!(4);
        let search = send(&r, &principal(), &req);
        assert_eq!(search["entries"].as_array().unwrap().len(), 1);
        assert_eq!(search["entries"][0]["path_hex"], "7265706f7274");
        assert!(!search.to_string().contains(f.0.to_str().unwrap()));
        assert_eq!(fs::read(f.0.join("root/report")).unwrap(), b"fixture");
    }

    #[test]
    fn output_bounds_and_exact_large_byte_counts() {
        let long = PathBuf::from("a".repeat(4096));
        let entry = Entry {
            path: long,
            kind: Kind::File,
            bytes: Some(u64::MAX),
        };
        let bytes = encode(Response::Report(Report {
            entries: vec![entry.clone(); MAX_WIRE_ENTRIES],
            scanned: MAX_WIRE_ENTRIES,
            skipped_errors: 0,
            truncated: false,
        }))
        .unwrap();
        assert!(bytes.len() <= MAX_RESPONSE_BYTES);
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["entries"][0]["bytes"], u64::MAX.to_string());
        assert_eq!(
            value["entries"][0]["path_hex"].as_str().unwrap().len(),
            8192
        );
        assert!(encode(Response::Report(Report {
            entries: vec![entry; MAX_WIRE_ENTRIES + 1],
            ..Report::default()
        }))
        .is_err());
        assert!(encode(Response::Entry(Entry {
            path: PathBuf::from("/outside"),
            kind: Kind::File,
            bytes: Some(1)
        }))
        .is_err());
    }

    #[test]
    fn deterministic_hostile_input_corpus_never_panics_or_echoes() {
        let (_f, r) = setup();
        for n in 0..=256 {
            let mut bytes = vec![b'['; n];
            bytes.extend(std::iter::repeat_n(b']', n));
            code(&r, &bytes, "invalid_request");
        }
        let raw = serde_json::to_vec(&inspect()).unwrap();
        for i in 0..raw.len() {
            let mut mutated = raw.clone();
            mutated[i] = 0xff;
            code(&r, &mutated, "invalid_request");
        }
    }

    fn fixture_binding() -> SessionBinding {
        SessionBinding::new(principal(), SessionId::new("fixture-session").unwrap())
    }

    fn reader_result(
        r: &Registry,
        reader: &mut impl Read,
        verify: impl FnMut(&DiscoveryTarget<'_>) -> Result<SessionBinding, VerificationError>,
    ) -> Value {
        serde_json::from_slice(&dispatch_reader(r, reader, verify)).unwrap()
    }

    struct Fragmented<'a> {
        remaining: &'a [u8],
        max: usize,
        total: usize,
    }
    impl Read for Fragmented<'_> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let n = self.remaining.len().min(self.max).min(buf.len());
            buf[..n].copy_from_slice(&self.remaining[..n]);
            self.remaining = &self.remaining[n..];
            self.total += n;
            Ok(n)
        }
    }

    #[test]
    fn reader_fragmentation_and_exact_target_revalidation() {
        let (_f, r) = setup();
        let raw = serde_json::to_vec(&inspect()).unwrap();
        let mut reader = Fragmented {
            remaining: &raw,
            max: 1,
            total: 0,
        };
        let mut calls = 0;
        let result = reader_result(&r, &mut reader, |target| {
            calls += 1;
            assert_eq!(target.provider, &ProviderId::new("local-a").unwrap());
            assert_eq!(target.grant, &GrantId::new("grant-a").unwrap());
            assert_eq!(target.capability, Capability::Inspect);
            Ok(fixture_binding())
        });
        assert_eq!(calls, 2);
        assert_eq!(reader.total, raw.len());
        assert_eq!(result["entry"]["bytes"], "7");
    }

    #[test]
    fn reader_bounds_and_malformed_bodies_never_verify() {
        let (_f, r) = setup();
        let mut raw = serde_json::to_vec(&inspect()).unwrap();
        raw.resize(MAX_REQUEST_BYTES, b' ');
        assert_eq!(
            reader_result(&r, &mut raw.as_slice(), |_| Ok(fixture_binding()))["status"],
            "ok"
        );
        raw.extend(std::iter::repeat_n(b' ', 4096));
        let mut reader = Fragmented {
            remaining: &raw,
            max: 37,
            total: 0,
        };
        let result = reader_result(&r, &mut reader, |_| {
            panic!("must not verify oversized body")
        });
        assert_eq!(result["code"], "request_too_large");
        assert_eq!(reader.total, MAX_REQUEST_BYTES + 1);
        for bytes in [b"".as_slice(), b"{}", b"{\"version\":1}{}", b"\xff"] {
            assert_eq!(
                reader_result(&r, &mut &*bytes, |_| panic!(
                    "must not verify malformed body"
                ))["code"],
                "invalid_request"
            );
        }
    }

    #[test]
    fn reader_failures_are_sanitized_and_never_dispatched() {
        struct Broken {
            sent: bool,
            kind: std::io::ErrorKind,
        }
        impl Read for Broken {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                if !self.sent {
                    self.sent = true;
                    buf[0] = b'{';
                    return Ok(1);
                }
                Err(std::io::Error::new(self.kind, "PRIVATE backend message"))
            }
        }
        let (_f, r) = setup();
        for kind in [
            std::io::ErrorKind::Interrupted,
            std::io::ErrorKind::TimedOut,
            std::io::ErrorKind::UnexpectedEof,
            std::io::ErrorKind::Other,
        ] {
            let value = reader_result(&r, &mut Broken { sent: false, kind }, |_| {
                panic!("must not verify incomplete read")
            });
            assert_eq!(
                value,
                json!({"version":1,"status":"error","code":"unavailable"})
            );
        }
    }

    #[test]
    fn reader_missing_or_unavailable_verification_denies_before_discovery() {
        let (_f, r) = setup();
        let raw = serde_json::to_vec(&inspect()).unwrap();
        for err in [VerificationError::Denied, VerificationError::Unavailable] {
            let mut calls = 0;
            let result = reader_result(&r, &mut raw.as_slice(), |_| {
                calls += 1;
                Err(err)
            });
            assert_eq!(calls, 1);
            assert_eq!(
                result,
                json!({"version":1,"status":"error","code":"denied"})
            );
        }
    }

    #[test]
    fn reader_post_encoding_revocation_or_changed_session_discards_payload() {
        let (_f, r) = setup();
        let raw = serde_json::to_vec(&inspect()).unwrap();
        for second in [
            Err(VerificationError::Denied),
            Err(VerificationError::Unavailable),
            Ok(SessionBinding::new(
                principal(),
                SessionId::new("other-session").unwrap(),
            )),
            Ok(SessionBinding::new(
                PrincipalId::new("other-user").unwrap(),
                SessionId::new("fixture-session").unwrap(),
            )),
        ] {
            let mut calls = 0;
            let result = reader_result(&r, &mut raw.as_slice(), |_| {
                calls += 1;
                if calls == 1 {
                    Ok(fixture_binding())
                } else {
                    second.clone()
                }
            });
            assert_eq!(calls, 2);
            assert_eq!(
                result,
                json!({"version":1,"status":"error","code":"denied"})
            );
        }
    }

    #[test]
    fn reader_verifier_does_not_replace_local_grant_enforcement() {
        let (_f, mut r) = setup();
        let mut foreign = inspect();
        foreign["provider"] = json!("local-b");
        let mut hidden = list();
        hidden["include_hidden"] = json!(true);
        for request in [foreign, hidden] {
            let raw = serde_json::to_vec(&request).unwrap();
            let mut calls = 0;
            let result = reader_result(&r, &mut raw.as_slice(), |_| {
                calls += 1;
                Ok(fixture_binding())
            });
            assert_eq!(calls, 1);
            assert_eq!(result["code"], "denied");
        }
        r.revoke(&GrantId::new("grant-a").unwrap()).unwrap();
        let raw = serde_json::to_vec(&inspect()).unwrap();
        assert_eq!(
            reader_result(&r, &mut raw.as_slice(), |_| Ok(fixture_binding()))["code"],
            "denied"
        );
    }

    #[test]
    fn reader_distinguishes_list_and_search_targets_and_preserves_partial_reports() {
        let (_f, r) = setup();
        let mut request = list();
        request["entries"] = json!(1);
        let raw = serde_json::to_vec(&request).unwrap();
        let result = reader_result(&r, &mut raw.as_slice(), |target| {
            assert_eq!(target.capability, Capability::List);
            Ok(fixture_binding())
        });
        assert_eq!(result["incomplete"], true);
        request["operation"] = json!("search");
        request["query"] = json!("report");
        let raw = serde_json::to_vec(&request).unwrap();
        let result = reader_result(&r, &mut raw.as_slice(), |target| {
            assert_eq!(target.capability, Capability::FilenameSearch);
            Ok(fixture_binding())
        });
        assert_eq!(result["entries"][0]["bytes"], "7");
    }
}
