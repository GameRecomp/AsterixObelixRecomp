// SPDX-License-Identifier: MIT
//! The game's language: asked once, by the game's own flag screen at the first start, and kept
//! in the settings (`language`); later starts go past the flags in that language. The OPTIONS
//! page changes it at any time (`set`): the game reads its language where it shows a text, so
//! it takes effect at once.
//!
//! A scripted run (`RC_INPUT`) always shows the flags (its input is timed to the game's own
//! screens); the choice is kept all the same. Addresses are of the one supported executable; docs/RESEARCH.md
//! ("The language").

use crate::settings;
use rc_runtime::cpu::EAX;
use rc_runtime::dispatch::{call_original, hook};
use rc_runtime::imports::ret_stdcall;
use rc_runtime::mem::Mem;
use rc_runtime::Cpu;

/// The flag screen: the language chosen with the six flags (into `LANGUAGE`).
const FLAG_SCREEN: u32 = 0x0041_6d83;
/// The language: 0 French, 1 English, 2 German, 3 Spanish, 4 Portuguese, 5 Italian.
pub const LANGUAGE: u32 = 0x0043_51a3;
/// The settings' codes, in the game's order.
pub const CODES: [&str; 6] = ["fr", "en", "de", "es", "pt", "it"];

/// The game's number for a settings code.
pub fn index_of(code: &str) -> Option<u32> {
    CODES
        .iter()
        .position(|c| c.eq_ignore_ascii_case(code))
        .map(|i| i as u32)
}

fn scripted() -> bool {
    rc_runtime::host::env("RC_INPUT").is_some()
}

/// The flag screen: past it in the kept language; else shown, and its choice kept.
fn flag_screen(c: &mut Cpu) {
    let mut s = settings::current();
    if !scripted() {
        if let Some(i) = s.language.as_deref().and_then(index_of) {
            c.mem().st32(LANGUAGE, i);
            let eax = c.r[EAX];
            return ret_stdcall(c, eax, 0);
        }
    }
    call_original(c, FLAG_SCREEN);
    let i = (c.mem().ld32(LANGUAGE) as usize).min(CODES.len() - 1);
    s.language = Some(CODES[i].to_string());
    settings::save(&s);
}

/// Change the language to the game's number `i` (the OPTIONS page): at once, and kept.
pub fn set(m: Mem, i: u32) {
    let i = i.min(CODES.len() as u32 - 1);
    m.st32(LANGUAGE, i);
    let mut s = settings::current();
    s.language = Some(CODES[i as usize].to_string());
    settings::save(&s);
}

pub fn register() {
    hook(FLAG_SCREEN, flag_screen);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_the_games_numbers() {
        assert_eq!(index_of("DE"), Some(2));
        assert_eq!(index_of("pt"), Some(4));
        assert_eq!(index_of("nl"), None);
        assert_eq!(CODES[index_of("it").unwrap() as usize], "it");
    }
}
