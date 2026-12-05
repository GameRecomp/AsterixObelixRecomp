// SPDX-License-Identifier: MIT
//! winmm: the joystick (`joyGetDevCapsA`, `joyGetPos`, `joySetCapture`, `joyReleaseCapture`)
//! from the platform's gamepads, and MCI (`mciSendStringA`, `mciGetErrorStringA`) for the game's
//! MIDI music. `timeGetTime` is in `small`.
//!
//! The game sends four MCI commands (RESEARCH.md): `open sequencer!"<file>.mid" alias <n> wait`,
//! `play <n> from 0 notify`, `stop <n>` and `close <n>`. The pieces are kept here, by alias, each
//! with an MCI device id; `music` plays them and notifies the game's window when one ends.

#![allow(non_snake_case)]

use rc_runtime::cpu::Cpu;
use rc_runtime::imports::{self, ret_stdcall};
use std::collections::BTreeMap;
use std::sync::Mutex;

const JOYERR_NOERROR: u32 = 0;
const JOYERR_PARMS: u32 = 165;
const JOYERR_UNPLUGGED: u32 = 167;

/// Buttons the joystick reports: the game asks for at least four.
const BUTTONS: u32 = 8;

/// The gamepads stand for joystick 1 (id 0) only.
fn plugged(id: u32) -> bool {
    id == 0 && rc_platform::pad::connected()
}

/// `joyGetDevCapsA(id, caps, size)`: a JOYCAPSA (404 bytes).
fn joyGetDevCapsA(c: &mut Cpu) {
    let m = c.mem();
    let (id, caps, size) = (c.arg(0), c.arg(1), c.arg(2));
    if caps == 0 || size < 404 {
        return ret_stdcall(c, JOYERR_PARMS, 3);
    }
    if !plugged(id) {
        return ret_stdcall(c, JOYERR_UNPLUGGED, 3);
    }
    for i in (0..404).step_by(4) {
        m.st32(caps + i, 0);
    }
    m.st16(caps, 0x045e); // wMid
    m.st16(caps + 2, 0x0001); // wPid
    m.write(caps + 4, b"Gamepad\0");
    m.st32(caps + 40, 0xffff); // wXmax
    m.st32(caps + 48, 0xffff); // wYmax
    m.st32(caps + 56, 0xffff); // wZmax
    m.st32(caps + 60, BUTTONS); // wNumButtons
    m.st32(caps + 64, 10); // wPeriodMin
    m.st32(caps + 68, 1000); // wPeriodMax
    m.st32(caps + 100, 2); // wMaxAxes
    m.st32(caps + 104, 2); // wNumAxes
    m.st32(caps + 108, BUTTONS); // wMaxButtons
    ret_stdcall(c, JOYERR_NOERROR, 3);
}

/// The joystick's position (0 to 65535, centre 32767) and buttons (bit `k`: button `k + 1`).
pub fn joy_state() -> (u32, u32, u32) {
    let (buttons, x, y) = crate::pad_state();
    let axis = |v: i16| (i32::from(v) + 32768) as u32;
    // The gamepad's buttons in the order a four-button joystick has them: south, east, west,
    // north first.
    let order = [
        rc_platform::pad::SOUTH,
        rc_platform::pad::EAST,
        rc_platform::pad::WEST,
        rc_platform::pad::NORTH,
        rc_platform::pad::LEFT_SHOULDER,
        rc_platform::pad::RIGHT_SHOULDER,
        rc_platform::pad::BACK,
        rc_platform::pad::START,
    ];
    let mut b = 0;
    for (k, bit) in order.iter().enumerate() {
        if buttons & bit != 0 {
            b |= 1 << k;
        }
    }
    (axis(x), axis(y), b)
}

/// `joyGetPos(id, info)`: a JOYINFO (x, y, z, buttons).
fn joyGetPos(c: &mut Cpu) {
    let m = c.mem();
    let (id, info) = (c.arg(0), c.arg(1));
    if !plugged(id) {
        return ret_stdcall(c, JOYERR_UNPLUGGED, 2);
    }
    let (x, y, b) = joy_state();
    m.st32(info, x);
    m.st32(info + 4, y);
    m.st32(info + 8, 32767);
    m.st32(info + 12, b);
    ret_stdcall(c, JOYERR_NOERROR, 2);
}

