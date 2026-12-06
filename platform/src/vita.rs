// SPDX-License-Identifier: MIT
//! PlayStation Vita: the program's folder on the memory card, `ux0:data/AsterixObelixRecomp`,
//! holds the settings, the saves, the log and, for a program built from source, the game's
//! files (`game/`); a converter package carries them in its own folder (`app0:data/game`).

use std::ffi::c_void;
use std::path::PathBuf;

/// Where a converter package's files are: installed with the program (`data/game/`).
pub const PACKAGE_DIR: &str = "app0:data";

/// The program's folder: settings, saves, `log.txt`, and the game's files in `game/`.
pub fn data_dir() -> PathBuf {
    PathBuf::from("ux0:data/AsterixObelixRecomp")
}

/// Started from the LiveArea, stderr goes nowhere: it goes to `log.txt` in [`data_dir`].
/// newlib here has no `dup2` (and hands out descriptors from 3 up), so descriptor 2's entry in
/// its table is pointed at the file's; neither is ever closed.
pub fn log_to_file() {
    use std::os::fd::IntoRawFd;
    unsafe extern "C" {
        /// newlib's descriptor table (VitaSDK's `io.c`): a descriptor's entry, or null.
        static mut __vita_fdmap: [*mut c_void; 256];
    }
    let dir = data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let Ok(f) = std::fs::File::create(dir.join("log.txt")) else {
        return;
    };
    let fd = f.into_raw_fd() as usize;
    // SAFETY: called first in `main`, before any other thread uses the table; `fd` is an open
    // descriptor below 256 (newlib's limit), and its entry stays valid as it is never closed.
    unsafe {
        let map = &raw mut __vita_fdmap;
        if fd < 256 && !(*map)[fd].is_null() {
            (*map)[2] = (*map)[fd];
        }
    }
}

/// The run-time options (`RC_TRACE`, `RC_RENDERER`, …: docs/DEVELOPMENT.md) where there is no
/// environment to set them in: `env.txt` in [`data_dir`], a `NAME=value` per line (`#` starts a
/// comment). Read first in `main`, while no other thread runs.
pub fn env_from_file() {
    let Ok(text) = std::fs::read_to_string(data_dir().join("env.txt")) else {
        return;
    };
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            std::env::set_var(k.trim(), v.trim());
        }
    }
}

/// The calling thread below the program's others (the window's, SDL's, the sound's): the
/// Vita's scheduler leaves a core to the thread of the highest priority until it waits, and
/// the game polls its clock in loops that never wait. The guest's thread takes this, so it
/// runs whenever the others wait (the frame shown, the sound written).
pub fn lower_priority() {
    #[link(name = "SceKernelThreadMgr_stub")]
    unsafe extern "C" {
        fn sceKernelChangeThreadPriority(thid: i32, priority: i32) -> i32;
    }
    /// The process's default user priority (`SCE_KERNEL_DEFAULT_PRIORITY_USER`, relative);
    /// larger numbers are lower priorities.
    const DEFAULT: i32 = 0x1000_0100;
    // SAFETY: a plain call on the calling thread (0).
    let r = unsafe { sceKernelChangeThreadPriority(0, DEFAULT + 8) };
    if r < 0 {
        eprintln!("vita: the guest's priority not lowered ({r:#x})");
    }
}
