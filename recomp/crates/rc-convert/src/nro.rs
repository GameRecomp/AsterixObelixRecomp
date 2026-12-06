// SPDX-License-Identifier: MIT
//! Nintendo Switch packages: the homebrew program (`.nro`) itself, with the game's native code
//! inside it and the game's files in its RomFS. Homebrew gets no memory it may make executable
//! (no JIT), so the shell reserves a code section in its text segment (8 MiB, marked by
//! [`SPACE_MAGIC`] and its size, zeros else) and the converter writes the code there
//! ([`crate::section`]'s format); the homebrew loader maps the text segment executable as it is,
//! and `rc_runtime::native` runs the code in place. An NRO's header carries no hashes of its
//! segments, so nothing else changes.
//!
//! After the program's segments comes the asset section (`ASET`): the icon (JPEG) and the NACP
//! (title, author, version) that `tools/build-switch` put there stay; the RomFS is replaced by one
//! holding the game's files and the licences (libnx mounts it as `romfs:`).
//!
//! The NRO header (little-endian): at 0x10 `NRO0`, at 0x18 the program's size (its segments,
//! without the assets), at 0x20 the text segment's file offset and size (the file holds the
//! segments as they are mapped).

use crate::Error;

/// The empty code section's first bytes in the shell, then its size (u32).
pub const SPACE_MAGIC: &[u8; 8] = b"RCSPACE\0";
/// The code section's alignment in the program.
const SPACE_ALIGN: usize = 0x1000;

const ASET: &[u8; 4] = b"ASET";
const ASET_HEADER: usize = 0x38;

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn u64_at(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(at..at + 8)?.try_into().ok()?))
}

/// An NRO's program size (where the assets start) and its text segment (file offset, size).
fn layout(bin: &[u8]) -> Result<(usize, (usize, usize)), Error> {
    if bin.get(0x10..0x14) != Some(b"NRO0") {
        return Err("not a Switch program (.nro)".into());
    }
    let bad = || "a damaged .nro header".to_string();
    let size = u32_at(bin, 0x18).ok_or_else(bad)? as usize;
    let text = (
        u32_at(bin, 0x20).ok_or_else(bad)? as usize,
        u32_at(bin, 0x24).ok_or_else(bad)? as usize,
    );
    if size > bin.len() || text.0.checked_add(text.1).is_none_or(|e| e > size) {
        return Err(bad());
    }
    Ok((size, text))
}

/// The shell's empty code section: its file offset and size.
pub fn code_space(bin: &[u8]) -> Result<(usize, usize), Error> {
    let (_, (text, text_size)) = layout(bin)?;
    let end = text + text_size;
    let mut at = text.div_ceil(SPACE_ALIGN) * SPACE_ALIGN;
    while at + 16 <= end {
        if &bin[at..at + 8] == SPACE_MAGIC {
            let size = u32_at(bin, at + 8).unwrap_or(0) as usize;
            if size >= 16 && at + size <= end {
                return Ok((at, size));
            }
        }
        at += SPACE_ALIGN;
    }
    Err("the Switch shell has no code section: a shell for another system?".into())
}

/// The icon and the NACP of an NRO's asset section (empty when it has none).
fn icon_and_nacp(bin: &[u8], size: usize) -> Result<(&[u8], &[u8]), Error> {
    let aset = &bin[size..];
    if aset.is_empty() {
        return Ok((&[], &[]));
    }
    if aset.get(..4) != Some(&ASET[..]) {
        return Err("the .nro's assets are damaged".into());
    }
    let part = |i: usize| -> Result<&[u8], Error> {
        let damaged = || "the .nro's assets are damaged".to_string();
        let off = u64_at(aset, 8 + i * 16).ok_or_else(damaged)? as usize;
        let len = u64_at(aset, 16 + i * 16).ok_or_else(damaged)? as usize;
        aset.get(off..off.checked_add(len).ok_or_else(damaged)?)
            .ok_or_else(damaged)
    };
    Ok((part(0)?, part(1)?))
}

