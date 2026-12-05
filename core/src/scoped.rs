// SPDX-License-Identifier: GPL-3.0-or-later
//! Linux-only scoped discovery and copy. No remote authorization or hostile-writer guarantee.
use crate::{Entry, Kind, Limits, Report};
use rustix::fs::{linkat, openat2, AtFlags, Dir, Mode, OFlags, ResolveFlags, CWD};
use std::{
    ffi::OsStr,
    fs::File,
    io::{self, Read},
    os::{
        fd::AsRawFd,
        unix::{ffi::OsStrExt, fs::MetadataExt},
    },
    path::{Component, Path, PathBuf},
};

const MAX_COPY: u64 = 1024 * 1024 * 1024;
const ROOT_RESOLVE: ResolveFlags = ResolveFlags::NO_SYMLINKS.union(ResolveFlags::NO_MAGICLINKS);
const CHILD_RESOLVE: ResolveFlags = ROOT_RESOLVE
    .union(ResolveFlags::BENEATH)
    .union(ResolveFlags::NO_XDEV);

pub struct ScopedRoot {
    root: File,
}

#[derive(Debug, PartialEq, Eq)]
pub enum CopyReceipt {
    Published { bytes: u64 },
    PublishedDurabilityUnconfirmed { bytes: u64, error: String },
}

/// Advisory metadata-only observation, not a reservation.
#[derive(Debug, PartialEq, Eq)]
pub struct CopyPlan {
    pub source_bytes: u64,
    pub destination_occupied: bool,
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn relative(path: &Path) -> io::Result<()> {
    if path.as_os_str().is_empty() || !path.components().all(|c| matches!(c, Component::Normal(_)))
    {
        return Err(invalid(
            "expected nonempty relative path without parent traversal",
        ));
    }
    Ok(())
}

// Canonical root-relative spelling; "." alone denotes the selected root.
pub(crate) fn browse_path(path: &Path) -> io::Result<()> {
    let raw = path.as_os_str().as_bytes();
    if raw == b"." {
        return Ok(());
    }
    if raw.len() > 4096
        || raw.contains(&0)
        || raw
            .split(|b| *b == b'/')
            .any(|p| p.is_empty() || p == b"." || p == b"..")
    {
        return Err(invalid("expected canonical root-relative path or ."));
    }
    Ok(())
}

fn metadata_entry(path: &Path, m: &std::fs::Metadata) -> Entry {
    let kind = if m.file_type().is_symlink() {
        Kind::Symlink
    } else if m.is_dir() {
        Kind::Directory
    } else if m.is_file() {
        Kind::File
    } else {
        Kind::Other
    };
    Entry {
        path: path.to_path_buf(),
        kind,
        bytes: (kind == Kind::File).then_some(m.len()),
    }
}

fn copy_args(source: &Path, destination: &Path, max_bytes: u64) -> io::Result<()> {
    relative(source)?;
    relative(destination)?;
    if destination.as_os_str().as_bytes().contains(&b'/')
        || destination.components().count() != 1
        || max_bytes == 0
        || max_bytes > MAX_COPY
    {
        return Err(invalid(
            "destination must be one name; byte limit must be 1..=1 GiB",
        ));
    }
    Ok(())
}

fn proc_fd(file: &File) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}", file.as_raw_fd()))
}

fn stable(a: &std::fs::Metadata, b: &std::fs::Metadata) -> bool {
    a.dev() == b.dev()
        && a.ino() == b.ino()
        && a.len() == b.len()
        && a.mtime() == b.mtime()
        && a.mtime_nsec() == b.mtime_nsec()
        && a.ctime() == b.ctime()
        && a.ctime_nsec() == b.ctime_nsec()
}

/// Depth-first streaming traversal; at most depth + 1 open directory streams.
struct ScopedSearch<'a> {
    query: &'a str,
    include_hidden: bool,
    limits: Limits,
    report: Report,
}

