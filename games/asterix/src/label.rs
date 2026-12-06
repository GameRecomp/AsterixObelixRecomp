// SPDX-License-Identifier: MIT
//! The frame rate's label (`show_fps`) in the game's own font, handed to the window (and the
//! browser's page) as a picture with transparency, which they show in the top right corner
//! over the scaled picture (not in the game's frame: OmniScale would smooth it, and the wide
//! view would carry it into its sides).
//!
//! The game's font is loaded in a level only, and drawn in its palette, which fades: so its
//! letters for the label (the digits, F, P, S) are drawn once by the game's text routine, a
//! second into a level, and kept as pictures; every label after is put together from them, on
//! every screen. A letter is drawn into the game's buffer twice, over two different fills: a
//! pixel the same both times is the letter's (with its outline), one that differs is the
//! fill's, transparent. The game's data and buffer are put back after, as for the wide view's
//! side pictures.

use crate::wide;
use rc_runtime::Cpu;
use std::sync::Mutex;

/// The letters a label is made of.
const LETTERS: &str = "0123456789FPS";
/// Where a letter is drawn (from the view's top left; the game places sprites in the buffer's
/// coordinates, the view's corner added) and how much of the view is read back.
const AT: (u32, u32) = (2, 2);
const AREA: (u32, u32) = (24, 20);
/// The sprite sets (a pointer each, 0 while not loaded) and the font's: drawn with it unloaded,
/// the game's sprite drawer stops the game with an error.
const SPRITE_SETS: u32 = 0x0042_bb30;
const FONT: u32 = 0x2d;
/// The ticks since the level started (14 ms each): the letters are drawn once the level has
/// faded in.
const TICKS: u32 = 0x0042_ab7e;
const SETTLED: u32 = 80;
/// The gap between letters, and a space's width (the font's pixels).
const GAP: usize = 1;
const SPACE: usize = 5;

/// A letter: its width and its pixels (RGBA, [`AREA`]'s rows).
struct Letter {
    ch: char,
    width: usize,
    rgba: Vec<[u8; 4]>,
}

/// The letters as the game drew them, and the rows they use.
struct Font {
    letters: Vec<Letter>,
    rows: (usize, usize),
}

static FONT_PICTURES: Mutex<Option<Font>> = Mutex::new(None);

/// Before a frame goes to DirectDraw: the label made again if its text changed; `level`: the
/// frame is a level's (where the font is loaded).
pub fn frame(c: &mut Cpu, level: bool) {
    static TEXT: Mutex<String> = Mutex::new(String::new());
    if rc_platform::render::show_fps() == 0 {
        TEXT.lock().expect("label").clear();
        return;
    }
    let mut font = FONT_PICTURES.lock().expect("font");
    if font.is_none() && level && c.mem().ld32(TICKS) > SETTLED {
        *font = draw_letters(c);
    }
    let Some(font) = font.as_ref() else {
        return;
    };
    let text = rc_platform::hud::fps_text(rc_platform::fps::get());
    let mut last = TEXT.lock().expect("label");
    if *last != text {
        let (rgba, w, h) = compose(font, &text);
        rc_platform::hud::set_picture(rgba, w, h);
        *last = text;
    }
}

/// The label `text` put together from the letters: RGBA with transparency, its lines (`\n`
/// between) right-aligned, [`GAP`] apart.
fn compose(font: &Font, text: &str) -> (Vec<u8>, u32, u32) {
    let (y0, y1) = font.rows;
    let rows = y1 - y0;
    let lines: Vec<Vec<Option<&Letter>>> = text
        .split('\n')
        .map(|line| {
            line.chars()
                .map(|ch| font.letters.iter().find(|l| l.ch == ch))
                .collect()
        })
        .collect();
    let width = |line: &[Option<&Letter>]| {
        line.iter()
            .map(|p| p.map_or(SPACE, |l| l.width + GAP))
            .sum::<usize>()
            .saturating_sub(GAP)
    };
    let w = lines.iter().map(|l| width(l)).max().unwrap_or(0).max(1);
    let h = lines.len() * (rows + GAP) - GAP;
    let mut out = vec![0u8; w * h * 4];
    for (n, line) in lines.iter().enumerate() {
        let top = n * (rows + GAP);
        let mut x = w - width(line);
        for p in line {
            let Some(l) = p else {
                x += SPACE;
                continue;
            };
            for y in 0..rows {
                for dx in 0..l.width.min(w.saturating_sub(x)) {
                    let px = l.rgba[(y0 + y) * AREA.0 as usize + dx];
                    if px[3] != 0 {
                        let at = ((top + y) * w + x + dx) * 4;
                        out[at..at + 4].copy_from_slice(&px);
                    }
                }
            }
            x += l.width + GAP;
        }
    }
    (out, w as u32, h as u32)
}