/// The package: `bin` (the shell) with its code section holding `blobs` (the program's name, the
/// blob) and a RomFS of `files` (paths with `/`, bytes), the icon and the NACP kept.
pub fn fill(
    bin: &[u8],
    blobs: &[(String, &[u8])],
    files: &[(&str, &[u8])],
) -> Result<Vec<u8>, Error> {
    let (size, _) = layout(bin)?;
    let (at, space) = code_space(bin)?;
    let (icon, nacp) = icon_and_nacp(bin, size)?;
    let section = crate::section::build(space, blobs, "Switch shell")?;
    let romfs = romfs(files)?;
    let mut out = Vec::with_capacity(size + ASET_HEADER + icon.len() + nacp.len() + romfs.len());
    out.extend_from_slice(&bin[..size]);
    out[at..at + space].copy_from_slice(&section);
    let mut parts = Vec::new();
    let mut off = ASET_HEADER;
    for p in [icon, nacp, &romfs[..]] {
        parts.push((off, p.len()));
        off += p.len();
    }
    out.extend_from_slice(ASET);
    out.extend_from_slice(&0u32.to_le_bytes());
    for (o, l) in parts {
        out.extend_from_slice(&(o as u64).to_le_bytes());
        out.extend_from_slice(&(l as u64).to_le_bytes());
    }
    out.extend_from_slice(icon);
    out.extend_from_slice(nacp);
    out.extend_from_slice(&romfs);
    Ok(out)
}

const NONE: u32 = u32::MAX;
/// Where the files' data starts in a RomFS (as devkitPro's build_romfs places it).
const DATA_AT: usize = 0x200;
const HEADER: usize = 0x50;

/// The hash RomFS lookups use (libnx's `calcHash`), of a name in the directory at `parent`.
fn hash(parent: u32, name: &[u8], buckets: usize) -> usize {
    let mut h = parent ^ 123_456_789;
    for &c in name {
        h = h.rotate_right(5) ^ u32::from(c);
    }
    h as usize % buckets
}

/// The number of hash buckets for `n` entries (build_romfs's choice: odd, not divisible by small
/// primes).
fn buckets(n: usize) -> usize {
    if n < 3 {
        return 3;
    }
    if n < 19 {
        return n | 1;
    }
    let mut c = n;
    while [2, 3, 5, 7, 11, 13, 17]
        .iter()
        .any(|p| c.is_multiple_of(*p))
    {
        c += 1;
    }
    c
}

fn pad4(v: &mut Vec<u8>) {
    while !v.len().is_multiple_of(4) {
        v.push(0);
    }
}

/// A directory of the RomFS being made: its name, its parent's index, its directories and files
/// (indices), its entry's offset in the directory table.
struct Dir<'a> {
    name: &'a str,
    parent: usize,
    dirs: Vec<usize>,
    files: Vec<usize>,
    at: u32,
}

/// An entry's size in its table: six (directories) or eight (files) words and the name, padded
/// to 4 bytes.
fn entry_size(words: usize, name: &str) -> u32 {
    (words * 4 + name.len().div_ceil(4) * 4) as u32
}