impl ScopedSearch<'_> {
    // Return true to stop globally at a scan/result limit. Depth truncation alone
    // does not prevent searching sibling directories.
    fn visit(
        &mut self,
        root: &ScopedRoot,
        path: &Path,
        depth: usize,
        expected: Option<(u64, u64)>,
    ) -> io::Result<bool> {
        let opened = openat2(
            &root.root,
            path,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
            CHILD_RESOLVE,
        )
        .map(File::from)
        .map_err(io::Error::from)
        .and_then(|fd| {
            let m = fd.metadata()?;
            if expected.is_some_and(|id| id != (m.dev(), m.ino())) {
                return Err(io::Error::other(
                    "directory identity changed before descent",
                ));
            }
            let dir = Dir::read_from(&fd)?;
            Ok((fd, dir, (m.dev(), m.ino())))
        });
        let (fd, mut dir, identity) = match opened {
            Ok(value) => value,
            Err(e) if depth == 0 => return Err(e),
            Err(_) => {
                self.report.skipped_errors += 1;
                return Ok(false);
            }
        };
        let mut stop = false;
        for item in &mut dir {
            let item = match item {
                Ok(item) => item,
                Err(_) => {
                    self.report.skipped_errors += 1;
                    break;
                }
            };
            let raw = item.file_name().to_bytes();
            if raw == b"." || raw == b".." {
                continue;
            }
            if self.report.scanned == self.limits.scanned {
                self.report.truncated = true;
                stop = true;
                break;
            }
            self.report.scanned += 1;
            if raw.is_empty() || raw.contains(&b'/') {
                self.report.skipped_errors += 1;
                continue;
            }
            let name = OsStr::from_bytes(raw);
            if !self.include_hidden && crate::hidden(name) {
                continue;
            }
            let child_path = if path == Path::new(".") {
                PathBuf::from(name)
            } else {
                path.join(name)
            };
            if browse_path(&child_path).is_err() {
                self.report.skipped_errors += 1;
                continue;
            }
            // Resolve from the root for every observation; additionally compare the
            // enumerated parent after visiting it. Never follow a final symlink.
            let metadata = match openat2(
                &root.root,
                &child_path,
                OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::empty(),
                CHILD_RESOLVE,
            )
            .map(File::from)
            .map_err(io::Error::from)
            .and_then(|f| f.metadata())
            {
                Ok(m) => m,
                Err(_) => {
                    self.report.skipped_errors += 1;
                    continue;
                }
            };
            let entry = metadata_entry(&child_path, &metadata);
            let directory = entry.kind == Kind::Directory;
            if crate::contains_ascii_casefold(name, self.query) {
                if self.report.entries.len() == self.limits.entries {
                    self.report.truncated = true;
                    stop = true;
                    break;
                }
                self.report.entries.push(entry);
            }
            if directory {
                if depth == self.limits.depth {
                    self.report.truncated = true;
                } else if self.visit(
                    root,
                    &child_path,
                    depth + 1,
                    Some((metadata.dev(), metadata.ino())),
                )? {
                    stop = true;
                    break;
                }
            }
        }
        // Even after a limit, fail the whole report if a traversed directory has
        // observably moved or been replaced. No claim of an atomic snapshot.
        let current = File::from(openat2(
            &root.root,
            path,
            OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
            CHILD_RESOLVE,
        )?)
        .metadata()?;
        let original = fd.metadata()?;
        if identity != (current.dev(), current.ino())
            || identity != (original.dev(), original.ino())
        {
            return Err(io::Error::other("directory changed during search"));
        }
        Ok(stop)
    }
}

impl ScopedRoot {
    /// The caller explicitly selects a trusted root. The opened directory is the anchor.
    pub fn open(path: &Path) -> io::Result<Self> {
        let root = openat2(
            CWD,
            path,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
            ROOT_RESOLVE,
        )?;
        Ok(Self {
            root: File::from(root),
        })
    }

    pub(crate) fn identity(&self) -> io::Result<(u64, u64)> {
        let m = self.root.metadata()?;
        Ok((m.dev(), m.ino()))
    }

    /// Observe metadata without following a final symlink or opening file contents.
    /// Paths are relative to the explicitly selected root, never ambient paths.
    pub fn inspect_relative(&self, path: &Path) -> io::Result<Entry> {
        browse_path(path)?;
        let fd = File::from(openat2(
            &self.root,
            path,
            OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
            CHILD_RESOLVE,
        )?);
        Ok(metadata_entry(path, &fd.metadata()?))
    }

    /// List immediate children of a descriptor-opened directory. No recursive traversal.
    /// Limits bound inspected entries and scan work, not elapsed time or kernel buffering.
    pub fn list_relative(
        &self,
        path: &Path,
        include_hidden: bool,
        limits: Limits,
    ) -> io::Result<Report> {
        browse_path(path)?;
        let limits = limits.validate()?;
        let fd = File::from(openat2(
            &self.root,
            path,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
            CHILD_RESOLVE,
        )?);
        let mut dir = Dir::read_from(&fd)?;
        let mut report = Report::default();
        for item in &mut dir {
            let item = match item {
                Ok(item) => item,
                Err(_) => {
                    report.skipped_errors += 1;
                    break;
                }
            };
            let raw = item.file_name().to_bytes();
            if raw == b"." || raw == b".." {
                continue;
            }
            if report.scanned == limits.scanned {
                report.truncated = true;
                break;
            }
            report.scanned += 1;
            let name = OsStr::from_bytes(raw);
            if raw.is_empty() || raw.contains(&b'/') {
                report.skipped_errors += 1;
                continue;
            }
            if !include_hidden && crate::hidden(name) {
                continue;
            }
            if report.entries.len() == limits.entries {
                report.truncated = true;
                break;
            }
            // Resolve each child against the pinned directory; do not trust dirent type.
            let child = openat2(
                &fd,
                name,
                OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::empty(),
                CHILD_RESOLVE,
            )
            .map(File::from)
            .map_err(io::Error::from)
            .and_then(|f| f.metadata());
            match child {
                Ok(m) => {
                    let child_path = if path == Path::new(".") {
                        PathBuf::from(name)
                    } else {
                        path.join(name)
                    };
                    report.entries.push(metadata_entry(&child_path, &m));
                }
                Err(_) => report.skipped_errors += 1,
            }
        }
        // Refuse to return entries for an observed replaced directory. This is not an
        // atomic snapshot; rename-away-and-back and concurrent contents remain possible.
        let initial = fd.metadata()?;
        let current = File::from(openat2(
            &self.root,
            path,
            OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
            CHILD_RESOLVE,
        )?)
        .metadata()?;
        if (initial.dev(), initial.ino()) != (current.dev(), current.ino()) {
            return Err(io::Error::other("directory changed during listing"));
        }
        report.entries.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(report)
    }

