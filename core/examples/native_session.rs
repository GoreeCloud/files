// SPDX-License-Identifier: GPL-3.0-or-later
//! Private, one-root native pipe session. Not an authentication boundary.
#[cfg(target_os = "linux")]
fn main() -> std::io::Result<()> {
    use gc_files_core::{
        access::{GrantId, ProviderId},
        gateway::MAX_REQUEST_BYTES,
        local_session::PendingLocalRoot,
    };
    use std::{
        ffi::OsString,
        io::{BufRead, Read, Write},
        os::unix::ffi::OsStringExt,
        path::PathBuf,
    };
    const CAP: usize = MAX_REQUEST_BYTES + 8;
    const ERROR: &[u8] = br#"{"session":"refused"}"#;
    fn frame(r: &mut impl BufRead) -> std::io::Result<Option<Vec<u8>>> {
        let mut b = Vec::new();
        let n = r.take((CAP + 1) as u64).read_until(b'\n', &mut b)?;
        if n == 0 {
            return Ok(None);
        }
        if n > CAP || b.pop() != Some(b'\n') || b.contains(&b'\r') {
            return Err(std::io::Error::other("invalid frame"));
        }
        Ok(Some(b))
    }
    fn reply(w: &mut impl Write, b: &[u8]) -> std::io::Result<()> {
        w.write_all(b)?;
        w.write_all(b"\n")?;
        w.flush()
    }
    fn hex(b: &[u8]) -> Option<Vec<u8>> {
        if b.is_empty() || b.len() > 8192 || b.len() % 2 != 0 {
            return None;
        }
        b.chunks_exact(2)
            .map(|p| {
                fn digit(b: u8) -> Option<u8> {
                    match b {
                        b'0'..=b'9' => Some(b - b'0'),
                        b'a'..=b'f' => Some(b - b'a' + 10),
                        _ => None,
                    }
                }
                Some(digit(p[0])? * 16 + digit(p[1])?)
            })
            .collect()
    }
    if std::env::args_os().len() != 1 {
        return Ok(());
    }
    let mut input = std::io::stdin().lock();
    let mut output = std::io::stdout().lock();
    let Some(first) = frame(&mut input).unwrap_or_default() else {
        return Ok(());
    };
    let mut parts = first.split(|&b| b == b' ');
    let (Some(b"PREPARE"), Some(id), Some(path), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return reply(&mut output, ERROR);
    };
    if id.len() != 32
        || !id
            .iter()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    {
        return reply(&mut output, ERROR);
    }
    let id = std::str::from_utf8(id).unwrap();
    let Some(path) = hex(path).filter(|b| !b.contains(&0)) else {
        return reply(&mut output, ERROR);
    };
    let Ok(pending) = PendingLocalRoot::prepare(
        &PathBuf::from(OsString::from_vec(path)),
        ProviderId::new(&format!("p-{id}")).unwrap(),
        GrantId::new(&format!("g-{id}")).unwrap(),
    ) else {
        return reply(&mut output, ERROR);
    };
    reply(&mut output, br#"{"session":"prepared"}"#)?;
    let Some(next) = frame(&mut input).unwrap_or_default() else {
        return Ok(());
    };
    if next == b"CLOSE" {
        pending.decline();
        return reply(&mut output, br#"{"session":"closed"}"#);
    }
    if next != b"APPROVE" {
        return reply(&mut output, ERROR);
    }
    let Ok(mut session) = pending.approve() else {
        return reply(&mut output, ERROR);
    };
    reply(&mut output, br#"{"session":"approved"}"#)?;
    while let Some(cmd) = frame(&mut input).unwrap_or_default() {
        if cmd == b"CLOSE" {
            session.close();
            return reply(&mut output, br#"{"session":"closed"}"#);
        }
        let Some(request) = cmd.strip_prefix(b"REQUEST ") else {
            return reply(&mut output, ERROR);
        };
        reply(&mut output, &session.dispatch(request))?;
    }
    Ok(())
}
#[cfg(not(target_os = "linux"))]
fn main() {
    std::process::exit(1)
}
