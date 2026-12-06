// SPDX-License-Identifier: MIT
//! The developer's tools (the setting `developer`): what the OPTIONS page adds (`patches`): a
//! level to go to, the lives, and the game's debug switches (immortality, move with Tab, show
//! collision, show enemy types, automatic bonus level), translated.
//!
//! The game has a debug menu of its own, shared with the DOS version: F1 in a level, once it is
//! unlocked, shows LEVEL (the level to go to), IMMORTALITY, MOVE WITH TAB, SHOW COLLISION, SHOW
//! ENEMY TYPES and AUTO BONUS LEVEL, in English only. It is not shown here (F1 does nothing):
//! its switches are read where they act, not by the menu, and are all on the OPTIONS page. It
//! is unlocked by typing a code while the publisher's and the developer's logos are shown
//! (`CHEAT`), which then sounds the PC speaker through its ports: the original program would
//! fail there under Windows NT, and so would the recompiled one. The code's check is done here
//! instead, the same way but without the speaker.
//!
//! A level is gone to as the debug menu does: the next level set, the level's end asked for (the
//! game then loads it as after a level, without its score and password screens). The levels
//! are the game's 21 (0 to 20: the village to the bullfight); its names are the game's, in its
//! language. Addresses are of the one supported executable; docs/RESEARCH.md ("The debug menu
//! and the passwords").

use rc_runtime::cpu::EAX;
use rc_runtime::dispatch::{call_guest, hook};
use rc_runtime::imports::ret_stdcall;
use rc_runtime::mem::Mem;
use rc_runtime::Cpu;
use std::sync::atomic::{AtomicBool, Ordering};

/// The cheat codes' check, called each frame of the logos.
const CHEAT: u32 = 0x0040_fc0e;
/// The keys' states, by scan code (128 bytes, non-zero while held).
const KEYS: u32 = 0x0042_ab96;
/// The codes: scan codes, `0xff` after the debug menu's, `0xfe` after the second one's; and
/// how far the code typed so far matches.
const CODES: u32 = 0x0043_2130;
const TYPED: u32 = 0x0043_212c;
/// The second code's reward: a hidden screen of the game's.
const SECRET: u32 = 0x0041_1778;
/// The debug menu's switches (4 bytes each): unlocked, immortality, move with Tab, show
/// collision, show enemy types, automatic bonus level.
const DEBUG: u32 = 0x0043_20fe;
pub const IMMORTAL: u32 = DEBUG + 4;
/// The debug menu's other switches: move with Tab, show collision, show enemy types, automatic
/// bonus level (on the OPTIONS page, as immortality).
pub const SWITCHES: [u32; 4] = [DEBUG + 8, DEBUG + 12, DEBUG + 16, DEBUG + 20];
/// The debug menu (F1 in a level, once unlocked): not shown, its switches are the OPTIONS
/// page's.
const DEBUG_MENU: u32 = 0x0040_f8fa;
/// The level being played (0 to 20, the bonus levels above), the next one and the one before.
pub const LEVEL: u32 = 0x0042_c770;
const NEXT_LEVEL: u32 = 0x0042_c77c;
const PREVIOUS_LEVEL: u32 = 0x0042_c778;
/// How the level ends (2: as the debug menu goes to another) and the steps left until it does.
const ENDING: u32 = 0x0044_3a10;
const ENDING_DETAIL: u32 = 0x0044_3a14;
const END_IN: u32 = 0x0043_1c50;
/// The level names: a table per language of 21 pointers to texts in the game's font.
const LEVEL_NAMES: u32 = 0x0043_22d0;
pub const LEVELS: u32 = 21;
/// The two players: their records (`-1` at the start when not playing), the lives in each.
pub const PLAYERS: [u32; 2] = [0x0043_30ac, 0x0043_3160];
pub const LIVES: u32 = 0x54;
/// The player's energy (the bar in the status bar, 8 a segment) and score.
pub const ENERGY: u32 = 0x58;

static ENABLED: AtomicBool = AtomicBool::new(false);

