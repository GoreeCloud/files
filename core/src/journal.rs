// SPDX-License-Identifier: GPL-3.0-or-later
//! Private, append-only copy intents and outcomes. Reconciliation never replays a write.
use crate::scoped::{CopyReceipt, ScopedRoot};
use rustix::{
    fs::{linkat, openat2, AtFlags, Dir, Mode, OFlags, ResolveFlags, CWD},
    process::geteuid,
};
use std::{
    collections::BTreeSet,
    fs::File,
    io::{self, Read, Write},
    os::{
        fd::AsRawFd,
        unix::{ffi::OsStrExt, fs::MetadataExt},
    },
    path::{Component, Path, PathBuf},
};

const MAX_RECORD: usize = 32768;
const MAX_COPY: u64 = 1024 * 1024 * 1024;
const PRIVATE: Mode = Mode::RUSR.union(Mode::WUSR);
const RESOLVE: ResolveFlags = ResolveFlags::NO_SYMLINKS.union(ResolveFlags::NO_MAGICLINKS);
const CHILD: ResolveFlags = RESOLVE
    .union(ResolveFlags::BENEATH)
    .union(ResolveFlags::NO_XDEV);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JournalStatus {
    Missing,
    InterruptedOrInProgress,
    Published { bytes: u64 },
    PublishedDurabilityUnconfirmed { bytes: u64 },
    CopyErrorUnconfirmed,
}

/// An observed operation state, not a guarantee of current destination contents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InventoryState {
    Observed(JournalStatus),
    UnreadableOrInvalid,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InventoryItem {
    pub id: String,
    pub state: InventoryState,
}

#[derive(Debug, Default)]
pub struct InventoryReport {
    pub operations: Vec<InventoryItem>,
    pub scanned: usize,
    pub unrecognized_entries: usize,
    pub scan_errors: usize,
    pub truncated: bool,
}

impl InventoryReport {
    /// A report with unknown or unreadable records cannot establish a complete inventory.
    pub fn incomplete(&self) -> bool {
        self.truncated
            || self.unrecognized_entries != 0
            || self.scan_errors != 0
            || self
                .operations
                .iter()
                .any(|item| item.state == InventoryState::UnreadableOrInvalid)
    }

    pub fn needs_review(&self) -> bool {
        self.incomplete()
            || self.operations.iter().any(|item| {
                !matches!(
                    item.state,
                    InventoryState::Observed(JournalStatus::Published { .. })
                )
            })
    }
}

pub struct Journal {
    dir: File,
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}
fn corrupt() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "invalid or inconsistent journal record; do not retry",
    )
}

fn valid_id(id: &str) -> io::Result<()> {
    if !(1..=64).contains(&id.len())
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(invalid(
            "operation ID must contain 1..=64 ASCII letters, digits, hyphens or underscores",
        ));
    }
    Ok(())
}

fn fd_path(file: &File) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}", file.as_raw_fd()))
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(DIGITS[(b >> 4) as usize] as char);
        out.push(DIGITS[(b & 15) as usize] as char);
    }
    out
}

