// SPDX-License-Identifier: MIT
//! Android (tools/build-android): SDL's `SDLActivity` loads the program as `libmain.so` and calls
//! its `SDL_main`. A converter package carries the game's code and files as assets under
//! `assets/data/` with an index, `files.txt` (a line per entry: its size and path, directories
//! ending in `/`). On the first start, and after an update brings a different index, they are
//! unpacked into the app's own storage, where the shell finds them as beside a desktop program
//! (TechnoMageRecomp's way, the assets read through SDL, which reads a relative path there).
//!
//! The rest is SDL's: the whole screen (a fullscreen window hides the system bars, sticky
//! immersive), the screen kept on while the game runs, the back button as a key (the shell's
//! hint), the gamepads and the sound.

use std::ffi::{c_int, CStr, CString};
use std::io::Write;
use std::path::{Path, PathBuf};

/// The app's own storage (`Context.getFilesDir()`): the settings, saves and unpacked data.
pub fn internal_dir() -> Option<PathBuf> {
    // SAFETY: SDL returns a NUL-terminated path it owns (or null).
    let p = unsafe { sdl3::sys::system::SDL_GetAndroidInternalStoragePath() };
    if p.is_null() {
        return None;
    }
    // SAFETY: checked for null; SDL keeps the string.
    let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    Some(PathBuf::from(s))
}

/// Started from the launcher, stderr goes nowhere: it goes to `log.txt` in the app's storage
/// (readable with `adb shell run-as io.github.gamerecomp.asterixobelixrecomp cat files/log.txt`).
pub fn log_to_file() {
    use std::os::fd::IntoRawFd;
    unsafe extern "C" {
        fn dup2(old: c_int, new: c_int) -> c_int;
    }
    let Some(dir) = internal_dir() else {
        return;
    };
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(f) = std::fs::File::create(dir.join("log.txt")) {
        let fd = f.into_raw_fd();
        // SAFETY: both descriptors are open; stderr now writes to the file (which stays open).
        unsafe {
            dup2(fd, 2);
        }
    }
}

/// An asset's whole content (`path` below `assets/`), read by SDL.
fn asset(path: &str) -> Option<Vec<u8>> {
    let name = CString::new(path).ok()?;
    let mut size = 0usize;
    // SAFETY: a NUL-terminated name and a place for the size; SDL returns a buffer it allocated
    // (or null), freed below once copied.
    unsafe {
        let p = sdl3::sys::iostream::SDL_LoadFile(name.as_ptr(), &mut size);
        if p.is_null() {
            return None;
        }
        let v = std::slice::from_raw_parts(p as *const u8, size).to_vec();
        sdl3::sys::stdinc::SDL_free(p);
        Some(v)
    }
}

/// The package's data directory (`data/` of a desktop package): unpacked from the assets if
/// they differ from what was unpacked before. `None` without bundled data (a shell APK without
/// a game).
pub fn bundled_data() -> Option<PathBuf> {
    let index = String::from_utf8(asset("data/files.txt")?).ok()?;
    let root = internal_dir()?.join("data");
    let stamp = root.join("files.txt");
    // The index names the files and their sizes only: a package converted again keeps the
    // game's files and often its code's length, and was taken for the one unpacked before (the
    // first installation's code ran on, without what came since). The code's checksum goes
    // with it.
    let stamp_text = format!("{index}# code {:016x}\n", code_checksum(&index));
    if std::fs::read_to_string(&stamp).ok().as_deref() == Some(stamp_text.as_str()) {
        return Some(root);
    }
    eprintln!("android: unpacking the game's files to {}", root.display());
    // The index last, so an interrupted unpacking is done again on the next start.
    let _ = std::fs::remove_file(&stamp);
    let total: u64 = index
        .lines()
        .filter_map(|l| l.split_once(' ')?.0.parse::<u64>().ok())
        .sum();
    let mut done = 0u64;
    let mut shown = 0;
    for line in index.lines() {
        let Some((size, path)) = line.split_once(' ') else {
            continue;
        };
        if path.split('/').any(|p| p == "..") || path.starts_with('/') {
            continue;
        }
        let dest = root.join(path);
        if path.ends_with('/') {
            if let Err(e) = std::fs::create_dir_all(&dest) {
                eprintln!("android: {}: {e}", dest.display());
                return None;
            }
            continue;
        }
        if let Err(e) = unpack(&format!("data/{path}"), &dest) {
            eprintln!("android: {path}: {e}");
            return None;
        }
        done += size.parse::<u64>().unwrap_or(0);
        let percent = (done * 100).checked_div(total).unwrap_or(100);
        if percent >= shown + 10 {
            shown = percent;
            eprintln!("android: {percent} % unpacked");
        }
    }
    std::fs::write(&stamp, &stamp_text).ok()?;
    Some(root)
}

/// The converted code's checksum (FNV-1a over the `code-*` files the index lists).
fn code_checksum(index: &str) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for line in index.lines() {
        let Some((_, path)) = line.split_once(' ') else {
            continue;
        };
        if !path
            .rsplit('/')
            .next()
            .is_some_and(|n| n.starts_with("code-"))
        {
            continue;
        }
        for &b in path
            .as_bytes()
            .iter()
            .chain(&asset(&format!("data/{path}")).unwrap_or_default())
        {
            h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    h
}

/// One asset into a file, replaced whole.
fn unpack(asset_path: &str, dest: &Path) -> std::io::Result<()> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let data = asset(asset_path).ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::NotFound, "not in the package's assets")
    })?;
    let mut out = std::fs::File::create(dest)?;
    out.write_all(&data)?;
    out.flush()
}
