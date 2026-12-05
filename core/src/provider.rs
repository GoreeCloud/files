// SPDX-License-Identifier: GPL-3.0-or-later
//! File Connect capability contract. Feature support is not authorization.
use crate::{Entry, Limits, Report};
use std::{collections::BTreeSet, io, path::Path, str::FromStr};

/// Explicit features; unsupported capabilities must never be emulated silently.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Capability {
    List,
    Inspect,
    FilenameSearch,
    ReadContent,
    WriteContent,
    CreateDirectory,
    CopyNew,
    Rename,
    Move,
    Trash,
    Restore,
    Delete,
    Watch,
    ReadRange,
    ResumeTransfer,
    Versions,
    SpaceInfo,
    AtomicRename,
}

impl Capability {
    pub const ALL: [Self; 18] = [
        Self::List,
        Self::Inspect,
        Self::FilenameSearch,
        Self::ReadContent,
        Self::WriteContent,
        Self::CreateDirectory,
        Self::CopyNew,
        Self::Rename,
        Self::Move,
        Self::Trash,
        Self::Restore,
        Self::Delete,
        Self::Watch,
        Self::ReadRange,
        Self::ResumeTransfer,
        Self::Versions,
        Self::SpaceInfo,
        Self::AtomicRename,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::List => "list",
            Self::Inspect => "inspect",
            Self::FilenameSearch => "filename-search",
            Self::ReadContent => "read-content",
            Self::WriteContent => "write-content",
            Self::CreateDirectory => "create-directory",
            Self::CopyNew => "copy-new",
            Self::Rename => "rename",
            Self::Move => "move",
            Self::Trash => "trash",
            Self::Restore => "restore",
            Self::Delete => "delete",
            Self::Watch => "watch",
            Self::ReadRange => "read-range",
            Self::ResumeTransfer => "resume-transfer",
            Self::Versions => "versions",
            Self::SpaceInfo => "space-info",
            Self::AtomicRename => "atomic-rename",
        }
    }
}

impl FromStr for Capability {
    type Err = io::Error;
    fn from_str(value: &str) -> io::Result<Self> {
        Self::ALL
            .into_iter()
            .find(|c| c.name() == value)
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidInput, "unknown provider capability")
            })
    }
}

/// Reported implementation support, not a permission, filesystem probe, or availability guarantee.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Capabilities {
    supported: BTreeSet<Capability>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Negotiation {
    pub supported: Vec<Capability>,
    pub missing: Vec<Capability>,
}

impl Negotiation {
    pub fn satisfied(&self) -> bool {
        self.missing.is_empty()
    }
}

impl Capabilities {
    pub fn new(supported: impl IntoIterator<Item = Capability>) -> Self {
        Self {
            supported: supported.into_iter().collect(),
        }
    }

    pub fn supports(&self, capability: Capability) -> bool {
        self.supported.contains(&capability)
    }

    pub fn iter(&self) -> impl Iterator<Item = Capability> + '_ {
        self.supported.iter().copied()
    }

    /// Partition explicit requirements without silently substituting or granting features.
    pub fn negotiate(&self, required: &[Capability]) -> Negotiation {
        let required: BTreeSet<_> = required.iter().copied().collect();
        let (supported, missing) = required.into_iter().partition(|c| self.supports(*c));
        Negotiation { supported, missing }
    }
}

/// Read-only discovery adapter. Future mutation/content interfaces must be separately defined.
/// Paths are provider-relative; OS-string paths preserve non-UTF-8 names on local platforms.
/// All filesystem operations can fail independently of advertised implementation support.
pub trait ReadProvider {
    fn kind(&self) -> &'static str;
    fn capabilities(&self) -> Capabilities;
    fn inspect(&self, path: &Path) -> io::Result<Entry>;
    fn list(&self, path: &Path, include_hidden: bool, limits: Limits) -> io::Result<Report>;
    fn search(
        &self,
        path: &Path,
        query: &str,
        include_hidden: bool,
        limits: Limits,
    ) -> io::Result<Report>;
}

/// Explicitly selected local Linux root, backed by the already qualified scoped core.
/// This adapter cannot invoke mutation primitives, even if the root is writable.
#[cfg(target_os = "linux")]
pub struct LocalProvider {
    root: crate::scoped::ScopedRoot,
}

#[cfg(target_os = "linux")]
impl LocalProvider {
    pub(crate) fn identity(&self) -> io::Result<(u64, u64)> {
        self.root.identity()
    }
    pub fn open(path: &Path) -> io::Result<Self> {
        Ok(Self {
            root: crate::scoped::ScopedRoot::open(path)?,
        })
    }
}

#[cfg(target_os = "linux")]
impl ReadProvider for LocalProvider {
    fn kind(&self) -> &'static str {
        "local-linux-scoped"
    }
    fn capabilities(&self) -> Capabilities {
        Capabilities::new([
            Capability::List,
            Capability::Inspect,
            Capability::FilenameSearch,
        ])
    }
    fn inspect(&self, path: &Path) -> io::Result<Entry> {
        self.root.inspect_relative(path)
    }
    fn list(&self, path: &Path, include_hidden: bool, limits: Limits) -> io::Result<Report> {
        self.root.list_relative(path, include_hidden, limits)
    }
    fn search(
        &self,
        path: &Path,
        query: &str,
        include_hidden: bool,
        limits: Limits,
    ) -> io::Result<Report> {
        self.root
            .search_relative(path, query, include_hidden, limits)
    }
}
