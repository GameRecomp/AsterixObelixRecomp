// SPDX-License-Identifier: MIT
//! High-level emulation of everything Astérix & Obélix imports, one module per DLL.
//!
//! | Module      | Backed by                         | Imported by |
//! |-------------|-----------------------------------|-------------|
//! | `kernel32`  | runtime (files, heap, threads)    | game |
//! | `user32`    | platform window and input         | game |
//! | `advapi32`  | the registry in a file of the user directory | game |
//! | `winmm`     | platform gamepads (joystick), MCI (music, M6) | game |
//! | `small`: gdi32, ole32, comctl32, `timeGetTime` | runtime, platform | game |
//! | `ddraw`     | guest memory, frames to the platform (SDL3) | game |
//! | `dsound`    | platform audio                    | game |
//!
//! Every HLE function has the signature of lifted code, `fn(&mut Cpu)`, reads its arguments
//! from the guest stack and pops them (`stdcall`). See docs/ARCHITECTURE.md.

pub mod advapi32;
pub mod codepage;
pub mod com;
pub mod ddraw;
pub mod dsound;
pub mod kernel32;
pub mod mixer;
pub mod music;
pub mod profile;
pub mod sf2;
pub mod small;
pub mod user32;
pub mod winmm;

pub use rc_platform as platform;
pub use rc_runtime as runtime;

use rc_runtime::cpu::Cpu;
use std::sync::Mutex;

/// The game's window (`user32` hands out this handle).
pub(crate) const HWND: u32 = 0x10010;

/// The gamepads as one joystick (`joyGetPos`): buttons held and the direction.
static PAD: Mutex<(u16, i16, i16)> = Mutex::new((0, 0, 0));

/// The joystick's state: buttons ([`rc_platform::pad`]'s bits), x and y (-32768 to 32767).
pub fn pad_state() -> (u16, i16, i16) {
    *PAD.lock().expect("pad")
}

fn key_message(scan: u8, vk: u32, down: bool, repeat: bool) {
    rc_platform::controls::key(scan, down);
    let lp = (u32::from(scan) << 16)
        | 1
        | if down {
            if repeat {
                0x4000_0000
            } else {
                0
            }
        } else {
            0xc000_0000
        };
    user32::post_input(user32::Msg {
        hwnd: HWND,
        msg: if down {
            user32::WM_KEYDOWN
        } else {
            user32::WM_KEYUP
        },
        wparam: vk,
        lparam: lp,
    });
}

fn on_input(i: rc_platform::Input) {
    use rc_platform::Input;
    match i {
        Input::Key {
            scan,
            vk,
            down,
            repeat,
        } => key_message(scan, vk, down, repeat),
        Input::MouseMotion { .. } | Input::Wheel { .. } => {}
        Input::MouseButton { button, down } => {
            let msg = match (button, down) {
                (0, true) => user32::WM_LBUTTONDOWN,
                (0, false) => user32::WM_LBUTTONUP,
                (1, true) => user32::WM_RBUTTONDOWN,
                (1, false) => user32::WM_RBUTTONUP,
                _ => return,
            };
            let (x, y) = user32::cursor();
            user32::post_input(user32::Msg {
                hwnd: HWND,
                msg,
                wparam: u32::from(down),
                lparam: ((y as u32) << 16) | (x as u32 & 0xffff),
            });
        }
        Input::Cursor { x, y } => user32::post_input(user32::Msg {
            hwnd: HWND,
            msg: user32::WM_MOUSEMOVE,
            wparam: 0,
            lparam: ((y as u32) << 16) | (x as u32 & 0xffff),
        }),
        Input::Pad { buttons, x, y } => {
            rc_platform::controls::pad(buttons);
            // A gamepad in use (a button, the stick well off its centre): the rumble is its.
            if buttons != 0 || x.unsigned_abs() > 16_000 || y.unsigned_abs() > 16_000 {
                rc_platform::rumble::set_by_touch(false);
            }
            let before = std::mem::replace(&mut *PAD.lock().expect("pad"), (buttons, x, y)).0;
            // Start as the key the game wants for it (rc_platform::pad::set_start_key).
            // The key is the one pressed when Start went down, let go when it goes up (the game
            // may want another key meanwhile).
            static HELD: Mutex<Option<(u8, u32)>> = Mutex::new(None);
            let start = rc_platform::pad::START;
            if (before ^ buttons) & start != 0 {
                let mut held = HELD.lock().expect("start");
                if buttons & start != 0 {
                    *held = rc_platform::pad::start_key();
                    if let Some((scan, vk)) = *held {
                        key_message(scan, vk, true, false);
                    }
                } else if let Some((scan, vk)) = held.take() {
                    key_message(scan, vk, false, false);
                }
            }
        }
    }
}