fn is_hex(value: &str) -> bool {
    !value.is_empty()
        && value.len() % 2 == 0
        && value.len() <= 8192
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn valid_path(path: &Path, single: bool) -> bool {
    let raw = path.as_os_str().as_bytes();
    !raw.is_empty()
        && raw.len() <= 4096
        && !raw.contains(&0)
        && path.components().all(|c| matches!(c, Component::Normal(_)))
        && (!single || (path.components().count() == 1 && !raw.contains(&b'/')))
}

impl Journal {
    /// Use a pre-created, owner-only directory; never initialize or modify arbitrary directories.
    pub fn open(path: &Path) -> io::Result<Self> {
        let dir = File::from(openat2(
            CWD,
            path,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
            RESOLVE,
        )?);
        let m = dir.metadata()?;
        if m.uid() != geteuid().as_raw() || m.mode() & 0o7777 != 0o700 {
            return Err(invalid(
                "journal directory must be owned by the effective user with mode 0700",
            ));
        }
        Ok(Self { dir })
    }

    fn check_private(&self) -> io::Result<()> {
        let m = self.dir.metadata()?;
        if m.uid() != geteuid().as_raw() || m.mode() & 0o7777 != 0o700 {
            return Err(invalid("journal directory permissions changed"));
        }
        Ok(())
    }

    fn record(&self, name: &str, contents: &str) -> io::Result<()> {
        self.check_private()?;
        if contents.len() > MAX_RECORD {
            return Err(invalid("journal record too large"));
        }
        let mut tmp = File::from(openat2(
            &self.dir,
            ".",
            OFlags::TMPFILE | OFlags::RDWR | OFlags::CLOEXEC,
            PRIVATE,
            CHILD,
        )?);
        // Explicit permissions even if a restrictive umask was set.
        rustix::fs::fchmod(&tmp, PRIVATE)?;
        tmp.write_all(contents.as_bytes())?;
        tmp.sync_all()?;
        linkat(CWD, fd_path(&tmp), &self.dir, name, AtFlags::SYMLINK_FOLLOW)?;
        // An error after link may leave a visible record. Never execute on a failed intent commit.
        self.dir.sync_all()
    }

    fn read_record(&self, name: &str) -> io::Result<Option<String>> {
        self.check_private()?;
        let anchor = match openat2(
            &self.dir,
            name,
            OFlags::PATH | OFlags::CLOEXEC,
            Mode::empty(),
            CHILD,
        ) {
            Ok(fd) => File::from(fd),
            Err(e) if e == rustix::io::Errno::NOENT => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let before = anchor.metadata()?;
        if !before.is_file()
            || before.uid() != geteuid().as_raw()
            || before.mode() & 0o7777 != 0o600
            || before.nlink() != 1
            || before.len() > MAX_RECORD as u64
        {
            return Err(corrupt());
        }
        let input = File::open(fd_path(&anchor))?;
        let mut bytes = Vec::new();
        (&input)
            .take(MAX_RECORD as u64 + 1)
            .read_to_end(&mut bytes)?;
        let after = input.metadata()?;
        if bytes.len() > MAX_RECORD
            || bytes.len() as u64 != before.len()
            || before.len() != after.len()
            || before.mtime() != after.mtime()
            || before.mtime_nsec() != after.mtime_nsec()
            || before.ctime() != after.ctime()
            || before.ctime_nsec() != after.ctime_nsec()
        {
            return Err(corrupt());
        }
        String::from_utf8(bytes).map(Some).map_err(|_| corrupt())
    }

    fn begin(
        &self,
        id: &str,
        root: &ScopedRoot,
        source: &Path,
        destination: &Path,
        max_bytes: u64,
    ) -> io::Result<()> {
        valid_id(id)?;
        if !valid_path(source, false)
            || !valid_path(destination, true)
            || !(1..=MAX_COPY).contains(&max_bytes)
        {
            return Err(invalid("invalid copy paths or byte limit"));
        }
        let (dev, ino) = root.identity()?;
        let journal = self.dir.metadata()?;
        if (dev, ino) == (journal.dev(), journal.ino()) {
            return Err(invalid(
                "journal and copy root must be separate directories",
            ));
        }
        if self.status(id)? != JournalStatus::Missing {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "operation ID already recorded; inspect status; never replay",
            ));
        }
        let intent = format!(
            "gc-files-intent-v1\n{id}\n{dev}\n{ino}\n{max_bytes}\n{}\n{}\n",
            hex(source.as_os_str().as_bytes()),
            hex(destination.as_os_str().as_bytes())
        );
        self.record(&format!("{id}.intent"), &intent)
    }

    fn finish(&self, id: &str, status: &JournalStatus) -> io::Result<()> {
        let (kind, bytes) = match status {
            JournalStatus::Published { bytes } => ("published", *bytes),
            JournalStatus::PublishedDurabilityUnconfirmed { bytes } => {
                ("durability-unconfirmed", *bytes)
            }
            JournalStatus::CopyErrorUnconfirmed => ("copy-error-unconfirmed", 0),
            _ => return Err(invalid("nonterminal journal state")),
        };
        self.record(
            &format!("{id}.outcome"),
            &format!("gc-files-outcome-v1\n{id}\n{kind}\n{bytes}\n"),
        )
    }

    /// Record intent before invoking the existing no-clobber primitive.
    /// An error after intent creation must be investigated using status(), not replayed.
    pub fn copy_new(
        &self,
        id: &str,
        root: &ScopedRoot,
        source: &Path,
        destination: &Path,
        max_bytes: u64,
    ) -> io::Result<JournalStatus> {
        self.begin(id, root, source, destination, max_bytes)?;
        let status = match root.copy_new(source, destination, max_bytes) {
            Ok(CopyReceipt::Published { bytes }) => JournalStatus::Published { bytes },
            Ok(CopyReceipt::PublishedDurabilityUnconfirmed { bytes, .. }) => {
                JournalStatus::PublishedDurabilityUnconfirmed { bytes }
            }
            Err(_) => JournalStatus::CopyErrorUnconfirmed,
        };
        self.finish(id, &status).map_err(|e| {
            io::Error::other(format!(
                "copy outcome not durably recorded: {e}; inspect status, do not retry"
            ))
        })?;
        Ok(status)
    }

    /// Discover operation IDs without disclosing source/destination paths or replaying writes.
    /// Non-record names are counted, never opened or returned. No atomic snapshot.
    pub fn inventory(&self, limit: usize, scan_limit: usize) -> io::Result<InventoryReport> {
        if !(1..=10_000).contains(&limit) || !(1..=100_000).contains(&scan_limit) {
            return Err(invalid("inventory limits out of range"));
        }
        self.check_private()?;
        let mut directory = Dir::read_from(&self.dir)?;
        let mut report = InventoryReport::default();
        let mut ids = BTreeSet::new();
        for item in &mut directory {
            let item = match item {
                Ok(item) => item,
                Err(_) => {
                    report.scan_errors += 1;
                    break;
                }
            };
            let raw = item.file_name().to_bytes();
            if raw == b"." || raw == b".." {
                continue;
            }
            if report.scanned == scan_limit {
                report.truncated = true;
                break;
            }
            report.scanned += 1;
            let id = std::str::from_utf8(raw)
                .ok()
                .and_then(|name| {
                    name.strip_suffix(".intent")
                        .or_else(|| name.strip_suffix(".outcome"))
                })
                .filter(|id| valid_id(id).is_ok());
            let Some(id) = id else {
                report.unrecognized_entries += 1;
                continue;
            };
            if ids.contains(id) {
                continue;
            }
            if ids.len() == limit {
                report.truncated = true;
                break;
            }
            ids.insert(id.to_owned());
        }
        for id in ids {
            // Reuse the validated status reader for both records, not the enumerated file type.
            // Missing after enumeration is itself ambiguous (e.g. concurrent removal).
            let state = match self.status(&id) {
                Ok(JournalStatus::Missing) | Err(_) => InventoryState::UnreadableOrInvalid,
                Ok(status) => InventoryState::Observed(status),
            };
            report.operations.push(InventoryItem { id, state });
        }
        self.check_private()?;
        Ok(report)
    }

    /// Read-only reconciliation. Never infers success from the destination path.
    pub fn status(&self, id: &str) -> io::Result<JournalStatus> {
        valid_id(id)?;
        // Observe outcome first: a concurrently created intent cannot appear orphaned.
        let outcome = self.read_record(&format!("{id}.outcome"))?;
        let intent = self.read_record(&format!("{id}.intent"))?;
        let Some(intent) = intent else {
            return if outcome.is_none() {
                Ok(JournalStatus::Missing)
            } else {
                Err(corrupt())
            };
        };
        let fields: Vec<_> = intent.split('\n').collect();
        if fields.len() != 8
            || fields[0] != "gc-files-intent-v1"
            || fields[1] != id
            || !fields[7].is_empty()
            || fields[2].parse::<u64>().is_err()
            || fields[3].parse::<u64>().is_err()
            || !is_hex(fields[5])
            || !is_hex(fields[6])
        {
            return Err(corrupt());
        }
        let limit = fields[4].parse::<u64>().map_err(|_| corrupt())?;
        if !(1..=MAX_COPY).contains(&limit) {
            return Err(corrupt());
        }
        let Some(outcome) = outcome else {
            return Ok(JournalStatus::InterruptedOrInProgress);
        };
        let fields: Vec<_> = outcome.split('\n').collect();
        if fields.len() != 5
            || fields[0] != "gc-files-outcome-v1"
            || fields[1] != id
            || !fields[4].is_empty()
        {
            return Err(corrupt());
        }
        let bytes = fields[3].parse::<u64>().map_err(|_| corrupt())?;
        if bytes > limit {
            return Err(corrupt());
        }
        match fields[2] {
            "published" => Ok(JournalStatus::Published { bytes }),
            "durability-unconfirmed" => Ok(JournalStatus::PublishedDurabilityUnconfirmed { bytes }),
            "copy-error-unconfirmed" if bytes == 0 => Ok(JournalStatus::CopyErrorUnconfirmed),
            _ => Err(corrupt()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        os::unix::fs::{symlink, PermissionsExt},
        process::Command,
        sync::atomic::{AtomicU64, Ordering},
    };
    static NEXT: AtomicU64 = AtomicU64::new(0);
    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            loop {
                let p = std::env::temp_dir().join(format!(
                    "gc-files-journal-{}-{}",
                    std::process::id(),
                    NEXT.fetch_add(1, Ordering::Relaxed)
                ));
                match fs::create_dir(&p) {
                    Ok(()) => {
                        fs::set_permissions(&p, fs::Permissions::from_mode(0o700)).unwrap();
                        break Self(p);
                    }
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                    Err(e) => panic!("{e}"),
                }
            }
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }
    fn roots(f: &Fixture) -> (PathBuf, PathBuf) {
        let root = f.0.join("root");
        let log = f.0.join("journal");
        fs::create_dir(&root).unwrap();
        fs::create_dir(&log).unwrap();
        fs::set_permissions(&log, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(root.join("source"), b"fixture").unwrap();
        (root, log)
    }
    fn execute(j: &Journal, r: &ScopedRoot, id: &str) -> io::Result<JournalStatus> {
        j.copy_new(id, r, Path::new("source"), Path::new("new"), 100)
    }
    #[test]
    fn persists_receipt_and_refuses_duplicate_id() {
        let f = Fixture::new();
        let (root, log) = roots(&f);
        let j = Journal::open(&log).unwrap();
        let r = ScopedRoot::open(&root).unwrap();
        assert_eq!(j.status("op").unwrap(), JournalStatus::Missing);
        assert_eq!(
            execute(&j, &r, "op").unwrap(),
            JournalStatus::Published { bytes: 7 }
        );
        drop(j);
        let j = Journal::open(&log).unwrap();
        assert_eq!(
            j.status("op").unwrap(),
            JournalStatus::Published { bytes: 7 }
        );
        assert!(execute(&j, &r, "op").is_err());
        assert_eq!(fs::read(root.join("source")).unwrap(), b"fixture");
        assert_eq!(fs::read(root.join("new")).unwrap(), b"fixture");
        assert_eq!(
            fs::metadata(log.join("op.intent")).unwrap().mode() & 0o777,
            0o600
        );
    }
    #[test]
    fn collision_records_uncertainty_without_overwrite() {
        let f = Fixture::new();
        let (root, log) = roots(&f);
        fs::write(root.join("new"), b"prior").unwrap();
        let j = Journal::open(&log).unwrap();
        let r = ScopedRoot::open(&root).unwrap();
        assert_eq!(
            execute(&j, &r, "op").unwrap(),
            JournalStatus::CopyErrorUnconfirmed
        );
        assert_eq!(j.status("op").unwrap(), JournalStatus::CopyErrorUnconfirmed);
        assert_eq!(fs::read(root.join("new")).unwrap(), b"prior");
        assert!(execute(&j, &r, "op").is_err());
    }
    #[test]
    fn invalid_requests_and_permissions_fail_closed() {
        let f = Fixture::new();
        let (root, log) = roots(&f);
        let j = Journal::open(&log).unwrap();
        let r = ScopedRoot::open(&root).unwrap();
        for id in ["", "../x", "x.intent", "a/b", "é"] {
            assert!(execute(&j, &r, id).is_err());
        }
        assert!(j
            .copy_new("bad", &r, Path::new("../source"), Path::new("new"), 100)
            .is_err());
        assert!(j
            .copy_new("bad", &r, Path::new("source"), Path::new("new"), 0)
            .is_err());
        for dest in ["new/", "new/."] {
            assert!(j
                .copy_new("bad-dest", &r, Path::new("source"), Path::new(dest), 100)
                .is_err());
        }
        assert!(execute(&j, &ScopedRoot::open(&log).unwrap(), "same").is_err());
        assert_eq!(fs::read_dir(&log).unwrap().count(), 0);
        fs::set_permissions(&log, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(Journal::open(&log).is_err());
        assert!(j.status("bad").is_err());
        assert!(execute(&j, &r, "bad").is_err());
        symlink(&log, f.0.join("alias")).unwrap();
        assert!(Journal::open(&f.0.join("alias")).is_err());
        assert!(!root.join("new").exists());
    }
    #[test]
    fn corrupt_or_orphan_records_are_not_replayed() {
        let f = Fixture::new();
        let (root, log) = roots(&f);
        let j = Journal::open(&log).unwrap();
        let r = ScopedRoot::open(&root).unwrap();
        j.record(
            "orphan.outcome",
            "gc-files-outcome-v1\norphan\npublished\n7\n",
        )
        .unwrap();
        assert!(j.status("orphan").is_err());
        assert!(execute(&j, &r, "orphan").is_err());
        j.record("bad.intent", "not an intent").unwrap();
        assert!(j.status("bad").is_err());
        symlink(root.join("source"), log.join("linked.intent")).unwrap();
        assert!(j.status("linked").is_err());
        assert!(!root.join("new").exists());
    }
    #[test]
    fn inventory_classifies_receipts_and_intents_without_mutation() {
        let f = Fixture::new();
        let (root, log) = roots(&f);
        let j = Journal::open(&log).unwrap();
        let r = ScopedRoot::open(&root).unwrap();
        assert_eq!(
            execute(&j, &r, "published").unwrap(),
            JournalStatus::Published { bytes: 7 }
        );
        assert_eq!(
            execute(&j, &r, "collision").unwrap(),
            JournalStatus::CopyErrorUnconfirmed
        );
        for id in ["pending", "durability"] {
            j.begin(id, &r, Path::new("source"), Path::new("other"), 100)
                .unwrap();
        }
        j.finish(
            "durability",
            &JournalStatus::PublishedDurabilityUnconfirmed { bytes: 7 },
        )
        .unwrap();
        let snapshot = || {
            let mut files: Vec<_> = fs::read_dir(&log)
                .unwrap()
                .map(|e| {
                    let p = e.unwrap().path();
                    (p.file_name().unwrap().to_owned(), fs::read(&p).unwrap())
                })
                .collect();
            files.sort();
            files
        };
        let before = snapshot();
        let report = j.inventory(10, 100).unwrap();
        assert!(!report.incomplete() && report.needs_review());
        assert_eq!(report.scanned, 7);
        assert_eq!(
            report.operations,
            vec![
                InventoryItem {
                    id: "collision".into(),
                    state: InventoryState::Observed(JournalStatus::CopyErrorUnconfirmed)
                },
                InventoryItem {
                    id: "durability".into(),
                    state: InventoryState::Observed(
                        JournalStatus::PublishedDurabilityUnconfirmed { bytes: 7 }
                    )
                },
                InventoryItem {
                    id: "pending".into(),
                    state: InventoryState::Observed(JournalStatus::InterruptedOrInProgress)
                },
                InventoryItem {
                    id: "published".into(),
                    state: InventoryState::Observed(JournalStatus::Published { bytes: 7 })
                },
            ]
        );
        assert_eq!(j.inventory(10, 100).unwrap().operations, report.operations);
        assert_eq!(snapshot(), before);
        assert!(!root.join("other").exists());
    }

    #[test]
    fn inventory_reports_bad_records_and_unknown_names_without_opening_special_files() {
        use std::{ffi::OsString, os::unix::ffi::OsStringExt};
        let f = Fixture::new();
        let (root, log) = roots(&f);
        let j = Journal::open(&log).unwrap();
        j.record("broken.intent", "not a record").unwrap();
        j.record(
            "orphan.outcome",
            "gc-files-outcome-v1\norphan\npublished\n7\n",
        )
        .unwrap();
        symlink(root.join("source"), log.join("linked.intent")).unwrap();
        fs::hard_link(root.join("source"), log.join("hard.intent")).unwrap();
        rustix::fs::mknodat(
            rustix::fs::CWD,
            log.join("fifo.intent"),
            rustix::fs::FileType::Fifo,
            PRIVATE,
            0,
        )
        .unwrap();
        fs::write(log.join("private.note"), b"unrelated").unwrap();
        fs::write(log.join(OsString::from_vec(vec![0xff])), b"unrelated").unwrap();
        fs::write(log.join("bad.id.intent"), b"invalid name").unwrap();
        let report = j.inventory(20, 100).unwrap();
        assert!(report.incomplete() && report.needs_review());
        assert_eq!(report.scanned, 8);
        assert_eq!(report.unrecognized_entries, 3);
        assert_eq!(report.operations.len(), 5);
        assert!(report
            .operations
            .iter()
            .all(|item| item.state == InventoryState::UnreadableOrInvalid));
        assert_eq!(fs::read(root.join("source")).unwrap(), b"fixture");
        assert_eq!(fs::read_dir(&log).unwrap().count(), 8);
    }

    #[test]
    fn inventory_bounds_empty_complete_and_private_directory() {
        let f = Fixture::new();
        let (root, log) = roots(&f);
        let j = Journal::open(&log).unwrap();
        let r = ScopedRoot::open(&root).unwrap();
        let empty = j.inventory(1, 1).unwrap();
        assert!(!empty.incomplete() && !empty.needs_review());
        assert!(empty.operations.is_empty());
        fs::write(log.join("unknown"), b"fixture").unwrap();
        let unknown = j.inventory(1, 1).unwrap();
        assert!(unknown.incomplete() && unknown.needs_review());
        assert!(unknown.operations.is_empty());
        fs::remove_file(log.join("unknown")).unwrap();

        execute(&j, &r, "one").unwrap();
        let complete = j.inventory(1, 2).unwrap();
        assert!(!complete.incomplete() && !complete.needs_review());
        assert_eq!(complete.operations.len(), 1);
        assert!(j.inventory(1, 1).unwrap().truncated);
        j.begin("two", &r, Path::new("source"), Path::new("other"), 100)
            .unwrap();
        let partial = j.inventory(1, 100).unwrap();
        assert!(partial.truncated && partial.incomplete());
        assert_eq!(partial.operations.len(), 1);
        assert!(j.inventory(0, 1).is_err());
        assert!(j.inventory(1, 100_001).is_err());
        fs::set_permissions(&log, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(j.inventory(10, 100).is_err());
    }

    #[test]
    fn crash_worker() {
        let Ok(base) = std::env::var("GC_FILES_TEST_CRASH_FIXTURE") else {
            return;
        };
        let base = PathBuf::from(base);
        let r = ScopedRoot::open(&base.join("root")).unwrap();
        let j = Journal::open(&base.join("journal")).unwrap();
        j.begin(
            "interrupted",
            &r,
            Path::new("source"),
            Path::new("new"),
            100,
        )
        .unwrap();
        if std::env::var_os("GC_FILES_TEST_PUBLISH").is_some() {
            assert_eq!(
                r.copy_new(Path::new("source"), Path::new("new"), 100)
                    .unwrap(),
                CopyReceipt::Published { bytes: 7 }
            );
        }
        // Simulate abrupt process exit, before outcome is created. Not a power-loss simulation.
        std::process::exit(91);
    }
    #[test]
    fn abrupt_exit_before_or_after_publication_is_uncertain() {
        for publish in [false, true] {
            let f = Fixture::new();
            let (root, log) = roots(&f);
            let mut cmd = Command::new(std::env::current_exe().unwrap());
            cmd.args(["--exact", "journal::tests::crash_worker"])
                .env("GC_FILES_TEST_CRASH_FIXTURE", &f.0)
                .env_remove("GC_FILES_TEST_PUBLISH");
            if publish {
                cmd.env("GC_FILES_TEST_PUBLISH", "1");
            }
            assert_eq!(cmd.output().unwrap().status.code(), Some(91));
            let j = Journal::open(&log).unwrap();
            let r = ScopedRoot::open(&root).unwrap();
            assert_eq!(
                j.status("interrupted").unwrap(),
                JournalStatus::InterruptedOrInProgress
            );
            assert!(execute(&j, &r, "interrupted").is_err());
            assert_eq!(root.join("new").exists(), publish);
            assert_eq!(fs::read(root.join("source")).unwrap(), b"fixture");
        }
    }
    #[test]
    fn simultaneous_claims_have_one_winner() {
        let f = Fixture::new();
        let (root, log) = roots(&f);
        let barrier = std::sync::Barrier::new(2);
        let j = Journal::open(&log).unwrap();
        let r = ScopedRoot::open(&root).unwrap();
        let results = std::thread::scope(|s| {
            let a = s.spawn(|| {
                barrier.wait();
                execute(&j, &r, "race")
            });
            let b = s.spawn(|| {
                barrier.wait();
                execute(&j, &r, "race")
            });
            [a.join().unwrap(), b.join().unwrap()]
        });
        assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
        assert_eq!(
            j.status("race").unwrap(),
            JournalStatus::Published { bytes: 7 }
        );
        assert_eq!(fs::read(root.join("new")).unwrap(), b"fixture");
    }
}