/// A RomFS image of `files` (paths below its root, `/` between the parts, and their bytes);
/// directories are made as the paths need them.
pub fn romfs(files: &[(&str, &[u8])]) -> Result<Vec<u8>, Error> {
    let root = Dir {
        name: "",
        parent: 0,
        dirs: Vec::new(),
        files: Vec::new(),
        at: 0,
    };
    let mut dirs = vec![root];
    // (name, its directory) of every file, in the order given.
    let mut names: Vec<(&str, usize)> = Vec::with_capacity(files.len());
    for (i, (path, _)) in files.iter().enumerate() {
        let parts: Vec<&str> = path.split('/').collect();
        if parts
            .iter()
            .any(|p| p.is_empty() || *p == "." || *p == "..")
        {
            return Err(format!("{path:?}: not a path for the RomFS"));
        }
        let (name, within) = parts.split_last().expect("split gives a part");
        let mut d = 0;
        for part in within {
            d = match dirs[d].dirs.iter().find(|&&c| dirs[c].name == *part) {
                Some(&c) => c,
                None => {
                    dirs.push(Dir {
                        name: part,
                        parent: d,
                        dirs: Vec::new(),
                        files: Vec::new(),
                        at: 0,
                    });
                    let c = dirs.len() - 1;
                    dirs[d].dirs.push(c);
                    c
                }
            };
        }
        if dirs[d].files.iter().any(|&f| names[f].0 == *name)
            || dirs[d].dirs.iter().any(|&c| dirs[c].name == *name)
        {
            return Err(format!("{path}: twice in the RomFS"));
        }
        dirs[d].files.push(i);
        names.push((name, d));
    }

    // The tables' offsets: directories in the order made (the root first), files as given.
    let mut at = 0;
    for d in &mut dirs {
        d.at = at;
        at += entry_size(6, d.name);
    }
    let mut file_at = Vec::with_capacity(files.len());
    let mut at = 0;
    for (name, _) in &names {
        file_at.push(at);
        at += entry_size(8, name);
    }

    // The files' data, each at a multiple of 16.
    let mut data = Vec::new();
    let mut places = Vec::new();
    for (_, bytes) in files {
        while !data.len().is_multiple_of(16) {
            data.push(0);
        }
        places.push(data.len());
        data.extend_from_slice(bytes);
    }

    // The directory table and its hash table.
    let nd = buckets(dirs.len());
    let mut dir_hash = vec![NONE; nd];
    let mut dir_table = Vec::new();
    for d in &dirs {
        let parent = dirs[d.parent].at;
        let siblings = &dirs[d.parent].dirs;
        let sibling = siblings
            .iter()
            .position(|&c| dirs[c].at == d.at && d.at != 0)
            .and_then(|k| siblings.get(k + 1))
            .map_or(NONE, |&c| dirs[c].at);
        let b = hash(parent, d.name.as_bytes(), nd);
        let next = dir_hash[b];
        dir_hash[b] = d.at;
        for v in [
            parent,
            sibling,
            d.dirs.first().map_or(NONE, |&c| dirs[c].at),
            d.files.first().map_or(NONE, |&f| file_at[f]),
            next,
            d.name.len() as u32,
        ] {
            dir_table.extend_from_slice(&v.to_le_bytes());
        }
        dir_table.extend_from_slice(d.name.as_bytes());
        pad4(&mut dir_table);
    }

    // The file table and its hash table: each file chained to the next in its directory.
    let nf = buckets(files.len());
    let mut file_hash = vec![NONE; nf];
    let mut file_table = Vec::new();
    for (i, (name, d)) in names.iter().enumerate() {
        let parent = dirs[*d].at;
        let in_dir = &dirs[*d].files;
        let k = in_dir.iter().position(|&f| f == i).expect("listed");
        let sibling = in_dir.get(k + 1).map_or(NONE, |&f| file_at[f]);
        let b = hash(parent, name.as_bytes(), nf);
        let next = file_hash[b];
        file_hash[b] = file_at[i];
        file_table.extend_from_slice(&parent.to_le_bytes());
        file_table.extend_from_slice(&sibling.to_le_bytes());
        file_table.extend_from_slice(&(places[i] as u64).to_le_bytes());
        file_table.extend_from_slice(&(files[i].1.len() as u64).to_le_bytes());
        file_table.extend_from_slice(&next.to_le_bytes());
        file_table.extend_from_slice(&(name.len() as u32).to_le_bytes());
        file_table.extend_from_slice(name.as_bytes());
        pad4(&mut file_table);
    }

    let mut out = vec![0u8; DATA_AT];
    out.extend_from_slice(&data);
    pad4(&mut out);
    let place = |out: &mut Vec<u8>, bytes: &[u8]| {
        let at = out.len();
        out.extend_from_slice(bytes);
        pad4(out);
        (at as u64, bytes.len() as u64)
    };
    let as_bytes = |t: &[u32]| t.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
    let dh = place(&mut out, &as_bytes(&dir_hash));
    let dt = place(&mut out, &dir_table);
    let fh = place(&mut out, &as_bytes(&file_hash));
    let ft = place(&mut out, &file_table);
    let header = [
        HEADER as u64,
        dh.0,
        dh.1,
        dt.0,
        dt.1,
        fh.0,
        fh.1,
        ft.0,
        ft.1,
        DATA_AT as u64,
    ];
    for (i, v) in header.iter().enumerate() {
        out[i * 8..i * 8 + 8].copy_from_slice(&v.to_le_bytes());
    }
    Ok(out)
}

