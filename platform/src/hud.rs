// SPDX-License-Identifier: MIT
//! The frame rate's label for the window's top right corner (`show_fps`): drawn by the window
//! over the scaled picture, not into the game's frame (OmniScale would smooth it, and a frame of
//! doubled pixels would no longer be one). In the game's own font where the game draws it
//! ([`set_picture`], enlarged as the game's pixels are); else a 5×7 pixel font of its own, white
//! on a dark box, enlarged by whole pixels ([`place`]).

/// The glyphs: seven rows of five pixels, the leftmost the highest bit.
fn glyph(c: char) -> [u8; 7] {
    match c {
        '0' => [0x0e, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0e],
        '1' => [0x04, 0x0c, 0x04, 0x04, 0x04, 0x04, 0x0e],
        '2' => [0x0e, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1f],
        '3' => [0x1f, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0e],
        '4' => [0x02, 0x06, 0x0a, 0x12, 0x1f, 0x02, 0x02],
        '5' => [0x1f, 0x10, 0x1e, 0x01, 0x01, 0x11, 0x0e],
        '6' => [0x06, 0x08, 0x10, 0x1e, 0x11, 0x11, 0x0e],
        '7' => [0x1f, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0e, 0x11, 0x11, 0x0e, 0x11, 0x11, 0x0e],
        '9' => [0x0e, 0x11, 0x11, 0x0f, 0x01, 0x02, 0x0c],
        'F' => [0x1f, 0x10, 0x10, 0x1e, 0x10, 0x10, 0x10],
        'P' => [0x1e, 0x11, 0x11, 0x1e, 0x10, 0x10, 0x10],
        'S' => [0x0f, 0x10, 0x10, 0x0e, 0x01, 0x01, 0x1e],
        _ => [0; 7],
    }
}

/// The box's margin around the text, in font pixels.
const PAD: u32 = 2;

/// `text` (digits, space, `F`, `P`, `S`) as an RGBA picture (straight alpha): white letters on a
/// translucent black box. Its size in font pixels.
/// Its lines (`\n` between) right-aligned, a font pixel apart.
pub fn label(text: &str) -> (Vec<u8>, u32, u32) {
    let lines: Vec<&str> = text.split('\n').collect();
    let widest = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0) as u32;
    let rows = lines.len() as u32;
    let (w, h) = (2 * PAD + widest * 6 - 1, 2 * PAD + rows * 8 - 1);
    let mut px = vec![0u8; (w * h * 4) as usize];
    for p in px.chunks_mut(4) {
        p.copy_from_slice(&[0, 0, 0, 160]);
    }
    for (line_no, line) in lines.iter().enumerate() {
        let n = line.chars().count() as u32;
        let left = PAD + (widest - n) * 6;
        for (i, c) in line.chars().enumerate() {
            for (row, bits) in glyph(c).iter().enumerate() {
                for col in 0..5 {
                    if bits & (0x10 >> col) != 0 {
                        let x = left + i as u32 * 6 + col;
                        let y = PAD + line_no as u32 * 8 + row as u32;
                        let at = ((y * w + x) * 4) as usize;
                        px[at..at + 4].copy_from_slice(&[255, 255, 255, 255]);
                    }
                }
            }
        }
    }
    (px, w, h)
}

/// The frame rate's label as the game draws it (in its own font, with transparency), when it
/// does: shown instead of [`label`]'s. With a number that changes when it changes.
static PICTURE: std::sync::Mutex<Option<Picture>> = std::sync::Mutex::new(None);

/// A label picture: its RGBA, width, height and number.
pub type Picture = (std::sync::Arc<Vec<u8>>, u32, u32, u64);

pub fn set_picture(rgba: Vec<u8>, w: u32, h: u32) {
    let mut p = PICTURE.lock().expect("label");
    let n = p.as_ref().map_or(1, |p| p.3 + 1);
    *p = Some((std::sync::Arc::new(rgba), w, h, n));
}

/// The game draws its label in its own font (`set_picture`): none in ours meanwhile, so the
/// label always looks the same (it is left out until the game has its picture).
static OWN_FONT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_own_font() {
    OWN_FONT.store(true, std::sync::atomic::Ordering::Relaxed);
}

pub fn own_font() -> bool {
    OWN_FONT.load(std::sync::atomic::Ordering::Relaxed)
}

/// The game's label: its RGBA, size and number.
pub fn picture() -> Option<Picture> {
    PICTURE.lock().expect("label").clone()
}

/// Where the game's label (`w × h` of its pixels) goes in an `output`-sized window whose game
/// pixels are `scale` window pixels: its top right corner, a little in.
pub fn place_picture((w, h): (u32, u32), output: (u32, u32), scale: u32) -> (u32, u32, u32, u32) {
    let k = scale.max(1);
    // As near the right edge as it goes: a pixel of the game's away.
    let margin = k;
    let (pw, ph) = (w * k, h * k);
    (output.0.saturating_sub(pw + margin), margin, pw, ph)
}

/// The frame rate's text.
pub fn fps_text(fps: f32) -> String {
    // Two lines, right-aligned where shown: the number, and FPS.
    format!("{:.0}\nFPS", fps.max(0.0))
}

/// Where a `w × h` label goes in an `output`-sized window: its top right corner, enlarged by a
/// whole factor that grows with the window (one font pixel per 360 lines of height). The
/// place's x, y, width and height.
pub fn place((w, h): (u32, u32), output: (u32, u32)) -> (u32, u32, u32, u32) {
    let k = (output.1 / 360).max(1);
    // As near the right edge as it goes: a pixel of the label's away.
    let margin = k;
    let (pw, ph) = (w * k, h * k);
    (output.0.saturating_sub(pw + margin), margin, pw, ph)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_label_has_its_letters() {
        let (px, w, h) = label("60 FPS");
        assert_eq!((w, h), (2 * PAD + 6 * 6 - 1, 11));
        // Two lines, right-aligned: "7" ends where "FPS" does.
        let (two, tw, th) = label("7\nFPS");
        assert_eq!((tw, th), (2 * PAD + 3 * 6 - 1, 2 * PAD + 2 * 8 - 1));
        let white2 = |x: u32, y: u32| two[((y * tw + x) * 4) as usize] == 255;
        // The 7's top row is full: its last pixel in the last column of letters.
        assert!(white2(tw - PAD - 1, PAD) && !white2(PAD, PAD));
        // The 1's top row: its third pixel white, the rest the box.
        let white = |x: u32, y: u32| px[((y * w + x) * 4) as usize] == 255;
        let (one, ow, _) = label("1");
        assert_eq!(one[((PAD * ow + PAD + 2) * 4) as usize], 255);
        assert_eq!(one[((PAD * ow + PAD + 1) * 4) as usize], 0);
        assert!(!white(0, 0));
        // A space is the box only.
        let (space, _, _) = label(" ");
        assert!(space.chunks(4).all(|p| p == [0, 0, 0, 160]));
        assert_eq!(fps_text(59.6), "60\nFPS");
    }

    #[test]
    fn the_label_sits_in_the_top_right_corner() {
        assert_eq!(place((40, 11), (1280, 720)), (1280 - 80 - 2, 2, 80, 22));
        assert_eq!(place((40, 11), (320, 200)), (320 - 40 - 1, 1, 40, 11));
    }
}
