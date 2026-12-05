// SPDX-License-Identifier: GPL-3.0-or-later
use std::{fs, process::Command};
#[test]
fn help_version_and_invalid_command() {
    let bin = env!("CARGO_BIN_EXE_gc-files");
    assert!(Command::new(bin)
        .arg("--help")
        .output()
        .unwrap()
        .status
        .success());
    let v = Command::new(bin).arg("--version").output().unwrap();
    assert!(v.status.success());
    assert!(String::from_utf8(v.stdout)
        .unwrap()
        .starts_with("gc-files "));
    assert_eq!(
        Command::new(bin)
            .arg("delete")
            .output()
            .unwrap()
            .status
            .code(),
        Some(2)
    );
    assert_eq!(
        Command::new(bin)
            .args(["list", ".", "--limit", "0"])
            .output()
            .unwrap()
            .status
            .code(),
        Some(2)
    );
}
#[test]
fn fixture_listing_search_and_partial_exit() {
    let p = std::env::temp_dir().join(format!("gc-files-cli-{}", std::process::id()));
    fs::create_dir(&p).unwrap();
    fs::write(p.join("report.txt"), b"fixture").unwrap();
    fs::write(p.join("second.txt"), b"fixture").unwrap();
    let bin = env!("CARGO_BIN_EXE_gc-files");
    let search = Command::new(bin)
        .arg("search")
        .arg(&p)
        .arg("REPORT")
        .output()
        .unwrap();
    let partial = Command::new(bin)
        .arg("list")
        .arg(&p)
        .args(["--limit", "1"])
        .output()
        .unwrap();
    let stat = Command::new(bin)
        .arg("inspect")
        .arg(p.join("report.txt"))
        .output()
        .unwrap();
    fs::remove_dir_all(&p).unwrap();
    assert!(search.status.success());
    assert!(String::from_utf8(search.stdout)
        .unwrap()
        .contains("report.txt"));
    assert_eq!(partial.status.code(), Some(3));
    assert!(String::from_utf8(partial.stdout)
        .unwrap()
        .contains("truncated=true"));
    assert!(stat.status.success());
    assert!(String::from_utf8(stat.stdout).unwrap().contains("File\t7"));
}