pub fn register_all() {
    rc_platform::set_input_sink(on_input);
    // A gamepad for scripted runs (`RC_INPUT`'s `pad-…`): there is none without a window.
    if rc_runtime::host::env("RC_PAD").is_some_and(|v| v == "1") {
        rc_platform::pad::set_connected(true);
    }
    rc_platform::audio::set_mixer(mixer::mix);
    kernel32::register();
    user32::register();
    small::register();
    advapi32::register();
    winmm::register();
    ddraw::register();
    dsound::register();
    rc_runtime::dispatch::set_import_resolver(rc_runtime::imports::resolve);
}

/// The base of a lifted DLL the process mapped.
pub(crate) fn lifted_module_base(name: &str) -> Option<u32> {
    rc_runtime::process::module_base(name)
}

/// An export of a lifted DLL, by its module handle (its base).
pub(crate) fn lifted_export(base: u32, name: &str) -> Option<u32> {
    rc_runtime::process::module_export(base, name)
}

/// After each frame the game shows (`Flip`): the virtual clock moves on a frame, a scripted run
/// ends after `RC_FRAMES` frames, and the other guest threads get their turn.
/// Time spent in HLE work of a frame worth measuring (`RC_TRACE=fps`), in nanoseconds.
pub(crate) static RASTER_NS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn fps_trace(n: u64) {
    use std::sync::atomic::Ordering;
    use std::sync::Mutex;
    static LAST: Mutex<Option<rc_runtime::host::Stamp>> = Mutex::new(None);
    if !n.is_multiple_of(100)
        || !rc_runtime::host::env("RC_TRACE").is_some_and(|v| v.contains("fps"))
    {
        return;
    }
    let mut last = LAST.lock().expect("fps");
    if let Some(t) = *last {
        let secs = t.elapsed_secs();
        let raster = RASTER_NS.swap(0, Ordering::Relaxed) as f64 / 1e9;
        rc_runtime::log!(
            "[fps] frame {n}: {:.1} frames/s, time outside the game {:.0} %",
            100.0 / secs,
            100.0 * raster / secs
        );
    }
    *last = Some(rc_runtime::host::Stamp::now());
}

/// The frame rate for `rc_platform::fps`: frames shown over about half a second.
fn measure_fps() {
    use std::sync::Mutex;
    static SINCE: Mutex<Option<(rc_runtime::host::Stamp, u32)>> = Mutex::new(None);
    let mut s = SINCE.lock().expect("fps");
    match s.as_mut() {
        Some((t, frames)) => {
            *frames += 1;
            let secs = t.elapsed_secs();
            if secs >= 0.5 {
                rc_platform::fps::set((f64::from(*frames) / secs) as f32);
                *s = Some((rc_runtime::host::Stamp::now(), 0));
            }
        }
        None => *s = Some((rc_runtime::host::Stamp::now(), 0)),
    }
}

pub(crate) fn frame_done(c: &mut Cpu) {
    // The app in the background: the game waits here, its time held where it was.
    let ms = rc_runtime::clock::ticks_ms();
    if rc_platform::suspend::wait() {
        rc_runtime::clock::set_ms(ms);
    }
    // Fast forward: guest time runs faster (and the frames are not held to the limit).
    rc_runtime::clock::set_speed(if rc_platform::controls::fast_forward() {
        rc_platform::controls::FAST_FORWARD_SPEED
    } else {
        1
    });
    if rc_runtime::clock::is_virtual() {
        // `RC_FRAME_MS`: the guest time a frame takes (16; more plays a slow device's frames).
        static STEP: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
        let step = *STEP.get_or_init(|| {
            rc_runtime::host::env("RC_FRAME_MS")
                .and_then(|v| v.parse().ok())
                .unwrap_or(16)
        });
        rc_runtime::clock::advance_ms(step);
    }
    audio_dump();
    music::poll_clock();
    let n = rc_platform::frame_number();
    measure_fps();
    fps_trace(n);
    profile::frame_end(n);
    scripted_input(n);
    if let Some(limit) = rc_runtime::host::env("RC_FRAMES").and_then(|v| v.parse::<u64>().ok()) {
        if n >= limit {
            rc_runtime::log!("[hle] {n} frames shown: the scripted run ends");
            rc_runtime::host::exit(0);
        }
    }
    profile::time(profile::Section::Yield, rc_runtime::host::frame_yield);
    yield_point(c);
}