/// `joySetCapture(window, id, period, changed)`: the game polls with `joyGetPos`; the capture's
/// messages (`MM_JOY1MOVE`, …) are not sent **(open: whether it needs them)**.
fn joySetCapture(c: &mut Cpu) {
    let id = c.arg(1);
    let r = if plugged(id) {
        JOYERR_NOERROR
    } else {
        JOYERR_UNPLUGGED
    };
    ret_stdcall(c, r, 4);
}

fn joyReleaseCapture(c: &mut Cpu) {
    ret_stdcall(c, JOYERR_NOERROR, 1);
}

// --- MCI ----------------------------------------------------------------------------------------

const MCIERR_UNRECOGNIZED_COMMAND: u32 = 261;
const MCIERR_FILE_NOT_FOUND: u32 = 275;
const MCIERR_INVALID_DEVICE_NAME: u32 = 263;

/// An opened MIDI piece: its file (a guest path) and whether it plays.
#[derive(Debug, Clone)]
pub struct Piece {
    pub path: String,
    pub playing: bool,
    /// The window to notify when it ends (`play … notify`).
    pub notify: u32,
    /// The MCI device id (`MM_MCINOTIFY`'s `lParam`).
    pub device: u32,
}

static PIECES: Mutex<BTreeMap<String, Piece>> = Mutex::new(BTreeMap::new());
static NEXT_DEVICE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);

/// The piece of MCI device `device` ended (`music`).
pub fn piece_ended(device: u32) {
    for p in PIECES.lock().expect("mci").values_mut() {
        if p.device == device {
            p.playing = false;
        }
    }
}

/// The file of a piece (a guest path), read through the VFS.
fn read_piece(path: &str) -> Option<Vec<u8>> {
    let host = rc_runtime::vfs::host_path(&rc_runtime::vfs::absolute(path))?;
    rc_runtime::host::read(&host).ok()
}

/// The piece that plays, if any: (alias, piece).
pub fn playing() -> Option<(String, Piece)> {
    PIECES
        .lock()
        .expect("mci")
        .iter()
        .find(|(_, p)| p.playing)
        .map(|(a, p)| (a.clone(), p.clone()))
}

/// The words of an MCI command; a quoted word keeps its spaces (`sequencer!"C:\x y.mid"`).
fn words(cmd: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut any = false;
    for ch in cmd.chars() {
        match ch {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            c if c.is_whitespace() && !quoted => {
                if any {
                    out.push(std::mem::take(&mut cur));
                    any = false;
                }
            }
            c => {
                cur.push(c);
                any = true;
            }
        }
    }
    if any {
        out.push(cur);
    }
    out
}

/// Carry out one MCI command string; the MCI error code (0: done).
pub fn mci(cmd: &str, hwnd: u32) -> u32 {
    let w = words(cmd);
    let Some(verb) = w.first().map(|v| v.to_ascii_lowercase()) else {
        return MCIERR_UNRECOGNIZED_COMMAND;
    };
    let mut pieces = PIECES.lock().expect("mci");
    match verb.as_str() {
        "open" => {
            let Some(dev) = w.get(1) else {
                return MCIERR_UNRECOGNIZED_COMMAND;
            };
            // `sequencer!file` or a file on its own.
            let path = dev.split_once('!').map_or(dev.as_str(), |(_, f)| f);
            let alias = w
                .iter()
                .position(|x| x.eq_ignore_ascii_case("alias"))
                .and_then(|i| w.get(i + 1))
                .cloned()
                .unwrap_or_else(|| path.to_string());
            if rc_runtime::vfs::host_path(&rc_runtime::vfs::absolute(path))
                .is_none_or(|p| !rc_runtime::host::metadata(&p).is_some_and(|m| !m.is_dir))
            {
                return MCIERR_FILE_NOT_FOUND;
            }
            let device = NEXT_DEVICE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            pieces.insert(
                alias.to_ascii_lowercase(),
                Piece {
                    path: path.to_string(),
                    playing: false,
                    notify: 0,
                    device,
                },
            );
            0
        }
        "play" | "stop" | "close" | "pause" | "resume" | "seek" => {
            let Some(alias) = w.get(1).map(|a| a.to_ascii_lowercase()) else {
                return MCIERR_UNRECOGNIZED_COMMAND;
            };
            if verb == "close" {
                if alias == "all" {
                    pieces.clear();
                    crate::music::stop(None);
                    return 0;
                }
                return match pieces.remove(&alias) {
                    Some(p) => {
                        crate::music::stop(Some(p.device));
                        0
                    }
                    None => MCIERR_INVALID_DEVICE_NAME,
                };
            }
            let Some(p) = pieces.get_mut(&alias) else {
                return MCIERR_INVALID_DEVICE_NAME;
            };
            match verb.as_str() {
                "play" | "resume" => {
                    p.notify = if w.iter().any(|x| x.eq_ignore_ascii_case("notify")) {
                        hwnd
                    } else {
                        0
                    };
                    let (path, device, notify) = (p.path.clone(), p.device, p.notify);
                    drop(pieces);
                    // One piece at a time, as one MIDI synthesizer plays.
                    let started =
                        read_piece(&path).is_some_and(|d| crate::music::play(&d, device, notify));
                    let mut pieces = PIECES.lock().expect("mci");
                    for q in pieces.values_mut() {
                        q.playing = started && q.device == device;
                    }
                }
                _ => {
                    p.playing = false;
                    let device = p.device;
                    drop(pieces);
                    crate::music::stop(Some(device));
                }
            }
            0
        }
        _ => MCIERR_UNRECOGNIZED_COMMAND,
    }
}

