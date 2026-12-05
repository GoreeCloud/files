// SPDX-License-Identifier: GPL-3.0-or-later
//! Linux-only local copy primitive. No general remote authorization or hostile-writer guarantee.
use rustix::fs::{linkat, openat2, AtFlags, Mode, OFlags, ResolveFlags, CWD};
use std::{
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