/// The letters drawn by the game, each from the left of its area; the rows any of them uses.
fn draw_letters(c: &mut Cpu) -> Option<Font> {
    if c.mem().ld32(SPRITE_SETS + 4 * FONT) == 0 {
        return None;
    }
    let view = wide::View::of(c.mem())?;
    if view.width < AREA.0 + AT.0 || view.height < AREA.1 + AT.1 {
        return None;
    }
    let saved = wide::Saved::take(c);
    let mut drawn = Vec::new();
    for ch in LETTERS.chars() {
        let encoded = crate::patches::encode(&ch.to_string());
        let mut runs = [Vec::new(), Vec::new()];
        for (run, fill) in runs.iter_mut().zip([0u8, 0xff]) {
            view.fill(c.mem(), AREA, fill);
            crate::patches::draw_text(c, view.x + AT.0, view.y + AT.1, &encoded);
            *run = view.read(c.mem(), AREA);
        }
        drawn.push((ch, runs));
    }
    saved.restore(c);
    let m = c.mem();
    let (w, h) = (AREA.0 as usize, AREA.1 as usize);
    let (mut y0, mut y1) = (h, 0);
    let mut letters = Vec::new();
    for (ch, [a, b]) in drawn {
        let mut rgba = vec![[0u8; 4]; w * h];
        let mut width = 0;
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                if a[i] == b[i] {
                    rgba[i] = wide::entry_colour(m, a[i]);
                    (y0, y1, width) = (y0.min(y), y1.max(y + 1), width.max(x + 1));
                }
            }
        }
        letters.push(Letter { ch, width, rgba });
    }
    (y1 > y0).then_some(Font {
        letters,
        rows: (y0, y1),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_label_is_put_together_from_its_letters() {
        let w = AREA.0 as usize;
        let letter = |ch: char, width: usize, colour: u8| {
            let mut rgba = vec![[0u8; 4]; w * AREA.1 as usize];
            for y in 3..5 {
                for x in 0..width {
                    rgba[y * w + x] = [colour, 0, 0, 255];
                }
            }
            Letter { ch, width, rgba }
        };
        let font = Font {
            letters: vec![letter('6', 2, 6), letter('0', 3, 9), letter('F', 1, 15)],
            rows: (3, 5),
        };
        let (rgba, w, h) = compose(&font, "60 F");
        // 2 + gap, 3 + gap, a space, 1.
        assert_eq!((w, h), (2 + 1 + 3 + 1 + SPACE as u32 + 1, 2));
        let px = |x: usize, y: usize| rgba[(y * w as usize + x) * 4];
        assert_eq!(
            (px(0, 0), px(2, 1), px(3, 0), px(w as usize - 1, 1)),
            (6, 0, 9, 15)
        );
        // Two lines, right-aligned: "6" over "60", a row apart.
        let (rgba, w, h) = compose(&font, "6\n60");
        assert_eq!((w, h), (2 + 1 + 3, 2 + 1 + 2));
        let px = |x: usize, y: usize| rgba[(y * w as usize + x) * 4];
        assert_eq!((px(4, 0), px(5, 1), px(0, 3), px(5, 4)), (6, 6, 6, 9));
        assert_eq!(px(0, 0), 0);
    }
}