    /// Bounded recursive filename search below a selected root-relative directory.
    /// ASCII-insensitive substring matching; no content reads or link traversal.
    pub fn search_relative(
        &self,
        path: &Path,
        query: &str,
        include_hidden: bool,
        limits: Limits,
    ) -> io::Result<Report> {
        browse_path(path)?;
        let limits = limits.validate()?;
        if query.is_empty() || query.len() > 1024 {
            return Err(invalid("query must contain 1–1024 bytes"));
        }
        let mut search = ScopedSearch {
            query,
            include_hidden,
            limits,
            report: Report::default(),
        };
        search.visit(self, path, 0, None)?;
        search.report.entries.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(search.report)
    }

    fn source_anchor(
        &self,
        source: &Path,
        max_bytes: u64,
    ) -> io::Result<(File, std::fs::Metadata)> {
        let anchor = File::from(openat2(
            &self.root,
            source,
            OFlags::PATH | OFlags::CLOEXEC,
            Mode::empty(),
            CHILD_RESOLVE,
        )?);
        let initial = anchor.metadata()?;
        if !initial.is_file() {
            return Err(invalid("source must be a regular file"));
        }
        if initial.len() > max_bytes {
            return Err(invalid("source exceeds byte limit"));
        }
        Ok((anchor, initial))
    }

    /// Observe source metadata and destination occupancy without opening contents or writing.
    /// No reservation or permission guarantee is made.
    pub fn plan_copy_new(
        &self,
        source: &Path,
        destination: &Path,
        max_bytes: u64,
    ) -> io::Result<CopyPlan> {
        copy_args(source, destination, max_bytes)?;
        let (_anchor, initial) = self.source_anchor(source, max_bytes)?;
        // O_PATH + O_NOFOLLOW observes final symlinks themselves, including dangling links.
        let destination_occupied = match openat2(
            &self.root,
            destination,
            OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
            CHILD_RESOLVE,
        ) {
            Ok(_) => true,
            Err(e) if e == rustix::io::Errno::NOENT => false,
            Err(e) => return Err(e.into()),
        };
        Ok(CopyPlan {
            source_bytes: initial.len(),
            destination_occupied,
        })
    }

    /// Copy one regular file into a new single-component name in the root.
    /// Uses an unnamed temporary inode and no-replace publication. Never removes source.
    /// Requires Linux openat2, procfs, O_TMPFILE and link support; fails closed otherwise.
    pub fn copy_new(
        &self,
        source: &Path,
        destination: &Path,
        max_bytes: u64,
    ) -> io::Result<CopyReceipt> {
        copy_args(source, destination, max_bytes)?;
        let (anchor, initial) = self.source_anchor(source, max_bytes)?;
        // Reopen the pinned inode, not the original potentially substituted path.
        let input = File::open(proc_fd(&anchor))?;
        let before = input.metadata()?;
        if !stable(&initial, &before) {
            return Err(io::Error::other("source changed before copy"));
        }
        let mut output = File::from(openat2(
            &self.root,
            ".",
            OFlags::TMPFILE | OFlags::RDWR | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
            CHILD_RESOLVE,
        )?);
        let bytes = io::copy(&mut (&input).take(max_bytes + 1), &mut output)?;
        let after = input.metadata()?;
        if bytes > max_bytes || bytes != before.len() || !stable(&before, &after) {
            return Err(io::Error::other(
                "source changed or exceeded byte limit; not published",
            ));
        }
        output.sync_all()?;
        // Kernel link operation refuses an existing destination, including symlinks.
        linkat(
            CWD,
            proc_fd(&output),
            &self.root,
            destination,
            AtFlags::SYMLINK_FOLLOW,
        )?;
        // Publication already happened. Never return an ambiguous pre-publication error.
        match self.root.sync_all() {
            Ok(()) => Ok(CopyReceipt::Published { bytes }),
            Err(e) => Ok(CopyReceipt::PublishedDurabilityUnconfirmed {
                bytes,
                error: e.to_string(),
            }),
        }
    }
}
