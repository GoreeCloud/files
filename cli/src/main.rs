// SPDX-License-Identifier: GPL-3.0-or-later
#![forbid(unsafe_code)]
use gc_files_core::{inspect, list, search, Entry, Limits, Report};
use std::{
    ffi::OsString,
    io::{self, Write},
    path::Path,
    process::ExitCode,
};

const HELP: &str = "gc-files — local developer foundation\n\nUsage:\n  gc-files list <directory> [--hidden] [--limit N] [--scan-limit N]\n  gc-files inspect <path>\n  gc-files search <directory> <query> [--hidden] [--limit N] [--scan-limit N] [--depth N]\n  gc-files provider-capabilities <root> [--require CAPABILITY]... (Linux only)\n  gc-files scoped-inspect <root> <relative-path> (Linux only)\n  gc-files scoped-list <root> <relative-directory> [--hidden] [--limit N] [--scan-limit N] (Linux only)\n  gc-files scoped-search <root> <relative-directory> <query> [--hidden] [--limit N] [--scan-limit N] [--depth N] (Linux only)\n  gc-files copy-plan <root> <source-relative> <new-name> (Linux only; read-only)\n  gc-files copy-new <root> <source-relative> <new-name> --apply (Linux only)\n  gc-files copy-journaled <journal> <id> <root> <source-relative> <new-name> --apply (Linux only)\n  gc-files journal-status <journal> <id> (Linux only)\n  gc-files journal-list <journal> [--limit N] [--scan-limit N] (Linux only; read-only)\n  gc-files --help | --version\n\nExit: 0 success, 1 IO error, 2 invalid arguments, 3 incomplete results, 4 publication/durability or receipt unconfirmed, 5 destination occupied, 6 required provider capability unavailable.\nPaths printed in escaped debug form; not a machine-readable API.\n";

fn line(w: &mut impl Write, e: &Entry) -> io::Result<()> {
    writeln!(
        w,
        "{:?}\t{}\t{:?}",
        e.kind,
        e.bytes.map_or("-".into(), |v| v.to_string()),
        e.path
    )
}

