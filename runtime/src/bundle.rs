// SPDX-License-Identifier: MIT
//! Files the converter appended to the program itself (Windows: one `.exe` holding the code and
//! the game's files; `rc_convert::bundle` writes this format, WarioLand3Recomp's). After the
//! program's own bytes: the files, a directory (a `u32` count, then per file a `u16` name length,
//! the name, a `u64` offset from the file's start and a `u64` size) and a 16-byte trailer (the
//! directory's `u64` offset, then [`MAGIC`]); numbers little-endian.
//!
//! The program unpacks them once ([`unpack`]) into a folder of its own and runs from there, as
//! from a package's `data/` beside it.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// The trailer's last eight bytes.
pub const MAGIC: &[u8; 8] = b"RCFILES\0";

/// The marker an unpacked folder gets when it is complete.
const COMPLETE: &str = ".complete";

/// Files appended to a program: (name, offset, size).
pub type Files = Vec<(String, u64, u64)>;

/// The files appended to the program at `path`, and the directory's offset. `None` when it
/// carries none.
pub fn files_in(path: &Path) -> Option<(Files, u64)> {
    let mut f = File::open(path).ok()?;
    let len = f.seek(SeekFrom::End(0)).ok()?;
    if len < 16 {
        return None;
    }
    let mut trailer = [0u8; 16];
    f.seek(SeekFrom::Start(len - 16)).ok()?;
    f.read_exact(&mut trailer).ok()?;
    if &trailer[8..] != MAGIC {
        return None;
    }
    let dir_at = u64::from_le_bytes(trailer[..8].try_into().ok()?);
    let dir_len = usize::try_from(len.checked_sub(16)?.checked_sub(dir_at)?).ok()?;
    let mut dir = vec![0u8; dir_len];
    f.seek(SeekFrom::Start(dir_at)).ok()?;
    f.read_exact(&mut dir).ok()?;
    let list = parse(&dir)?;
    list.iter()
        .all(|(_, at, n)| at.checked_add(*n).is_some_and(|e| e <= dir_at))
        .then_some((list, dir_at))
}

fn parse(dir: &[u8]) -> Option<Files> {
    let count = u32::from_le_bytes(dir.get(..4)?.try_into().ok()?);
    let mut at = 4;
    let mut out = Vec::new();
    for _ in 0..count {
        let len = u16::from_le_bytes(dir.get(at..at + 2)?.try_into().ok()?) as usize;
        let name = std::str::from_utf8(dir.get(at + 2..at + 2 + len)?).ok()?;
        at += 2 + len;
        let offset = u64::from_le_bytes(dir.get(at..at + 8)?.try_into().ok()?);
        let size = u64::from_le_bytes(dir.get(at + 8..at + 16)?.try_into().ok()?);
        at += 16;
        out.push((name.to_string(), offset, size));
    }
    Some(out)
}

/// A name that stays inside the folder it is unpacked to (no `..`, no root).
fn safe(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('/')
        && !name.contains('\\')
        && !name.contains(':')
        && name
            .split('/')
            .all(|p| !p.is_empty() && p != "." && p != "..")
}

/// FNV-1a over the names and bytes of the converted code's files (`code-*`) among `files`.
fn code_checksum(program: &Path, files: &[(String, u64, u64)]) -> std::io::Result<u64> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = File::open(program)?;
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut mix = |bytes: &[u8]| {
        for &b in bytes {
            h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
    };
    for (n, at, size) in files {
        if !n.rsplit('/').next().is_some_and(|x| x.starts_with("code-")) {
            continue;
        }
        mix(n.as_bytes());
        f.seek(SeekFrom::Start(*at))?;
        let mut bytes = vec![0u8; *size as usize];
        f.read_exact(&mut bytes)?;
        mix(&bytes);
    }
    Ok(h)
}

/// The files appended to the program at `program` unpacked into a folder below `base` named
/// after them (`package-<…>`), once: a later start finds it complete and uses it. Folders of
/// other versions below `base` are removed. `None` when the program carries no files.
pub fn unpack(program: &Path, base: &Path) -> std::io::Result<Option<PathBuf>> {
    let Some((files, dir_at)) = files_in(program) else {
        return Ok(None);
    };
    let len = std::fs::metadata(program)?.len();
    // Where the files are and how long the program is do not tell one package from another
    // converted again (the game's files the same, the code often as long): the code's checksum
    // goes into the name too, or an older package's code would run on.
    let name = format!(
        "package-{dir_at:x}-{len:x}-{:016x}",
        code_checksum(program, &files)?
    );
    let dir = base.join(&name);
    if dir.join(COMPLETE).is_file() {
        return Ok(Some(dir));
    }
    std::fs::create_dir_all(base)?;
    for e in std::fs::read_dir(base)?.flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        if n.starts_with("package-") && n != name {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
    let mut f = File::open(program)?;
    let mut buf = vec![0u8; 1 << 20];
    for (n, at, size) in files {
        if !safe(&n) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("{n}: not a file of the package"),
            ));
        }
        let path = dir.join(&n);
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p)?;
        }
        let mut out = File::create(&path)?;
        f.seek(SeekFrom::Start(at))?;
        let mut left = size;
        while left > 0 {
            let k = left.min(buf.len() as u64) as usize;
            f.read_exact(&mut buf[..k])?;
            out.write_all(&buf[..k])?;
            left -= k as u64;
        }
    }
    File::create(dir.join(COMPLETE))?;
    Ok(Some(dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A program with files appended, as the converter writes it.
    fn program(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut b = b"MZ program".to_vec();
        let mut dir = (files.len() as u32).to_le_bytes().to_vec();
        for (name, data) in files {
            dir.extend_from_slice(&(name.len() as u16).to_le_bytes());
            dir.extend_from_slice(name.as_bytes());
            dir.extend_from_slice(&(b.len() as u64).to_le_bytes());
            dir.extend_from_slice(&(data.len() as u64).to_le_bytes());
            b.extend_from_slice(data);
        }
        let dir_at = b.len() as u64;
        b.extend_from_slice(&dir);
        b.extend_from_slice(&dir_at.to_le_bytes());
        b.extend_from_slice(MAGIC);
        b
    }

    #[test]
    fn a_programs_files_are_unpacked_once() {
        let tmp = std::env::temp_dir().join(format!("rc-bundle-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let exe = tmp.join("program.exe");
        std::fs::write(
            &exe,
            program(&[("data/a", b"abc"), ("data/game/cd/x", b"")]),
        )
        .unwrap();
        let base = tmp.join("cache");
        std::fs::create_dir_all(base.join("package-old")).unwrap();
        let dir = unpack(&exe, &base).unwrap().unwrap();
        assert_eq!(std::fs::read(dir.join("data/a")).unwrap(), b"abc");
        assert!(dir.join("data/game/cd/x").is_file());
        assert!(!base.join("package-old").exists());
        // Again: the folder as it is.
        std::fs::write(dir.join("data/a"), b"kept").unwrap();
        assert_eq!(unpack(&exe, &base).unwrap().unwrap(), dir);
        assert_eq!(std::fs::read(dir.join("data/a")).unwrap(), b"kept");
        // A program without files, and a name that would leave the folder.
        std::fs::write(&exe, b"MZ program").unwrap();
        assert!(unpack(&exe, &base).unwrap().is_none());
        std::fs::write(&exe, program(&[("../evil", b"x")])).unwrap();
        assert!(unpack(&exe, &base).is_err());
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