/// `mciSendStringA(command, result, size, callback window)`.
fn mciSendStringA(c: &mut Cpu) {
    let m = c.mem();
    let (cmd, ret, size, hwnd) = (c.arg(0), c.arg(1), c.arg(2), c.arg(3));
    let cmd = crate::codepage::decode(&m.cstr(cmd, 1024));
    let r = mci(&cmd, hwnd);
    if rc_runtime::host::env("RC_TRACE").is_some_and(|v| v.contains("mci")) {
        rc_runtime::log!("[winmm] mci \"{cmd}\" → {r}");
    }
    if ret != 0 && size > 0 {
        m.st8(ret, 0);
    }
    ret_stdcall(c, r, 4);
}

/// `mciGetErrorStringA(error, buffer, size)`.
fn mciGetErrorStringA(c: &mut Cpu) {
    let m = c.mem();
    let (err, buf, size) = (c.arg(0), c.arg(1), c.arg(2));
    let text = match err {
        MCIERR_FILE_NOT_FOUND => "The specified file cannot be found.",
        MCIERR_INVALID_DEVICE_NAME => "The specified device is not open.",
        MCIERR_UNRECOGNIZED_COMMAND => "The specified command is not recognized.",
        _ => "MCI error.",
    };
    if buf != 0 && size > 0 {
        let n = (text.len() as u32).min(size - 1);
        m.write(buf, &text.as_bytes()[..n as usize]);
        m.st8(buf + n, 0);
    }
    ret_stdcall(c, 1, 3);
}

pub fn register() {
    imports::register(
        "winmm.dll",
        &[
            (
                "joyGetDevCapsA",
                joyGetDevCapsA as rc_runtime::dispatch::GuestFn,
            ),
            ("joyGetPos", joyGetPos),
            ("joySetCapture", joySetCapture),
            ("joyReleaseCapture", joyReleaseCapture),
            ("mciSendStringA", mciSendStringA),
            ("mciGetErrorStringA", mciGetErrorStringA),
        ],
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mci_words_keep_quoted_paths() {
        assert_eq!(
            words("open sequencer!\"C:\\ASTERIX\\TITLE.mid\" alias 3 wait"),
            [
                "open",
                "sequencer!C:\\ASTERIX\\TITLE.mid",
                "alias",
                "3",
                "wait"
            ]
        );
        assert_eq!(
            words("  play 3 from 0 notify "),
            ["play", "3", "from", "0", "notify"]
        );
    }

    #[test]
    fn mci_commands_on_unknown_aliases_fail() {
        assert_eq!(mci("play 99 from 0 notify", 1), MCIERR_INVALID_DEVICE_NAME);
        assert_eq!(mci("close 99", 1), MCIERR_INVALID_DEVICE_NAME);
        assert_eq!(mci("frobnicate", 1), MCIERR_UNRECOGNIZED_COMMAND);
    }
}