fn print_report(w: &mut impl Write, r: Report) -> io::Result<u8> {
    for e in &r.entries {
        line(w, e)?;
    }
    writeln!(
        w,
        "# entries={} scanned={} skipped_errors={} truncated={}",
        r.entries.len(),
        r.scanned,
        r.skipped_errors,
        r.truncated
    )?;
    Ok(if r.truncated || r.skipped_errors > 0 {
        3
    } else {
        0
    })
}
fn usage_error(s: &str) -> (u8, String) {
    (2, s.into())
}
fn io_error(e: io::Error) -> (u8, String) {
    (1, e.to_string())
}
fn run(args: Vec<OsString>, w: &mut impl Write) -> Result<u8, (u8, String)> {
    let cmd = args
        .first()
        .and_then(|s| s.to_str())
        .ok_or_else(|| usage_error("command required"))?;
    if matches!(cmd, "--help" | "-h" | "--version" | "-V") {
        if args.len() != 1 {
            return Err(usage_error("unexpected arguments"));
        }
        if matches!(cmd, "--version" | "-V") {
            writeln!(w, "gc-files {}", env!("CARGO_PKG_VERSION")).map_err(io_error)?;
        } else {
            write!(w, "{HELP}").map_err(io_error)?;
        }
        return Ok(0);
    }
    if cmd == "provider-capabilities" {
        use gc_files_core::provider::Capability;
        let path = args
            .get(1)
            .ok_or_else(|| usage_error("provider root required"))?;
        let mut required = Vec::new();
        let mut pairs = args[2..].chunks_exact(2);
        for pair in &mut pairs {
            if pair[0] != "--require" {
                return Err(usage_error("expected --require CAPABILITY"));
            }
            required.push(
                pair[1]
                    .to_str()
                    .and_then(|s| s.parse::<Capability>().ok())
                    .ok_or_else(|| usage_error("unknown provider capability"))?,
            );
            if required.len() > Capability::ALL.len() {
                return Err(usage_error("too many capability requirements"));
            }
        }
        if !pairs.remainder().is_empty() {
            return Err(usage_error("missing capability requirement"));
        }
        #[cfg(target_os = "linux")]
        {
            use gc_files_core::provider::{LocalProvider, ReadProvider};
            let provider = LocalProvider::open(Path::new(path)).map_err(io_error)?;
            let capabilities = provider.capabilities();
            let result = capabilities.negotiate(&required);
            writeln!(
                w,
                "provider={} contract=1 authorization=false",
                provider.kind()
            )
            .map_err(io_error)?;
            for capability in Capability::ALL {
                writeln!(
                    w,
                    "{}={}",
                    capability.name(),
                    if capabilities.supports(capability) {
                        "supported"
                    } else {
                        "unsupported"
                    }
                )
                .map_err(io_error)?;
            }
            for capability in &result.missing {
                writeln!(w, "missing={}", capability.name()).map_err(io_error)?;
            }
            writeln!(w, "# requirements_satisfied={}", result.satisfied()).map_err(io_error)?;
            return Ok(if result.satisfied() { 0 } else { 6 });
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (path, required);
            return Err(usage_error(
                "local scoped provider is supported on Linux only",
            ));
        }
    }
    if cmd == "journal-list" {
        let path = args
            .get(1)
            .ok_or_else(|| usage_error("journal directory required"))?;
        let mut limit = 1000;
        let mut scan_limit = 20_000;
        let mut flags = args[2..].chunks_exact(2);
        for pair in &mut flags {
            let value = pair[1]
                .to_str()
                .and_then(|s| s.parse::<usize>().ok())
                .ok_or_else(|| usage_error("numeric inventory limit required"))?;
            match pair[0].to_str() {
                Some("--limit") => limit = value,
                Some("--scan-limit") => scan_limit = value,
                _ => return Err(usage_error("unknown inventory option")),
            }
        }
        if !flags.remainder().is_empty()
            || !(1..=10_000).contains(&limit)
            || !(1..=100_000).contains(&scan_limit)
        {
            return Err(usage_error(
                "inventory limits out of range or missing value",
            ));
        }
        #[cfg(target_os = "linux")]
        {
            use gc_files_core::journal::{InventoryState, Journal};
            let journal = Journal::open(Path::new(path)).map_err(io_error)?;
            let report = journal.inventory(limit, scan_limit).map_err(io_error)?;
            for item in &report.operations {
                match &item.state {
                    InventoryState::Observed(status) => writeln!(w, "{}\t{status:?}", item.id),
                    InventoryState::UnreadableOrInvalid => {
                        writeln!(w, "{}\tUnreadableOrInvalid", item.id)
                    }
                }
                .map_err(io_error)?;
            }
            writeln!(w, "# operations={} scanned={} unrecognized_entries={} scan_errors={} truncated={} incomplete={} needs_review={}",
                report.operations.len(), report.scanned, report.unrecognized_entries, report.scan_errors,
                report.truncated, report.incomplete(), report.needs_review()).map_err(io_error)?;
            return Ok(if report.incomplete() {
                3
            } else if report.needs_review() {
                4
            } else {
                0
            });
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = path;
            return Err(usage_error("journal-list is supported on Linux only"));
        }
    }
    if matches!(cmd, "copy-journaled" | "journal-status") {
        if (cmd == "copy-journaled" && (args.len() != 7 || args[6] != "--apply"))
            || (cmd == "journal-status" && args.len() != 3)
        {
            return Err(usage_error(
                "invalid journal command arguments; copy-journaled requires --apply",
            ));
        }
        #[cfg(target_os = "linux")]
        {
            use gc_files_core::{
                journal::{Journal, JournalStatus},
                scoped::ScopedRoot,
            };
            let id = args[2]
                .to_str()
                .ok_or_else(|| usage_error("ASCII operation ID required"))?;
            let journal = Journal::open(Path::new(&args[1])).map_err(io_error)?;
            let status = if cmd == "copy-journaled" {
                let root = ScopedRoot::open(Path::new(&args[3])).map_err(io_error)?;
                journal
                    .copy_new(
                        id,
                        &root,
                        Path::new(&args[4]),
                        Path::new(&args[5]),
                        64 * 1024 * 1024,
                    )
                    .map_err(|e| {
                        (
                            4,
                            format!("{e}; inspect journal-status; do not retry blindly"),
                        )
                    })?
            } else {
                journal.status(id).map_err(io_error)?
            };
            let code = match status {
                JournalStatus::Published { .. } | JournalStatus::Missing => 0,
                _ => 4,
            };
            writeln!(w, "{status:?}").map_err(|_| {
                (
                    4,
                    "journal receipt output failed; inspect status; do not retry blindly".into(),
                )
            })?;
            return Ok(code);
        }
        #[cfg(not(target_os = "linux"))]
        return Err(usage_error("journal commands are supported on Linux only"));
    }
    if cmd == "copy-plan" {
        if args.len() != 4 {
            return Err(usage_error(
                "copy-plan requires root, relative source and new root-level name",
            ));
        }
        #[cfg(target_os = "linux")]
        {
            let root =
                gc_files_core::scoped::ScopedRoot::open(Path::new(&args[1])).map_err(io_error)?;
            let plan = root
                .plan_copy_new(Path::new(&args[2]), Path::new(&args[3]), 64 * 1024 * 1024)
                .map_err(io_error)?;
            writeln!(
                w,
                "source_bytes={} destination_occupied={} advisory_only=true",
                plan.source_bytes, plan.destination_occupied
            )
            .map_err(io_error)?;
            return Ok(if plan.destination_occupied { 5 } else { 0 });
        }
        #[cfg(not(target_os = "linux"))]
        return Err(usage_error("copy-plan is supported on Linux only"));
    }
    if cmd == "copy-new" {
        if args.len() != 5 || args[4] != "--apply" {
            return Err(usage_error(
                "copy-new requires root, relative source, new root-level name and --apply",
            ));
        }
        #[cfg(target_os = "linux")]
        {
            use gc_files_core::scoped::{CopyReceipt, ScopedRoot};
            let root = ScopedRoot::open(Path::new(&args[1])).map_err(io_error)?;
            let receipt = root
                .copy_new(Path::new(&args[2]), Path::new(&args[3]), 64 * 1024 * 1024)
                .map_err(io_error)?;
            let (code, result) = match receipt {
                CopyReceipt::Published { bytes } => (0, format!("published bytes={bytes}")),
                CopyReceipt::PublishedDurabilityUnconfirmed { bytes, error } => (4, format!("published bytes={bytes}; durability unconfirmed: {error}; do not retry blindly")),
            };
            writeln!(w, "{result}").map_err(|_| {
                (
                    4,
                    "copy was published; receipt output failed; do not retry blindly".into(),
                )
            })?;
            return Ok(code);
        }
        #[cfg(not(target_os = "linux"))]
        return Err(usage_error("copy-new is supported on Linux only"));
    }
    if cmd == "scoped-inspect" {
        if args.len() != 3 {
            return Err(usage_error(
                "scoped-inspect requires root and relative path",
            ));
        }
        #[cfg(target_os = "linux")]
        {
            use gc_files_core::provider::{LocalProvider, ReadProvider};
            let root = LocalProvider::open(Path::new(&args[1])).map_err(io_error)?;
            let entry = root.inspect(Path::new(&args[2])).map_err(io_error)?;
            line(w, &entry).map_err(io_error)?;
            return Ok(0);
        }
        #[cfg(not(target_os = "linux"))]
        return Err(usage_error("scoped-inspect is supported on Linux only"));
    }
    if !matches!(
        cmd,
        "inspect" | "list" | "search" | "scoped-list" | "scoped-search"
    ) {
        return Err(usage_error("unknown command"));
    }
    let path = args.get(1).ok_or_else(|| usage_error("path required"))?;
    if cmd == "inspect" {
        if args.len() != 2 {
            return Err(usage_error("inspect takes exactly one path"));
        }
        line(w, &inspect(Path::new(path)).map_err(io_error)?).map_err(io_error)?;
        return Ok(0);
    }
    let scoped_path = if matches!(cmd, "scoped-list" | "scoped-search") {
        Some(
            args.get(2)
                .ok_or_else(|| usage_error("relative directory required"))?,
        )
    } else {
        None
    };
    let start = if cmd == "scoped-search" {
        4
    } else if cmd == "search" || scoped_path.is_some() {
        3
    } else {
        2
    };
    let query = if matches!(cmd, "search" | "scoped-search") {
        Some(
            args.get(if cmd == "scoped-search" { 3 } else { 2 })
                .and_then(|q| q.to_str())
                .ok_or_else(|| usage_error("UTF-8 query required"))?,
        )
    } else {
        None
    };
    let mut limits = Limits::default();
    let mut hidden = false;
    let mut i = start;
    while i < args.len() {
        let flag = args[i]
            .to_str()
            .ok_or_else(|| usage_error("invalid option"))?;
        if flag == "--hidden" {
            hidden = true;
            i += 1;
            continue;
        }
        if !matches!(flag, "--limit" | "--scan-limit" | "--depth")
            || (flag == "--depth" && !matches!(cmd, "search" | "scoped-search"))
        {
            return Err(usage_error("unknown option"));
        }
        let value = args
            .get(i + 1)
            .and_then(|a| a.to_str())
            .and_then(|s| s.parse::<usize>().ok())
            .ok_or_else(|| usage_error("numeric option value required"))?;
        match flag {
            "--limit" => limits.entries = value,
            "--scan-limit" => limits.scanned = value,
            "--depth" => limits.depth = value,
            _ => unreachable!(),
        }
        i += 2;
    }
    if !(1..=10000).contains(&limits.entries)
        || !(1..=100000).contains(&limits.scanned)
        || limits.depth > 64
        || query.is_some_and(|q| q.is_empty() || q.len() > 1024)
    {
        return Err(usage_error("limits or query out of range"));
    }
    if let Some(relative) = scoped_path {
        #[cfg(target_os = "linux")]
        {
            use gc_files_core::provider::{LocalProvider, ReadProvider};
            let root = LocalProvider::open(Path::new(path)).map_err(io_error)?;
            let r = match query {
                Some(q) => root.search(Path::new(relative), q, hidden, limits),
                None => root.list(Path::new(relative), hidden, limits),
            }
            .map_err(io_error)?;
            return print_report(w, r).map_err(io_error);
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = relative;
            return Err(usage_error("scoped browsing is supported on Linux only"));
        }
    }
    let r = match query {
        Some(q) => search(Path::new(path), q, hidden, limits),
        None => list(Path::new(path), hidden, limits),
    }
    .map_err(io_error)?;
    print_report(w, r).map_err(io_error)
}
fn main() -> ExitCode {
    match run(
        std::env::args_os().skip(1).collect(),
        &mut io::stdout().lock(),
    ) {
        Ok(c) => ExitCode::from(c),
        Err((code, message)) => {
            eprintln!("gc-files: {message}");
            ExitCode::from(code)
        }
    }
}
