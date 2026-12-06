// SPDX-License-Identifier: MIT
//! The code section a shell reserves inside its own program for the game's native code, where the
//! system runs no code a program copies into memory: iOS (only code signed with the program,
//! [`crate::macho`]) and the Switch (homebrew gets no memory it may make executable,
//! [`crate::nro`]). The converter writes the section; `rc_runtime::native::section_blob` reads it.
//!
//! The format: `RCCODES\0`, the number of blobs (u32), an entry for each (the program's lower-case
//! name, 64 bytes padded with zeros; the blob's offset in the section and its length, u32 each),
//! then the blobs, each at a multiple of 64 bytes; zeros up to the section's size. Numbers
//! little-endian.

use crate::Error;

pub const MAGIC: &[u8; 8] = b"RCCODES\0";
pub const ENTRY: usize = 72;
/// The blobs' alignment in the section (their code is 64-aligned within them).
pub const BLOB_ALIGN: usize = 64;

/// A section of `size` bytes holding `blobs` (the program's name, the blob); `what` names the
/// shell in the error when they do not fit.
pub fn build(size: usize, blobs: &[(String, &[u8])], what: &str) -> Result<Vec<u8>, Error> {
    let mut section = Vec::with_capacity(size);
    section.extend_from_slice(MAGIC);
    section.extend_from_slice(&(blobs.len() as u32).to_le_bytes());
    let mut at = (12 + blobs.len() * ENTRY).div_ceil(BLOB_ALIGN) * BLOB_ALIGN;
    let mut places = Vec::new();
    for (name, blob) in blobs {
        if name.len() > 64 {
            return Err(format!(
                "{name}: a program's name has at most 64 bytes here"
            ));
        }
        let mut entry = [0u8; ENTRY];
        entry[..name.len()].copy_from_slice(name.as_bytes());
        entry[64..68].copy_from_slice(&(at as u32).to_le_bytes());
        entry[68..72].copy_from_slice(&(blob.len() as u32).to_le_bytes());
        section.extend_from_slice(&entry);
        places.push(at);
        at = (at + blob.len()).div_ceil(BLOB_ALIGN) * BLOB_ALIGN;
    }
    if at > size {
        return Err(format!(
            "the game's code ({:.1} MB) does not fit the {what}'s code section ({:.1} MB)",
            at as f64 / 1e6,
            size as f64 / 1e6
        ));
    }
    section.resize(size, 0);
    for ((_, blob), &place) in blobs.iter().zip(&places) {
        section[place..place + blob.len()].copy_from_slice(blob);
    }
    Ok(section)
}
