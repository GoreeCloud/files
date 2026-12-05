// SPDX-License-Identifier: GPL-3.0-or-later
//! Local, read-only discovery. Not an authorization boundary for hostile writers.
#![forbid(unsafe_code)]
#[cfg(target_os = "linux")]
pub mod access;
#[cfg(target_os = "linux")]
pub mod gateway;
#[cfg(target_os = "linux")]
pub mod journal;
#[cfg(target_os = "linux")]
pub mod local_session;
pub mod provider;
#[cfg(target_os = "linux")]
pub mod scoped;

use std::{
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    File,
    Directory,
    Symlink,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub path: PathBuf,
    pub kind: Kind,
    pub bytes: Option<u64>,
}

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub entries: usize,
    pub depth: usize,
    pub scanned: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            entries: 1_000,
            depth: 16,
            scanned: 20_000,
        }
    }
}

impl Limits {
    fn validate(self) -> io::Result<Self> {
        if !(1..=10_000).contains(&self.entries)
            || self.depth > 64
            || !(1..=100_000).contains(&self.scanned)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "limits out of range",
            ));
        }
        Ok(self)
    }
}

#[derive(Debug, Default)]
pub struct Report {
    pub entries: Vec<Entry>,
    pub scanned: usize,
    pub skipped_errors: usize,
    pub truncated: bool,
}

pub fn inspect(path: &Path) -> io::Result<Entry> {
    let m = fs::symlink_metadata(path)?;
    let t = m.file_type();
    let kind = if t.is_symlink() {
        Kind::Symlink
    } else if t.is_dir() {
        Kind::Directory
    } else if t.is_file() {
        Kind::File
    } else {
        Kind::Other
    };
    Ok(Entry {
        path: path.to_path_buf(),
        kind,
        bytes: (kind == Kind::File).then_some(m.len()),
    })
}

fn directory(path: &Path) -> io::Result<()> {
    if inspect(path)?.kind != Kind::Directory {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected a non-symlink directory",
        ));
    }
    Ok(())
}

fn hidden(name: &OsStr) -> bool {
    name.as_encoded_bytes().first() == Some(&b'.')
}

fn contains_ascii_casefold(name: &OsStr, query: &str) -> bool {
    // Match bytes without lossy filename conversion. Case folding is ASCII only.
    name.as_encoded_bytes()
        .windows(query.len())
        .any(|window| window.eq_ignore_ascii_case(query.as_bytes()))
}

fn walk(
    root: &Path,
    query: Option<&str>,
    include_hidden: bool,
    limits: Limits,
) -> io::Result<Report> {
    let limits = limits.validate()?;
    directory(root)?;
    let mut out = Report::default();
    let mut pending = vec![(root.to_path_buf(), 0usize)];
    'walk: while let Some((dir, depth)) = pending.pop() {
        // Recheck immediately before listing; concurrent substitution remains possible.
        let iter = match directory(&dir).and_then(|()| fs::read_dir(&dir)) {
            Ok(iter) => iter,
            Err(e) if depth == 0 => return Err(e),
            Err(_) => {
                out.skipped_errors += 1;
                continue;
            }
        };
        for item in iter {
            if out.scanned == limits.scanned {
                out.truncated = true;
                break 'walk;
            }
            out.scanned += 1;
            let item = match item {
                Ok(i) => i,
                Err(_) => {
                    out.skipped_errors += 1;
                    continue;
                }
            };
            let name = item.file_name();
            if !include_hidden && hidden(&name) {
                continue;
            }
            let entry = match inspect(&item.path()) {
                Ok(e) => e,
                Err(_) => {
                    out.skipped_errors += 1;
                    continue;
                }
            };
            if query.is_some() && entry.kind == Kind::Directory {
                if depth < limits.depth {
                    pending.push((entry.path.clone(), depth + 1));
                } else {
                    out.truncated = true;
                }
            }
            if query.is_none_or(|q| contains_ascii_casefold(&name, q)) {
                if out.entries.len() == limits.entries {
                    out.truncated = true;
                    break 'walk;
                }
                out.entries.push(entry);
            }
        }
    }
    out.entries.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}

/// List immediate children. Does not follow child symlinks.
pub fn list(root: &Path, include_hidden: bool, limits: Limits) -> io::Result<Report> {
    walk(root, None, include_hidden, limits)
}

/// Bounded recursive filename search, ASCII-insensitive, not a content index.
pub fn search(
    root: &Path,
    query: &str,
    include_hidden: bool,
    limits: Limits,
) -> io::Result<Report> {
    if query.is_empty() || query.len() > 1024 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "query must contain 1–1024 bytes",
        ));
    }
    walk(root, Some(query), include_hidden, limits)
}
