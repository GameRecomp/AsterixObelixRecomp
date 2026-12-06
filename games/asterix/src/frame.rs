// SPDX-License-Identifier: MIT
//! Once a frame of a level, before it is shown: rewind's states, the rumble and the developer's
//! switches.
//!
//! A level's loop ends each frame with the scene drawn, the game's debug menu checked and the
//! frame shown (`SHOW`, called from there with [`LEVEL_LOOP`] as its return address); the loop
//! is always reached through the same calls, so the state there can be kept and put back
//! (`rc_runtime::rewind`). Rewinding puts the state one frame back and shows that frame (its
//! sides in a wide view drawn from it); when let go, the game goes on from there, its time set
//! back with it. The states are of the level being played: another level (or leaving it)
//! starts them again.
//!
//! The rumble follows the players' records: a gamepad rumbles when a player's energy goes down
//! (hit) and harder when a life is lost. Addresses are of the one supported executable;
//! docs/RESEARCH.md ("The level's loop").

use crate::developer::{ENERGY, LEVEL, LIVES, PLAYERS};
use rc_runtime::cpu::ESP;
use rc_runtime::dispatch::{call_guest, call_original, hook};
use rc_runtime::mem::Mem;
use rc_runtime::rewind::History;
use rc_runtime::Cpu;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

/// Shows a frame (the game's buffer to DirectDraw, then the step timer's wait).
const SHOW: u32 = 0x0040_906a;
/// Where the level's loop goes on after showing its frame.
const LEVEL_LOOP: u32 = 0x0040_e801;
/// Draws the level's picture into the game's buffer (its address, pitch and height).
const DRAW_SCENE: u32 = 0x0040_d136;
const BUFFER: u32 = 0x0042_ab14;
const PITCH: u32 = 0x0042_ab18;
const BUFFER_HEIGHT: u32 = 0x0042_ab1c;
/// The game's data segment and its zero-filled data, and the main thread's stack: with the
/// heaps, what a state keeps.
const DATA: (u32, u32) = (0x0042_7000, 0x0044_b200);

/// The game's key table (a byte per scan code, 1 while held) and the last key after it.
const KEYS: (u32, u32) = (0x0042_ab96, 0x81);
/// The bytes rewind's states may take: about 2 KiB a frame in a level, so some minutes.
const BUDGET: usize = 64 << 20;

struct Rewind {
    history: History,
    /// The level the states are of.
    level: u32,
    /// Going back now (the effects' volume is down meanwhile).
    active: bool,
}

static REWIND: Mutex<Option<Rewind>> = Mutex::new(None);

/// The players' energy and lives at the last frame, for the rumble.
static LAST: Mutex<Option<[(u32, u32); 2]>> = Mutex::new(None);

fn players(m: Mem) -> [(u32, u32); 2] {
    PLAYERS.map(|p| {
        if m.ld32(p) == u32::MAX {
            (0, 0)
        } else {
            (m.ld32(p + ENERGY), m.ld32(p + LIVES))
        }
    })
}

/// What the players' records tell the gamepad: a life lost rumbles hard, a hit softly.
fn rumble_for(before: [(u32, u32); 2], now: [(u32, u32); 2]) -> Option<(u32, u32)> {
    let lost = |f: fn(&(u32, u32)) -> u32| before.iter().zip(&now).any(|(b, n)| f(n) < f(b));
    if lost(|p| p.1) {
        Some((1000, 450))
    } else if lost(|p| p.0) {
        Some((600, 180))
    } else {
        None
    }
}

/// The ranges a state keeps besides the heaps.
fn fixed() -> [(u32, u32); 2] {
    let stack = rc_runtime::process::STACK_LO;
    [
        (DATA.0, DATA.1 - DATA.0),
        (stack, rc_runtime::process::STACK_SIZE),
    ]
}

