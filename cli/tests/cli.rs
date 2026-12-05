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