/// The setting `developer`.
pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// What a key pressed alone does to the code typed so far (`at`, an index into `codes`):
/// the new index, and what it unlocked (`0xff` the debug menu, `0xfe` the hidden screen).
fn typed(codes: &[u8], at: usize, key: u8) -> (usize, Option<u8>) {
    if codes.get(at) != Some(&key) {
        return (0, None);
    }
    let at = at + 1;
    match codes.get(at) {
        Some(0xff) => (at + 1, Some(0xff)),
        Some(0xfe) => (at, Some(0xfe)),
        _ => (at, None),
    }
}

/// The cheat codes' check: a key held alone (taken, as the game does) goes on with the code;
/// a code complete unlocks the debug menu or shows the hidden screen.
fn cheat(c: &mut Cpu) {
    let m = c.mem();
    let mut keys = [0u8; 128];
    m.read(KEYS, &mut keys);
    let held: Vec<usize> = (0..128).filter(|&k| keys[k] != 0).collect();
    if let [key] = held[..] {
        m.st8(KEYS + key as u32, 0);
        let mut codes = [0u8; 32];
        m.read(CODES, &mut codes);
        let (at, done) = typed(&codes, m.ld32(TYPED) as usize, key as u8);
        m.st32(TYPED, at as u32);
        match done {
            Some(0xff) => m.st32(DEBUG, 1),
            Some(0xfe) => {
                call_guest(c, SECRET, &[]);
            }
            _ => {}
        }
    }
    let eax = c.r[EAX];
    ret_stdcall(c, eax, 0);
}

/// Once a frame in a level: the debug menu unlocked while the setting is on.
pub fn each_frame(m: Mem) {
    if enabled() {
        m.st32(DEBUG, 1);
    }
}

/// The level `n`'s name in the game's language (font codes), at guest address.
pub fn level_name(m: Mem, language: u32, n: u32) -> u32 {
    let table = m.ld32(LEVEL_NAMES + 4 * language.min(5));
    m.ld32(table + 4 * n.min(LEVELS - 1))
}

/// Go to level `n`, as the debug menu does: the game ends this level and loads that one.
pub fn go_to(m: Mem, n: u32) {
    m.st32(NEXT_LEVEL, n.min(LEVELS - 1));
    m.st32(PREVIOUS_LEVEL, u32::MAX);
    m.st32(ENDING, 2);
    m.st32(ENDING_DETAIL, 0);
    m.st32(END_IN, 1);
}

/// The lives of the first player playing.
pub fn lives(m: Mem) -> u32 {
    PLAYERS
        .iter()
        .find(|&&p| m.ld32(p) != u32::MAX)
        .map_or(0, |&p| m.ld32(p + LIVES))
}

/// Set the lives of the players playing.
pub fn set_lives(m: Mem, n: u32) {
    for p in PLAYERS {
        if m.ld32(p) != u32::MAX {
            m.st32(p + LIVES, n);
        }
    }
}

/// The debug menu: not shown (its switches are the OPTIONS page's).
fn debug_menu(c: &mut Cpu) {
    let eax = c.r[EAX];
    ret_stdcall(c, eax, 0);
}

pub fn register() {
    hook(DEBUG_MENU, debug_menu);
    hook(CHEAT, cheat);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_codes_are_typed_key_by_key() {
        // K E V D O S (scan codes), then the debug menu; R U L E S O K, then the hidden screen.
        let codes = [
            0x25, 0x12, 0x2f, 0x20, 0x18, 0x1f, 0xff, 0x13, 0x16, 0x26, 0x12, 0x1f, 0x18, 0x25,
            0xfe,
        ];
        let mut at = 0;
        for k in &codes[..5] {
            at = typed(&codes, at, *k).0;
        }
        assert_eq!(typed(&codes, at, 0x1f), (7, Some(0xff)));
        // A wrong key starts again.
        assert_eq!(typed(&codes, 3, 0x30), (0, None));
        let mut at = 7;
        for k in &codes[7..13] {
            at = typed(&codes, at, *k).0;
        }
        assert_eq!(typed(&codes, at, 0x25), (14, Some(0xfe)));
    }
}