#[cfg(target_os = "linux")]
#[test]
fn copy_new_requires_apply_and_preserves_existing_file() {
    let p = std::env::temp_dir().join(format!("gc-files-copy-cli-{}", std::process::id()));
    fs::create_dir(&p).unwrap();
    fs::write(p.join("source"), b"synthetic").unwrap();
    let bin = env!("CARGO_BIN_EXE_gc-files");
    let absent = Command::new(bin)
        .arg("copy-new")
        .arg(&p)
        .args(["source", "copy"])
        .output()
        .unwrap();
    assert_eq!(absent.status.code(), Some(2));
    assert!(!p.join("copy").exists());
    let applied = Command::new(bin)
        .arg("copy-new")
        .arg(&p)
        .args(["source", "copy", "--apply"])
        .output()
        .unwrap();
    assert!(applied.status.success());
    assert_eq!(fs::read(p.join("copy")).unwrap(), b"synthetic");
    let collision = Command::new(bin)
        .arg("copy-new")
        .arg(&p)
        .args(["source", "copy", "--apply"])
        .output()
        .unwrap();
    assert_eq!(collision.status.code(), Some(1));
    assert_eq!(fs::read(p.join("source")).unwrap(), b"synthetic");
    assert_eq!(fs::read(p.join("copy")).unwrap(), b"synthetic");
    fs::remove_dir_all(&p).unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn journal_cli_is_explicit_and_reconciles_without_writing() {
    use std::os::unix::fs::PermissionsExt;
    let p = std::env::temp_dir().join(format!("gc-files-journal-cli-{}", std::process::id()));
    fs::create_dir(&p).unwrap();
    let root = p.join("root");
    let log = p.join("journal");
    fs::create_dir(&root).unwrap();
    fs::create_dir(&log).unwrap();
    fs::set_permissions(&log, fs::Permissions::from_mode(0o700)).unwrap();
    fs::write(root.join("source"), b"fixture").unwrap();
    let bin = env!("CARGO_BIN_EXE_gc-files");
    let status = || {
        Command::new(bin)
            .arg("journal-status")
            .arg(&log)
            .arg("test-1")
            .output()
            .unwrap()
    };
    let copy = |apply: bool| {
        let mut c = Command::new(bin);
        c.arg("copy-journaled")
            .arg(&log)
            .arg("test-1")
            .arg(&root)
            .args(["source", "new"]);
        if apply {
            c.arg("--apply");
        }
        c.output().unwrap()
    };
    assert!(String::from_utf8(status().stdout)
        .unwrap()
        .contains("Missing"));
    assert_eq!(copy(false).status.code(), Some(2));
    assert_eq!(fs::read_dir(&log).unwrap().count(), 0);
    assert!(!root.join("new").exists());
    assert!(copy(true).status.success());
    let before = fs::read(log.join("test-1.outcome")).unwrap();
    let out = status();
    assert!(out.status.success());
    assert!(String::from_utf8(out.stdout)
        .unwrap()
        .contains("Published { bytes: 7 }"));
    assert_eq!(copy(true).status.code(), Some(4));
    assert_eq!(fs::read(log.join("test-1.outcome")).unwrap(), before);
    assert_eq!(fs::read(root.join("new")).unwrap(), b"fixture");
    assert_eq!(fs::read_dir(&log).unwrap().count(), 2);
    fs::remove_dir_all(&p).unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn copy_plan_has_distinct_conflict_exit_and_never_writes() {
    let p = std::env::temp_dir().join(format!("gc-files-plan-cli-{}", std::process::id()));
    fs::create_dir(&p).unwrap();
    fs::write(p.join("source"), b"fixture").unwrap();
    fs::write(p.join("existing"), b"old").unwrap();
    let bin = env!("CARGO_BIN_EXE_gc-files");
    let plan = |dest: &str| {
        Command::new(bin)
            .arg("copy-plan")
            .arg(&p)
            .args(["source", dest])
            .output()
            .unwrap()
    };
    let free = plan("new");
    assert!(free.status.success());
    assert!(String::from_utf8(free.stdout)
        .unwrap()
        .contains("source_bytes=7 destination_occupied=false advisory_only=true"));
    let occupied = plan("existing");
    assert_eq!(occupied.status.code(), Some(5));
    assert!(String::from_utf8(occupied.stdout)
        .unwrap()
        .contains("destination_occupied=true"));
    assert_eq!(plan("../escape").status.code(), Some(1));
    assert_eq!(fs::read_dir(&p).unwrap().count(), 2);
    assert_eq!(fs::read(p.join("existing")).unwrap(), b"old");
    fs::remove_dir_all(&p).unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn scoped_browse_cli_is_relative_and_reports_partial_results() {
    use std::os::unix::fs::symlink;
    let p = std::env::temp_dir().join(format!("gc-files-browse-cli-{}", std::process::id()));
    fs::create_dir(&p).unwrap();
    fs::write(p.join("alpha"), b"fixture").unwrap();
    fs::write(p.join("beta"), b"fixture").unwrap();
    symlink("missing", p.join("link")).unwrap();
    let bin = env!("CARGO_BIN_EXE_gc-files");
    let cmd = |name: &str, args: &[&str]| {
        Command::new(bin)
            .arg(name)
            .arg(&p)
            .args(args)
            .output()
            .unwrap()
    };
    let list = cmd("scoped-list", &["."]);
    assert!(list.status.success());
    let stdout = String::from_utf8(list.stdout).unwrap();
    assert!(stdout.contains("alpha") && stdout.contains("Symlink"));
    assert!(!stdout.contains(p.to_str().unwrap()));
    assert_eq!(
        cmd("scoped-list", &[".", "--limit", "1"]).status.code(),
        Some(3)
    );
    assert_eq!(cmd("scoped-list", &["link"]).status.code(), Some(1));
    assert_eq!(cmd("scoped-inspect", &["../escape"]).status.code(), Some(1));
    assert_eq!(
        cmd("scoped-list", &[".", "--depth", "1"]).status.code(),
        Some(2)
    );
    let stat = cmd("scoped-inspect", &["alpha"]);
    assert!(stat.status.success());
    assert!(String::from_utf8(stat.stdout).unwrap().contains("File\t7"));
    fs::remove_dir_all(&p).unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn journal_list_is_bounded_private_and_read_only() {
    use std::os::unix::fs::PermissionsExt;
    let p = std::env::temp_dir().join(format!("gc-files-inventory-cli-{}", std::process::id()));
    fs::create_dir(&p).unwrap();
    let root = p.join("root");
    let log = p.join("journal");
    fs::create_dir(&root).unwrap();
    fs::create_dir(&log).unwrap();
    fs::set_permissions(&log, fs::Permissions::from_mode(0o700)).unwrap();
    fs::write(root.join("private-filename"), b"fixture").unwrap();
    let bin = env!("CARGO_BIN_EXE_gc-files");
    let list = |flags: &[&str]| {
        Command::new(bin)
            .arg("journal-list")
            .arg(&log)
            .args(flags)
            .output()
            .unwrap()
    };
    assert!(list(&[]).status.success());
    let copy = Command::new(bin)
        .arg("copy-journaled")
        .arg(&log)
        .arg("op-1")
        .arg(&root)
        .args(["private-filename", "copied", "--apply"])
        .output()
        .unwrap();
    assert!(copy.status.success());
    let out = list(&[]);
    assert!(out.status.success());
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(stdout.contains("op-1\tPublished { bytes: 7 }"));
    assert!(!stdout.contains("private-filename") && !stdout.contains("copied"));
    assert_eq!(list(&["--scan-limit", "1"]).status.code(), Some(3));
    assert_eq!(list(&["--limit", "0"]).status.code(), Some(2));
    assert_eq!(list(&["--apply"]).status.code(), Some(2));
    let outcome = log.join("op-1.outcome");
    fs::rename(&outcome, p.join("saved-outcome")).unwrap();
    let pending = list(&[]);
    assert_eq!(pending.status.code(), Some(4));
    assert!(String::from_utf8(pending.stdout)
        .unwrap()
        .contains("InterruptedOrInProgress"));
    fs::write(log.join("unknown-private-name"), b"unrelated").unwrap();
    let unknown = list(&[]);
    assert_eq!(unknown.status.code(), Some(3));
    let stdout = String::from_utf8(unknown.stdout).unwrap();
    assert!(stdout.contains("unrecognized_entries=1") && !stdout.contains("unknown-private-name"));
    assert!(!outcome.exists());
    assert_eq!(fs::read(root.join("copied")).unwrap(), b"fixture");
    fs::remove_dir_all(&p).unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn scoped_search_cli_reports_partial_results_and_relative_names() {
    use std::os::unix::fs::symlink;
    let p = std::env::temp_dir().join(format!("gc-files-search-cli-{}", std::process::id()));
    fs::create_dir_all(p.join("nested")).unwrap();
    fs::write(p.join("nested/REPORT"), b"fixture").unwrap();
    fs::write(p.join("report-top"), b"fixture").unwrap();
    symlink("nested", p.join("alias")).unwrap();
    let bin = env!("CARGO_BIN_EXE_gc-files");
    let run = |args: &[&str]| {
        Command::new(bin)
            .arg("scoped-search")
            .arg(&p)
            .args(args)
            .output()
            .unwrap()
    };
    let result = run(&[".", "report"]);
    assert!(result.status.success());
    let stdout = String::from_utf8(result.stdout).unwrap();
    assert!(stdout.contains("nested/REPORT") && stdout.contains("report-top"));
    assert!(!stdout.contains(p.to_str().unwrap()) && !stdout.contains("alias/REPORT"));
    assert_eq!(run(&[".", "report", "--depth", "0"]).status.code(), Some(3));
    assert_eq!(
        run(&[".", "report", "--scan-limit", "1"]).status.code(),
        Some(3)
    );
    assert_eq!(run(&[".", "report", "--limit", "0"]).status.code(), Some(2));
    assert_eq!(run(&[".", ""]).status.code(), Some(2));
    assert_eq!(run(&["alias", "report"]).status.code(), Some(1));
    fs::remove_dir_all(&p).unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn provider_capabilities_reject_unsupported_and_unknown_requirements() {
    let p = std::env::temp_dir().join(format!("gc-files-provider-cli-{}", std::process::id()));
    fs::create_dir(&p).unwrap();
    let bin = env!("CARGO_BIN_EXE_gc-files");
    let run = |args: &[&str]| {
        Command::new(bin)
            .arg("provider-capabilities")
            .arg(&p)
            .args(args)
            .output()
            .unwrap()
    };
    let result = run(&["--require", "list", "--require", "filename-search"]);
    assert!(result.status.success());
    let stdout = String::from_utf8(result.stdout).unwrap();
    assert!(stdout.contains("authorization=false"));
    assert!(stdout.contains("read-content=unsupported"));
    assert!(stdout.contains("requirements_satisfied=true"));
    assert!(!stdout.contains(p.to_str().unwrap()));
    let result = run(&["--require", "delete", "--require", "atomic-rename"]);
    assert_eq!(result.status.code(), Some(6));
    let stdout = String::from_utf8(result.stdout).unwrap();
    assert!(stdout.contains("missing=delete") && stdout.contains("missing=atomic-rename"));
    assert!(stdout.contains("requirements_satisfied=false"));
    assert_eq!(run(&["--require", "bogus"]).status.code(), Some(2));
    assert_eq!(run(&["--require"]).status.code(), Some(2));
    assert_eq!(run(&["--apply", "list"]).status.code(), Some(2));
    assert_eq!(fs::read_dir(&p).unwrap().count(), 0);
    fs::remove_dir_all(&p).unwrap();
}
