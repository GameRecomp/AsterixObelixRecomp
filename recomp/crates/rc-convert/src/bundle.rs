// SPDX-License-Identifier: MIT
//! Files appended to a program (Windows: one `.exe` holding everything, WarioLand3Recomp's
//! format). The program file is left as it is; after it come the files' bytes, a directory and a
//! trailer. Windows loads a program by its headers and ignores what follows the last section,
//! and the program finds the files by reading its own end (`rc_runtime::bundle`, which reads
//! this format).
//!
//! The format, all numbers little-endian:
//!
//! - the files' bytes, one after another;
//! - the directory: a `u32` count, then per file a `u16` name length, the name (UTF-8), the
//!   file's `u64` offset from the start of the whole file and its `u64` size;
//! - the trailer, 16 bytes: the directory's `u64` offset, then [`MAGIC`].

use std::io::Write;

/// The trailer's last eight bytes.
pub const MAGIC: &[u8; 8] = b"RCFILES\0";

/// Writes a program and then files after it, one at a time (the game's files stream through
/// without being held).
pub struct Writer<W: Write> {
    out: W,
    at: u64,
    dir: Vec<u8>,
    count: u32,
    /// The file being written: its directory entry's place for the size, and its start.
    open: Option<(usize, u64)>,
}

impl<W: Write> Writer<W> {
    /// Start with the program's bytes.
    pub fn new(mut out: W, program: &[u8]) -> std::io::Result<Self> {
        out.write_all(program)?;
        Ok(Writer {
            out,
            at: program.len() as u64,
            dir: Vec::new(),
            count: 0,
            open: None,
        })
    }

    /// Begin a file named `name` (its bytes follow by [`Writer::write`]).
    pub fn begin(&mut self, name: &str) -> std::io::Result<()> {
        self.end();
        let n = u16::try_from(name.len()).map_err(|_| {
            std::io::Error::new(std::io::ErrorKind::InvalidInput, "a name too long")
        })?;
        self.dir.extend_from_slice(&n.to_le_bytes());
        self.dir.extend_from_slice(name.as_bytes());
        self.dir.extend_from_slice(&self.at.to_le_bytes());
        let size_at = self.dir.len();
        self.dir.extend_from_slice(&0u64.to_le_bytes());
        self.count += 1;
        self.open = Some((size_at, self.at));
        Ok(())
    }

    pub fn write(&mut self, data: &[u8]) -> std::io::Result<()> {
        self.out.write_all(data)?;
        self.at += data.len() as u64;
        Ok(())
    }

    /// A whole file.
    pub fn file(&mut self, name: &str, data: &[u8]) -> std::io::Result<()> {
        self.begin(name)?;
        self.write(data)
    }

    fn end(&mut self) {
        if let Some((size_at, start)) = self.open.take() {
            self.dir[size_at..size_at + 8].copy_from_slice(&(self.at - start).to_le_bytes());
        }
    }

    /// The directory and the trailer: the output.
    pub fn finish(mut self) -> std::io::Result<W> {
        self.end();
        let dir_at = self.at;
        self.out.write_all(&self.count.to_le_bytes())?;
        self.out.write_all(&self.dir)?;
        self.out.write_all(&dir_at.to_le_bytes())?;
        self.out.write_all(MAGIC)?;
        Ok(self.out)
    }
}

/// `program` with `files` (name, bytes) appended.
pub fn append(program: &[u8], files: &[(&str, &[u8])]) -> Result<Vec<u8>, String> {
    let mut w = Writer::new(Vec::new(), program).map_err(|e| e.to_string())?;
    for (name, data) in files {
        w.file(name, data).map_err(|e| e.to_string())?;
    }
    w.finish().map_err(|e| e.to_string())
}

/// The files appended to `bytes` (name, bytes), when there are any.
pub fn read(bytes: &[u8]) -> Option<Vec<(String, &[u8])>> {
    let n = bytes.len();
    if n < 16 || &bytes[n - 8..] != MAGIC {
        return None;
    }
    let u64_at = |at: usize| -> Option<u64> {
        Some(u64::from_le_bytes(bytes.get(at..at + 8)?.try_into().ok()?))
    };
    let mut at = usize::try_from(u64_at(n - 16)?).ok()?;
    let count = u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?);
    at += 4;
    let mut out = Vec::new();
    for _ in 0..count {
        let len = u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?) as usize;
        let name = std::str::from_utf8(bytes.get(at + 2..at + 2 + len)?).ok()?;
        at += 2 + len;
        let offset = usize::try_from(u64_at(at)?).ok()?;
        let size = usize::try_from(u64_at(at + 8)?).ok()?;
        at += 16;
        out.push((
            name.to_string(),
            bytes.get(offset..offset.checked_add(size)?)?,
        ));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_appended_to_a_program_come_back() {
        let exe = append(b"MZ program", &[("a.bin", b"code"), ("data/game/x", b"")]).unwrap();
        assert!(exe.starts_with(b"MZ program"));
        let files = read(&exe).unwrap();
        assert_eq!(files.len(), 2);
        assert_eq!((files[0].0.as_str(), files[0].1), ("a.bin", &b"code"[..]));
        assert_eq!((files[1].0.as_str(), files[1].1), ("data/game/x", &b""[..]));
        assert!(read(b"MZ program").is_none());
    }

    #[test]
    fn a_file_may_come_in_pieces() {
        let mut w = Writer::new(Vec::new(), b"MZ").unwrap();
        w.begin("big").unwrap();
        w.write(b"ab").unwrap();
        w.write(b"cd").unwrap();
        w.file("small", b"e").unwrap();
        let exe = w.finish().unwrap();
        let files = read(&exe).unwrap();
        assert_eq!(files[0], ("big".to_string(), &b"abcd"[..]));
        assert_eq!(files[1], ("small".to_string(), &b"e"[..]));
    }
}