/// A file of a RomFS made by [`romfs`], looked up as libnx does (each part of the path by its
/// hash bucket).
pub fn romfs_file<'a>(image: &'a [u8], path: &str) -> Option<&'a [u8]> {
    let h = |i: usize| u64_at(image, i * 8).map(|v| v as usize);
    let (dh_at, dh_len, dt_at) = (h(1)?, h(2)?, h(3)?);
    let (fh_at, fh_len, ft_at, data_at) = (h(5)?, h(6)?, h(7)?, h(9)?);
    let (parts, name) = match path.rsplit_once('/') {
        Some((dirs, name)) => (dirs.split('/').collect::<Vec<_>>(), name),
        None => (Vec::new(), path),
    };
    // Through the directories: an entry's parent, then its name at 20 (length) and 24.
    let mut dir = 0u32;
    for part in parts {
        let mut e = u32_at(image, dh_at + 4 * hash(dir, part.as_bytes(), dh_len / 4))?;
        loop {
            if e == NONE {
                return None;
            }
            let at = dt_at + e as usize;
            let len = u32_at(image, at + 20)? as usize;
            if u32_at(image, at)? == dir && image.get(at + 24..at + 24 + len)? == part.as_bytes() {
                dir = e;
                break;
            }
            e = u32_at(image, at + 16)?;
        }
    }
    let mut e = u32_at(image, fh_at + 4 * hash(dir, name.as_bytes(), fh_len / 4))?;
    while e != NONE {
        let at = ft_at + e as usize;
        let len = u32_at(image, at + 28)? as usize;
        if u32_at(image, at)? == dir && image.get(at + 32..at + 32 + len)? == name.as_bytes() {
            let off = data_at + u64_at(image, at + 8)? as usize;
            let size = u64_at(image, at + 16)? as usize;
            return image.get(off..off + size);
        }
        e = u32_at(image, at + 24)?;
    }
    None
}

/// The names in a RomFS directory made by [`romfs`] (`""` the root), as libnx lists them: its
/// directories, then its files, each by its sibling chain.
pub fn romfs_list(image: &[u8], path: &str) -> Option<Vec<String>> {
    let h = |i: usize| u64_at(image, i * 8).map(|v| v as usize);
    let (dt_at, ft_at) = (h(3)?, h(7)?);
    let mut dir = 0u32;
    for part in path.split('/').filter(|p| !p.is_empty()) {
        let mut c = u32_at(image, dt_at + dir as usize + 8)?;
        loop {
            if c == NONE {
                return None;
            }
            let at = dt_at + c as usize;
            let len = u32_at(image, at + 20)? as usize;
            if image.get(at + 24..at + 24 + len)? == part.as_bytes() {
                dir = c;
                break;
            }
            c = u32_at(image, at + 4)?;
        }
    }
    let name = |at: usize, len_at: usize| -> Option<String> {
        let len = u32_at(image, at + len_at)? as usize;
        Some(String::from_utf8_lossy(image.get(at + len_at + 4..at + len_at + 4 + len)?).into())
    };
    let mut out = Vec::new();
    let mut c = u32_at(image, dt_at + dir as usize + 8)?;
    while c != NONE {
        out.push(format!("{}/", name(dt_at + c as usize, 20)?));
        c = u32_at(image, dt_at + c as usize + 4)?;
    }
    let mut f = u32_at(image, dt_at + dir as usize + 12)?;
    while f != NONE {
        out.push(name(ft_at + f as usize, 28)?);
        f = u32_at(image, ft_at + f as usize + 4)?;
    }
    Some(out)
}