/// `RC_AUDIO_DUMP=file.wav` (headless runs): the mixer pulled by the clock at each frame, its
/// output written as a 16-bit stereo WAV file (the sizes in the header kept current), so the
/// sound and the music can be checked without an audio device.
fn audio_dump() {
    use std::io::{Seek, SeekFrom, Write};
    use std::sync::Mutex;
    struct Dump {
        file: std::fs::File,
        since: rc_runtime::host::Stamp,
        frames: u64,
    }
    static DUMP: Mutex<Option<Dump>> = Mutex::new(None);
    let Some(path) = rc_runtime::host::env("RC_AUDIO_DUMP") else {
        return;
    };
    let mut g = DUMP.lock().expect("dump");
    if g.is_none() {
        let Ok(mut file) = std::fs::File::create(&path) else {
            return;
        };
        let rate = rc_platform::audio::RATE;
        let mut h = Vec::new();
        h.extend_from_slice(b"RIFF\0\0\0\0WAVEfmt ");
        for v in [16u32, 0x0002_0001, rate, rate * 4, 0x0010_0004] {
            h.extend_from_slice(&v.to_le_bytes());
        }
        h.extend_from_slice(b"data\0\0\0\0");
        let _ = file.write_all(&h);
        *g = Some(Dump {
            file,
            since: rc_runtime::host::Stamp::now(),
            frames: 0,
        });
        return;
    }
    let d = g.as_mut().expect("dump");
    let due = (d.since.elapsed_secs() * f64::from(rc_platform::audio::RATE)) as u64;
    let n = due
        .saturating_sub(d.frames)
        .min(u64::from(rc_platform::audio::RATE)) as usize;
    if n == 0 {
        return;
    }
    let mut buf = vec![0.0f32; 2 * n];
    mixer::mix(&mut buf);
    let pcm: Vec<u8> = buf
        .iter()
        .flat_map(|v| ((v.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes())
        .collect();
    let _ = d.file.write_all(&pcm);
    d.frames += n as u64;
    let bytes = (d.frames * 4) as u32;
    let _ = d.file.seek(SeekFrom::Start(4));
    let _ = d.file.write_all(&(36 + bytes).to_le_bytes());
    let _ = d.file.seek(SeekFrom::Start(40));
    let _ = d.file.write_all(&bytes.to_le_bytes());
    let _ = d.file.seek(SeekFrom::End(0));
}

/// `RC_INPUT="150:esc 400:enter 450-500:right 520:click@320,240 600:pad-south"`: at the given
/// frames, a key pressed for two frames (`a-b:key` held between, `a-b:key+` with the system's
/// repeats), the left button clicked at a position of the game's screen, or a button of the
/// gamepad (`pad-south` … `pad-start`, a direction `pad-left` …) held for four frames;
/// `fullscreen` switches the window (F11); `a-b:ff` and `a-b:rewind` hold fast forward and
/// rewind from frame `a` to `b`; `a-b:finger@x,y` a finger on the on-screen controls at (x, y)
/// of the screen they are laid out on (640 × 400 without a window) from `a` to `b`.
fn scripted_input(frame: u64) {
    static RELEASE: Mutex<Vec<(u64, u8, u32)>> = Mutex::new(Vec::new());
    static PAD_RELEASE: Mutex<Option<u64>> = Mutex::new(None);
    let Some(script) = rc_runtime::host::env("RC_INPUT") else {
        return;
    };
    {
        let mut p = PAD_RELEASE.lock().expect("input");
        if p.is_some_and(|f| f <= frame) {
            *p = None;
            on_input(rc_platform::Input::Pad {
                buttons: 0,
                x: 0,
                y: 0,
            });
        }
    }
    let mut rel = RELEASE.lock().expect("input");
    rel.retain(|&(f, scan, vk)| {
        if f > frame {
            return true;
        }
        if scan == 0 {
            on_input(rc_platform::Input::MouseButton {
                button: 0,
                down: false,
            });
        } else {
            key_message(scan, vk, false, false);
        }
        false
    });
    // The script's items with their frames (a range `a-b`, or one frame), parsed once: a long
    // soak's script has thousands of items.
    static ITEMS: std::sync::OnceLock<Vec<(u64, u64, String)>> = std::sync::OnceLock::new();
    let items = ITEMS.get_or_init(|| {
        script
            .split_whitespace()
            .filter_map(|item| {
                let (f, _) = item.split_once(':')?;
                let (a, b) = match f.split_once('-') {
                    Some((a, b)) => (a.parse().ok()?, b.parse().ok()?),
                    None => {
                        let a = f.parse().ok()?;
                        (a, a)
                    }
                };
                Some((a, b, item.to_string()))
            })
            .collect()
    });
    for item in items
        .iter()
        .filter(|(a, b, _)| (*a..=*b).contains(&frame))
        .map(|x| x.2.as_str())
    {
        let Some((f, what)) = item.split_once(':') else {
            continue;
        };
        if let Some((a, b)) = f.split_once('-') {
            let (a, b) = (a.parse::<u64>().unwrap_or(0), b.parse::<u64>().unwrap_or(0));
            let (what, repeats) = match what.strip_suffix('+') {
                Some(w) => (w, true),
                None => (what, false),
            };
            if let Some(pos) = what.strip_prefix("finger@") {
                let (x, y) = pos.split_once(',').unwrap_or(("0", "0"));
                let (x, y): (f32, f32) = (x.parse().unwrap_or(0.0), y.parse().unwrap_or(0.0));
                // One finger per position in the script.
                let id = 1000 + u64::from(x.to_bits() ^ y.to_bits().rotate_left(16));
                if frame == a {
                    rc_platform::touch::finger(id, 0, x, y);
                } else if frame == b {
                    rc_platform::touch::finger(id, 2, x, y);
                }
                continue;
            }
            match what {
                "ff" => {
                    let c = rc_platform::controls::SCRIPT;
                    rc_platform::controls::hold_fast_forward(c, frame < b);
                    continue;
                }
                "rewind" => {
                    let c = rc_platform::controls::SCRIPT;
                    rc_platform::controls::hold_rewind(c, frame < b);
                    continue;
                }
                _ => {}
            }
            let Some((scan, vk)) = scripted_key(what) else {
                continue;
            };
            if frame == a || frame == b {
                key_message(scan, vk, frame == a, false);
            } else if repeats && (a..b).contains(&frame) {
                key_message(scan, vk, true, true);
            }
            continue;
        }
        if f.parse::<u64>().ok() != Some(frame) {
            continue;
        }
        if let Some(b) = what.strip_prefix("pad-") {
            use rc_platform::pad;
            let (buttons, x, y) = match b {
                "south" => (pad::SOUTH, 0, 0),
                "east" => (pad::EAST, 0, 0),
                "west" => (pad::WEST, 0, 0),
                "north" => (pad::NORTH, 0, 0),
                "back" => (pad::BACK, 0, 0),
                "start" => (pad::START, 0, 0),
                "left" => (0, -32768, 0),
                "right" => (0, 32767, 0),
                "up" => (0, 0, -32768),
                "down" => (0, 0, 32767),
                _ => continue,
            };
            on_input(rc_platform::Input::Pad { buttons, x, y });
            *PAD_RELEASE.lock().expect("input") = Some(frame + 4);
            continue;
        }
        if what == "fullscreen" {
            rc_platform::render::toggle_fullscreen();
            continue;
        }
        if let Some(pos) = what.strip_prefix("click@") {
            let (x, y) = pos.split_once(',').unwrap_or(("0", "0"));
            let (x, y): (i32, i32) = (x.parse().unwrap_or(0), y.parse().unwrap_or(0));
            on_input(rc_platform::Input::Cursor { x, y });
            on_input(rc_platform::Input::MouseButton {
                button: 0,
                down: true,
            });
            rel.push((frame + 2, 0, 0));
            continue;
        }
        let Some((scan, vk)) = scripted_key(what) else {
            continue;
        };
        key_message(scan, vk, true, false);
        rel.push((frame + 2, scan, vk));
    }
}

/// A scripted key's scan code (set 1) and virtual key.
fn scripted_key(what: &str) -> Option<(u8, u32)> {
    // A letter or a digit on its own: its scan code (set 1) and virtual key.
    const LETTERS: &[u8; 26] = b"\x1e\x30\x2e\x20\x12\x21\x22\x23\x17\x24\x25\x26\x32\x31\x18\x19\x10\x13\x1f\x14\x16\x2f\x11\x2d\x15\x2c";
    if let [c] = what.as_bytes() {
        return match c {
            b'a'..=b'z' => Some((
                LETTERS[usize::from(c - b'a')],
                u32::from(c.to_ascii_uppercase()),
            )),
            b'1'..=b'9' => Some((c - b'1' + 2, u32::from(*c))),
            b'0' => Some((0x0b, 0x30)),
            _ => None,
        };
    }
    Some(match what {
        "esc" => (0x01, 0x1b),
        "enter" => (0x1c, 0x0d),
        "space" => (0x39, 0x20),
        "ctrl" => (0x1d, 0x11),
        "up" => (0x48, 0x26),
        "down" => (0x50, 0x28),
        "left" => (0x4b, 0x25),
        "right" => (0x4d, 0x27),
        "tab" => (0x0f, 0x09),
        "backspace" => (0x0e, 0x08),
        "f11" => (0x57, 0x7a),
        "f12" => (0x58, 0x7b),
        "alt" => (0x38, 0x12),
        "f1" => (0x3b, 0x70),
        "f2" => (0x3c, 0x71),
        "f3" => (0x3d, 0x72),
        "f4" => (0x3e, 0x73),
        _ => return None,
    })
}

/// Where a guest thread may give way to another (`Sleep`, waits, the message loop).
pub(crate) fn yield_point(c: &mut Cpu) {
    let _ = c;
    profile::time(profile::Section::Yield, rc_runtime::threads::yield_now);
}