/// What a state leaves out: the game's buffer and DirectDraw's surfaces (pictures, drawn again
/// from the state).
fn pictures(m: Mem) -> Vec<(u32, u32)> {
    let mut v = rc_hle::ddraw::surface_memory();
    v.push((m.ld32(BUFFER), m.ld32(PITCH) * m.ld32(BUFFER_HEIGHT)));
    // The keys as held now, never put back: a key held a frame before would stay held when
    // rewinding ends (the player running on with no key down); the game goes on with the keys
    // (and the on-screen controls) as they are.
    v.push(KEYS);
    v
}

/// A level's frame, before it is shown.
fn level_frame(c: &mut Cpu) {
    let m = c.mem();
    crate::developer::each_frame(m);
    let level = m.ld32(LEVEL);
    let mut g = REWIND.lock().expect("rewind");
    let r = g.get_or_insert_with(|| Rewind {
        history: History::new(BUDGET, true),
        level,
        active: false,
    });
    if !rc_platform::controls::rewind_enabled() || r.level != level {
        r.history.clear();
        r.level = level;
    }
    let back = rc_platform::controls::rewinding()
        && r.history.esp() == Some(c.r[ESP])
        && !r.history.is_empty();
    if back != r.active {
        r.active = back;
        let volume = if back {
            0.0
        } else {
            crate::settings::current().effects_volume
        };
        rc_hle::mixer::set_effects_volume(volume);
    }
    crate::smooth::set_rewinding(back);
    if back {
        // One frame back (the oldest stays), and that frame drawn and shown.
        r.history.back();
        r.history.restore(c);
        drop(g);
        let regs = c.r;
        call_guest(c, DRAW_SCENE, &[]);
        c.r = regs;
        *LAST.lock().expect("last") = Some(players(c.mem()));
        return;
    }
    if rc_platform::controls::rewind_enabled() {
        r.history.push(c, &fixed(), &pictures(c.mem()), Vec::new());
        // `RC_TRACE=rewind`: how much the states take.
        static PUSHED: AtomicU64 = AtomicU64::new(0);
        let n = PUSHED.fetch_add(1, Ordering::Relaxed) + 1;
        if n.is_multiple_of(600)
            && rc_runtime::host::env("RC_TRACE").is_some_and(|v| v.contains("rewind"))
        {
            rc_runtime::log!(
                "[rewind] {} states, {} KiB",
                r.history.len(),
                r.history.bytes() >> 10
            );
        }
    }
    let now = players(c.mem());
    let mut last = LAST.lock().expect("last");
    if let Some((strength, ms)) = last.and_then(|b| rumble_for(b, now)) {
        rc_platform::rumble::start(strength, ms);
    }
    *last = Some(now);
}

fn show(c: &mut Cpu) {
    let m = c.mem();
    let level = m.ld32(c.r[ESP]) == LEVEL_LOOP;
    // A gamepad's Start: Esc in a level (its pause menu), Enter elsewhere (it skips the intro's
    // screens, chooses a flag, starts from the main menu): Esc there ends the game.
    if level {
        rc_platform::pad::set_start_key(0x01, 0x1b);
    } else {
        rc_platform::pad::set_start_key(0x1c, 0x0d);
    }
    if level {
        level_frame(c);
    } else {
        // Not in a level's loop: the rumble starts afresh in the next level.
        *LAST.lock().expect("last") = None;
    }
    call_original(c, SHOW);
}

pub fn register() {
    hook(SHOW, show);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gamepad_rumbles_for_a_hit_and_a_life() {
        let one = |energy, lives| [(energy, lives), (0, 0)];
        assert_eq!(rumble_for(one(40, 3), one(40, 3)), None);
        assert_eq!(rumble_for(one(40, 3), one(32, 3)), Some((600, 180)));
        assert_eq!(rumble_for(one(8, 3), one(40, 2)), Some((1000, 450)));
        // Energy coming back, a life won: nothing.
        assert_eq!(rumble_for(one(8, 3), one(40, 4)), None);
    }
}