/// The RomFS of a package made by [`fill`].
pub fn romfs_of(nro: &[u8]) -> Option<&[u8]> {
    let (size, _) = layout(nro).ok()?;
    let aset = &nro[size..];
    if aset.get(..4)? != ASET {
        return None;
    }
    let off = u64_at(aset, 40)? as usize;
    let len = u64_at(aset, 48)? as usize;
    aset.get(off..off + len)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A made-up NRO: the header, a text segment of `text` bytes holding an empty code section of
    /// `space` bytes at 0x1000, an asset section with an icon, a NACP and a RomFS.
    pub(crate) fn program(text: usize, space: usize) -> Vec<u8> {
        let mut b = vec![0u8; text + 0x100];
        b[0x10..0x14].copy_from_slice(b"NRO0");
        let size = b.len() as u32;
        b[0x18..0x1c].copy_from_slice(&size.to_le_bytes());
        b[0x20..0x24].copy_from_slice(&0u32.to_le_bytes());
        b[0x24..0x28].copy_from_slice(&(text as u32).to_le_bytes());
        b[0x1000..0x1008].copy_from_slice(SPACE_MAGIC);
        b[0x1008..0x100c].copy_from_slice(&(space as u32).to_le_bytes());
        if let Some(after) = b.get_mut(0x1000 + space) {
            *after = 0xaa;
        }
        let (icon, nacp, old) = (b"JPEG".as_slice(), [7u8; 0x4000], b"old romfs".as_slice());
        b.extend_from_slice(ASET);
        b.extend_from_slice(&0u32.to_le_bytes());
        let mut off = ASET_HEADER;
        for p in [icon, &nacp[..], old] {
            b.extend_from_slice(&(off as u64).to_le_bytes());
            b.extend_from_slice(&(p.len() as u64).to_le_bytes());
            off += p.len();
        }
        b.extend_from_slice(icon);
        b.extend_from_slice(&nacp);
        b.extend_from_slice(old);
        b
    }

    #[test]
    fn the_code_goes_into_the_section_and_the_files_into_the_romfs() {
        let bin = program(0x4000, 0x2000);
        assert_eq!(code_space(&bin).unwrap(), (0x1000, 0x2000));
        let blob = vec![9u8; 3000];
        let epf = vec![5u8; 777];
        let out = fill(
            &bin,
            &[("obelixw.exe".into(), &blob)],
            &[
                ("game/OBELIX.EPF", &epf),
                ("game/cd/obelix.bmp", b"BM"),
                ("LICENSES.txt", b"text"),
            ],
        )
        .unwrap();
        // The program's bytes but the section are the shell's.
        let size = layout(&bin).unwrap().0;
        assert_eq!(&out[..0x1000], &bin[..0x1000]);
        assert_eq!(&out[0x3000..size], &bin[0x3000..size]);
        assert_eq!(&out[0x1000..0x1008], crate::section::MAGIC);
        assert_eq!(&out[0x100c..0x1017], b"obelixw.exe");
        // The icon and the NACP kept, the new RomFS readable.
        let (icon, nacp) = icon_and_nacp(&out, size).unwrap();
        assert_eq!((icon, nacp.len()), (&b"JPEG"[..], 0x4000));
        let fs = romfs_of(&out).unwrap();
        assert_eq!(romfs_file(fs, "game/OBELIX.EPF"), Some(&epf[..]));
        assert_eq!(romfs_file(fs, "game/cd/obelix.bmp"), Some(&b"BM"[..]));
        assert_eq!(romfs_file(fs, "LICENSES.txt"), Some(&b"text"[..]));
        assert_eq!(romfs_file(fs, "OBELIX.EPF"), None);
        assert_eq!(romfs_file(fs, "game/other"), None);
        assert_eq!(romfs_list(fs, "").unwrap(), ["game/", "LICENSES.txt"]);
        assert_eq!(romfs_list(fs, "game").unwrap(), ["cd/", "OBELIX.EPF"]);
        assert_eq!(romfs_list(fs, "game/cd").unwrap(), ["obelix.bmp"]);
        // Too large for the section; not an NRO; no section.
        assert!(fill(&bin, &[("x".into(), &vec![1u8; 0x3000])], &[]).is_err());
        assert!(code_space(&[0u8; 0x100]).is_err());
        assert!(code_space(&program(0x4000, 0x8000)).is_err());
    }

    #[test]
    fn many_files_share_their_buckets() {
        let names: Vec<String> = (0..60).map(|i| format!("d{}/file{i}.bin", i % 4)).collect();
        let data: Vec<Vec<u8>> = (0..60).map(|i| vec![i as u8; i * 3]).collect();
        let files: Vec<(&str, &[u8])> = names
            .iter()
            .zip(&data)
            .map(|(n, d)| (n.as_str(), &d[..]))
            .collect();
        let fs = romfs(&files).unwrap();
        for (n, d) in &files {
            assert_eq!(romfs_file(&fs, n), Some(*d), "{n}");
        }
        assert_eq!(romfs_list(&fs, "d1").unwrap().len(), 15);
        assert!(romfs(&[("a//b", b"")]).is_err());
        assert!(romfs(&[("a/b", b""), ("a/b", b"")]).is_err());
    }
}
