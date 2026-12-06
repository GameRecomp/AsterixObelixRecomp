// SPDX-License-Identifier: MIT
//! The wide view (`widescreen` in the settings: 16:9, 21:9 or as wide as the window): in a
//! level the picture is wider than the original's 320 × 200, the level going on beside it, as
//! WarioLand3Recomp's and WarioLandVirtualBoyRecomp's wider views have it. The original's
//! picture is not changed; the game's state is only read.
//!
//! How: the game draws a level's frame into its own 8-bit buffer (`DRAW_SCENE`, the camera at
//! `CAMERA_X`), then hands it to DirectDraw (`UPLOAD`). Before that, the patch draws the scene
//! twice more with the camera moved left and right and keeps the columns beside the original's.
//! Those side drawings must leave no trace: the game's data (its whole data segment) and its
//! buffer are put back as they were, and what steps an animation each time the scene is drawn
//! (palette cycling, tile animation) or belongs to the original picture (the status bar) is
//! skipped while they are drawn. The sides keep within the level (`LEVEL_CELLS`): near its start
//! the view reaches further right instead, a level narrower than the view gets black beside it.
//! DirectDraw's frame (the 320 × 200 picture doubled) is then widened ([`frame`]), the sides'
//! colours those the frame shows for the same palette entries.
//!
//! Screens that are not a level's (the title, menus, maps) keep their proportions. Addresses
//! are of the one supported executable; docs/RESEARCH.md ("The picture and the camera").

use rc_runtime::cpu::{EAX, ECX};
use rc_runtime::dispatch::{call_guest, call_original, hook};
use rc_runtime::imports::ret_stdcall;
use rc_runtime::mem::Mem;
use rc_runtime::Cpu;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;

/// Hands the game's frame (its buffer's 320 × 200 view) to DirectDraw.
const UPLOAD: u32 = 0x0040_2bc5;
/// Draws a level's picture into the buffer (the pause menu draws it too).
const DRAW_SCENE: u32 = 0x0040_d136;
/// Palette cycling and tile animation (both step their timers each time the scene is drawn),
/// and the status bar.
const PALETTE_CYCLE: u32 = 0x0040_e1a3;
const TILE_ANIMATION: u32 = 0x0040_e236;
const STATUS_BAR: u32 = 0x0040_d4e7;
/// Lays out a background plane's rows for the picture (`ecx` its table of 26 rows: the 8-pixel
/// cell in a ring of 64 and the row's place in the buffer less the sub-cell offset): each row
/// at `camera x × its factor >> 8` plus its offset, the offsets of rows with waves nudged first
/// unless bit 0 of `SCROLL` is set.
const BACKGROUND: u32 = 0x0040_d354;
const BACKGROUND_ROWS: u32 = 26;
/// Makes the level's objects near the camera (each step), in strips chosen by the low two bits
/// of `SCROLL` (the way the camera moves).
const SPAWNER: u32 = 0x0041_78f0;
const SCROLL: u32 = 0x0043_1c48;
/// The level's list of objects (22 bytes each, made ones marked 0x8000).
const LEVEL_OBJECTS: u32 = 0x0042_c794;
/// The buffer: its address, the view's place in it (x, y), its pitch and height in pixels.
const BUFFER: u32 = 0x0042_ab14;
const VIEW_X: u32 = 0x0042_ab04;
const VIEW_Y: u32 = 0x0042_ab08;
const PITCH: u32 = 0x0042_ab18;
const BUFFER_HEIGHT: u32 = 0x0042_ab1c;
/// The camera: the level's pixel at the view's left edge.
const CAMERA_X: u32 = 0x0043_1c04;
/// The level's width in 8-pixel cells (the camera stays within it).
const LEVEL_CELLS: u32 = 0x0042_c7b8;
/// The game's data segment and its zero-filled data: what a side drawing may change.
const DATA: (u32, u32) = (0x0042_7000, 0x0044_b200);

/// The original picture's size.
const W: u32 = 320;
const H: u32 = 200;
/// The widest view: the original picture and its sides as far as they reach.
const MAX_W: u32 = W + 2 * MAX_SIDE;

/// The view's shape: 0 off, else its width per height in thousandths; [`WINDOW`] as the window.
static ASPECT: AtomicU32 = AtomicU32::new(0);
pub const WINDOW: u32 = u32::MAX;

/// Set the view's shape (the settings): 0 off, a width per height in thousandths (16:9 is
/// 1778), or [`WINDOW`].
pub fn set_aspect(milli: u32) {
    ASPECT.store(milli, Ordering::Relaxed);
}

/// The view's width in game pixels for this frame (even; `W` when not wider).
fn width() -> u32 {
    let milli = match ASPECT.load(Ordering::Relaxed) {
        0 => return W,
        WINDOW => {
            let (w, h) = rc_platform::render::output_size();
            if w == 0 || h == 0 {
                return W;
            }
            (u64::from(w) * 1000 / u64::from(h)) as u32
        }
        a => a,
    };
    let w = (u64::from(H) * u64::from(milli) / 1000) as u32 & !1;
    w.clamp(W, MAX_W)
}

/// The scene was drawn for the frame being made (not a side drawing).
static DRAWN: AtomicBool = AtomicBool::new(false);
/// A side picture is being drawn.
static SIDE: AtomicBool = AtomicBool::new(false);

/// What a frame's sides are made of, kept from [`upload`] to [`frame`].
struct Sides {
    /// The original picture's palette entries (8-bit, row by row), for the colours.
    centre: Vec<u8>,
    /// Columns of black, then of the left picture, the original, the right picture, black.
    black_left: u32,
    left: Vec<u8>,
    left_w: u32,
    right: Vec<u8>,
    right_w: u32,
    black_right: u32,
}

static SIDES: Mutex<Option<Sides>> = Mutex::new(None);

/// The farthest a side reaches: the game keeps an object from 300 pixels left of the camera to
/// 620 right (`0x4184ac`, 300 beyond the picture), and makes objects up to 150 beyond what is
/// seen ([`spawner`]): a side reaching further would have them made where they are removed.
const MAX_SIDE: u32 = 150;

/// How far the view reaches left and right of the original picture, and the black beyond:
/// `extra` columns in all, within a level `level_w` wide whose camera is at `camera`.
/// Returns (black left, left, right, black right).
fn reach(extra: u32, camera: i32, level_w: i32) -> (u32, u32, u32, u32) {
    let room_left = (camera.max(0) as u32).min(MAX_SIDE);
    let room_right = ((level_w - camera - W as i32).max(0) as u32).min(MAX_SIDE);
    let mut left = extra / 2;
    let mut right = extra - left;
    if left > room_left {
        right += left - room_left;
        left = room_left;
    }
    if right > room_right {
        left = (left + right - room_right).min(room_left);
        right = room_right;
    }
    let black = extra - left - right;
    (black / 2, left, right, black - black / 2)
}

/// The wide view's layout for the frame being made: its width and [`reach`]; `None` when the
/// view is the original's (off, or the game's buffer not a level's).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Layout {
    wide: u32,
    black_left: u32,
    left: u32,
    right: u32,
    black_right: u32,
}

impl Layout {
    /// The original picture's first column in the wide view.
    fn original(&self) -> u32 {
        self.black_left + self.left
    }

    /// What moves a menu (drawn for the 320-pixel picture) to the middle of the wide view, for
    /// a picture whose first column is the wide view's `at`.
    fn centring(&self, at: u32) -> i32 {
        (self.wide / 2) as i32 - (W / 2) as i32 - at as i32
    }
}

fn layout(m: Mem) -> Option<Layout> {
    let wide = width();
    let fits = m.ld32(PITCH) >= m.ld32(VIEW_X) + W && m.ld32(BUFFER_HEIGHT) >= m.ld32(VIEW_Y) + H;
    if wide <= W || !fits {
        return None;
    }
    let camera = m.ld32(CAMERA_X) as i32;
    let level_w = (m.ld32(LEVEL_CELLS) * 8) as i32;
    let (black_left, left, right, black_right) = reach(wide - W, camera, level_w);
    Some(Layout {
        wide,
        black_left,
        left,
        right,
        black_right,
    })
}

/// How far a menu drawn over the original picture is to be moved to sit in the middle of the
/// wide view (0 with no wide view). Its drawing ([`set_menu`]) is repeated over the sides.
pub fn menu_shift(m: Mem) -> i32 {
    layout(m).map_or(0, |l| l.centring(l.original()))
}

/// Draws a menu over the picture in the buffer, moved by the given number of pixels.
pub type MenuFn = fn(&mut Cpu, i32);

static MENU: Mutex<Option<MenuFn>> = Mutex::new(None);

/// While a menu is shown over a level (`Some`), its drawing over the side pictures too, where
/// it reaches into them.
pub fn set_menu(f: Option<MenuFn>) {
    *MENU.lock().expect("menu") = f;
}

/// The view's `w` columns from `x` of the buffer's view, row by row.
fn view_columns(m: Mem, x: u32, w: u32) -> Vec<u8> {
    let (buf, pitch) = (m.ld32(BUFFER), m.ld32(PITCH));
    let (vx, vy) = (m.ld32(VIEW_X), m.ld32(VIEW_Y));
    let mut out = vec![0u8; (w * H) as usize];
    for (y, row) in out.chunks_mut(w as usize).enumerate() {
        m.read(buf + (vy + y as u32) * pitch + vx + x, row);
    }
    out
}

/// The frame's camera and, while a side is drawn, how far its first column lies from the
/// original picture's (pixels).
static FRAME_CAMERA: AtomicU32 = AtomicU32::new(0);
static SIDE_OFFSET: AtomicU32 = AtomicU32::new(0);

/// The scene drawn with the camera at `camera`, a menu over it moved by `shift`; its view's
/// first `w` columns.
fn side(c: &mut Cpu, camera: i32, w: u32, shift: i32) -> Vec<u8> {
    let offset = camera - FRAME_CAMERA.load(Ordering::Relaxed) as i32;
    SIDE_OFFSET.store(offset as u32, Ordering::Relaxed);
    c.mem().st32(CAMERA_X, camera as u32);
    call_guest(c, DRAW_SCENE, &[]);
    let menu = *MENU.lock().expect("menu");
    if let Some(f) = menu {
        f(c, shift);
    }
    view_columns(c.mem(), 0, w)
}

/// A frame handed to DirectDraw: in a level with a wide view, its sides drawn first.
fn upload(c: &mut Cpu) {
    let drawn = DRAWN.swap(false, Ordering::Relaxed);
    let l = layout(c.mem()).filter(|_| drawn);
    LAST.store(l.map_or(0, |l| (l.left << 16) | l.right), Ordering::Relaxed);
    *SIDES.lock().expect("sides") = l.map(|l| sides(c, l));
    call_original(c, UPLOAD);
}

/// The last frame's reach left and right (`left << 16 | right`), for the spawner.
static LAST: AtomicU32 = AtomicU32::new(0);

/// The sides of the frame in the buffer as `l` lays them out; the game's state as before.
fn sides(c: &mut Cpu, l: Layout) -> Sides {
    let m = c.mem();
    let camera = m.ld32(CAMERA_X) as i32;
    let centre = view_columns(m, 0, W);
    let mut s = Sides {
        centre,
        black_left: l.black_left,
        left: Vec::new(),
        left_w: l.left,
        right: Vec::new(),
        right_w: l.right,
        black_right: l.black_right,
    };
    if l.left + l.right == 0 {
        return s;
    }
    // What a side drawing may change, kept to be put back.
    let data = {
        let mut d = vec![0u8; (DATA.1 - DATA.0) as usize];
        m.read(DATA.0, &mut d);
        d
    };
    let (buf, size) = (m.ld32(BUFFER), m.ld32(PITCH) * m.ld32(BUFFER_HEIGHT));
    let mut buffer = vec![0u8; size as usize];
    m.read(buf, &mut buffer);
    let regs = c.r;
    FRAME_CAMERA.store(camera as u32, Ordering::Relaxed);
    SIDE.store(true, Ordering::Relaxed);
    if l.left > 0 {
        s.left = side(c, camera - l.left as i32, l.left, l.centring(l.black_left));
    }
    if l.right > 0 {
        s.right = side(c, camera + W as i32, l.right, l.centring(l.original() + W));
    }
    SIDE.store(false, Ordering::Relaxed);
    c.r = regs;
    let m = c.mem();
    m.write(DATA.0, &data);
    m.write(buf, &buffer);
    s
}

/// The game's spawner: each step it makes the level's objects within strips beyond two of the
/// picture's edges, as the low two bits of `SCROLL` (the way the camera moves) choose: 0 left
/// (x -150 to -64), 1 right (384 to 470), 2 above, 3 below (x -150 to 470), and the next one
/// round; 64 to 150 pixels out of sight. An object so made is marked, none is made twice.
///
/// With a wide view the strips go out to its edges instead: the game's pass is replaced by
/// passes with the camera moved by a side's reach, a left strip to the left, a right strip to
/// the right, the strips above and below both ways ([`spawner_passes`]). So objects are made,
/// and objects the game brings back made again, as far beyond the wide view as the game makes
/// them beyond its picture. Each pass scans two strips: the other one is always one beyond the
/// same side (below with left, above with right) or above and below together.
fn spawner(c: &mut Cpu) {
    let last = LAST.load(Ordering::Relaxed);
    let (left, right) = (last >> 16, last & 0xffff);
    if SPAWNING.load(Ordering::Relaxed) || last == 0 || original_spawning() {
        return call_original(c, SPAWNER);
    }
    SPAWNING.store(true, Ordering::Relaxed);
    let m = c.mem();
    let camera = m.ld32(CAMERA_X);
    let direction = m.ld32(SCROLL);
    // The first steps of a level (its list of objects new): the view it opens with filled,
    // out to the sides.
    let start = {
        let mut l = LEVEL_STEPS.lock().expect("level");
        let list = m.ld32(LEVEL_OBJECTS);
        if l.0 != list {
            *l = (list, 0);
        }
        l.1 += 1;
        l.1 <= 8
    };
    let regs = c.r;
    for (d, shift) in spawner_passes(direction & 3, left as i32, right as i32, start) {
        let m = c.mem();
        m.st32(CAMERA_X, camera.wrapping_add_signed(shift));
        m.st32(SCROLL, (direction & !3) | d);
        c.r = regs;
        call_guest(c, SPAWNER, &[]);
    }
    let m = c.mem();
    m.st32(SCROLL, direction);
    m.st32(CAMERA_X, camera);
    c.r = regs;
    SPAWNING.store(false, Ordering::Relaxed);
    // Return as the game's pass would.
    let eax = c.r[EAX];
    ret_stdcall(c, eax, 0);
}

/// The spawner's passes for a step whose strips are `direction` and the next: (the strips to
/// scan, the camera's move). A side's strips at its reach; when a level starts, also in steps
/// narrower than a strip (86) from the picture out to there, to fill the view.
fn spawner_passes(direction: u32, left: i32, right: i32, start: bool) -> Vec<(u32, i32)> {
    const STEP: i32 = 80;
    let moves = |reach: i32| -> Vec<i32> {
        if start {
            let mut v: Vec<i32> = (0..).map(|k| k * STEP).take_while(|&s| s < reach).collect();
            v.push(reach);
            v
        } else {
            vec![reach]
        }
    };
    let mut passes = Vec::new();
    for strip in [direction, (direction + 1) & 3] {
        let add: Vec<(u32, i32)> = match strip {
            // Left (with below), right (with above), above and below (both ways).
            0 => moves(left).into_iter().map(|s| (3, -s)).collect(),
            1 => moves(right).into_iter().map(|s| (1, s)).collect(),
            _ => moves(left)
                .into_iter()
                .map(|s| (2, -s))
                .chain(moves(right).into_iter().map(|s| (2, s)))
                .collect(),
        };
        for p in add {
            if !passes.contains(&p) {
                passes.push(p);
            }
        }
    }
    passes
}

/// `RC_WIDE_SPAWN=original`: the game's own spawning only (a wide view's middle then equals the
/// original's frame for frame: how the side drawings are checked).
fn original_spawning() -> bool {
    static ORIGINAL: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ORIGINAL.get_or_init(|| std::env::var("RC_WIDE_SPAWN").is_ok_and(|v| v == "original"))
}

/// The level whose objects the spawner makes (its list) and its steps so far.
static LEVEL_STEPS: Mutex<(u32, u32)> = Mutex::new((0, 0));

/// The spawner is running its extra passes.
static SPAWNING: AtomicBool = AtomicBool::new(false);

/// DirectDraw's frame widened by the sides kept for it: the frame is the original picture
/// doubled (640 × 400), so is the wide one.
fn frame(_m: Mem, rgba: &[u8], w: u32, h: u32) -> Option<(Vec<u8>, u32, u32)> {
    let s = SIDES.lock().expect("sides").take()?;
    if (w, h) != (2 * W, 2 * H) || rgba.len() < (w * h * 4) as usize {
        return None;
    }
    // Each palette entry's colour as the frame shows it (every entry of the sides that the
    // original picture shows too; the rest black).
    let px = rgba.as_chunks::<4>().0;
    let mut colour = [[0u8, 0, 0, 255]; 256];
    for y in 0..H as usize {
        for x in 0..W as usize {
            colour[usize::from(s.centre[y * W as usize + x])] =
                px[(2 * y) * 2 * W as usize + 2 * x];
        }
    }
    let wide = s.black_left + s.left_w + W + s.right_w + s.black_right;
    let ow = 2 * wide as usize;
    let mut out = vec![0u8; ow * 2 * H as usize * 4];
    let o = out.as_chunks_mut::<4>().0;
    for p in o.iter_mut() {
        *p = [0, 0, 0, 255];
    }
    for y in 0..H as usize {
        for dy in 0..2 {
            let row = &mut o[(2 * y + dy) * ow..(2 * y + dy + 1) * ow];
            let mut x = 2 * s.black_left as usize;
            for &i in &s.left[y * s.left_w as usize..(y + 1) * s.left_w as usize] {
                row[x] = colour[usize::from(i)];
                row[x + 1] = colour[usize::from(i)];
                x += 2;
            }
            let from = (2 * y + dy) * 2 * W as usize;
            row[x..x + 2 * W as usize].copy_from_slice(&px[from..from + 2 * W as usize]);
            x += 2 * W as usize;
            for &i in &s.right[y * s.right_w as usize..(y + 1) * s.right_w as usize] {
                row[x] = colour[usize::from(i)];
                row[x + 1] = colour[usize::from(i)];
                x += 2;
            }
        }
    }
    Some((out, ow as u32, 2 * H))
}

/// The scene drawn: the game's frame (not a side drawing's) is a level's.
fn draw_scene(c: &mut Cpu) {
    if !SIDE.load(Ordering::Relaxed) {
        DRAWN.store(true, Ordering::Relaxed);
    }
    call_original(c, DRAW_SCENE);
}

/// A background plane in a side drawing: its rows as the picture has them (the frame's camera,
/// the waves as they are), moved by the side's offset. Its rows scroll slower or faster than the
/// camera (parallax), so with the camera moved instead they would not meet the picture's.
fn background(c: &mut Cpu) {
    if !SIDE.load(Ordering::Relaxed) {
        return call_original(c, BACKGROUND);
    }
    let table = c.r[ECX];
    let m = c.mem();
    let (camera, scroll) = (m.ld32(CAMERA_X), m.ld32(SCROLL));
    m.st32(CAMERA_X, FRAME_CAMERA.load(Ordering::Relaxed));
    m.st32(SCROLL, scroll | 1);
    call_original(c, BACKGROUND);
    let m = c.mem();
    m.st32(SCROLL, scroll);
    m.st32(CAMERA_X, camera);
    let offset = SIDE_OFFSET.load(Ordering::Relaxed) as i32;
    let (buf, pitch) = (m.ld32(BUFFER), m.ld32(PITCH));
    for row in 0..BACKGROUND_ROWS {
        let e = table + 8 * row;
        let (cell, place) = (m.ld32(e), m.ld32(e + 4));
        let (cell, place) = moved_row(cell, place, buf, pitch, offset);
        m.st32(e, cell);
        m.st32(e + 4, place);
    }
}

/// A background row's entry (`cell`: the cell in the ring times 2 in its low byte; `place`: the
/// row's place in the buffer, which lies 8 past a multiple of the pitch from `buf`, less the
/// sub-cell offset) moved `offset` pixels along the 512-pixel ring.
fn moved_row(cell: u32, place: u32, buf: u32, pitch: u32, offset: i32) -> (u32, u32) {
    let past = (i64::from(place) - i64::from(buf) - 8).rem_euclid(i64::from(pitch));
    let sub = ((i64::from(pitch) - past) % i64::from(pitch)) as u32;
    let x = ((cell & 0xff) >> 1) * 8 + sub;
    let moved = (x as i32 + offset).rem_euclid(512) as u32;
    let (new_cell, new_sub) = (moved >> 3, moved & 7);
    (
        (cell & !0xff) | (new_cell << 1),
        place.wrapping_add(sub).wrapping_sub(new_sub),
    )
}

/// Palette cycling, tile animation and the status bar: skipped in a side drawing.
fn not_beside(c: &mut Cpu, addr: u32) {
    if SIDE.load(Ordering::Relaxed) {
        let eax = c.r[EAX];
        ret_stdcall(c, eax, 0);
    } else {
        call_original(c, addr);
    }
}

pub fn register() {
    hook(UPLOAD, upload);
    hook(DRAW_SCENE, draw_scene);
    hook(PALETTE_CYCLE, |c| not_beside(c, PALETTE_CYCLE));
    hook(TILE_ANIMATION, |c| not_beside(c, TILE_ANIMATION));
    hook(STATUS_BAR, |c| not_beside(c, STATUS_BAR));
    hook(SPAWNER, spawner);
    hook(BACKGROUND, background);
    rc_hle::ddraw::set_frame_fn(frame);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_view_keeps_within_the_level() {
        // In the middle of a long level: half on each side.
        assert_eq!(reach(36, 1000, 5000), (0, 18, 18, 0));
        // At its start: all to the right; near its end: all to the left.
        assert_eq!(reach(36, 0, 5000), (0, 0, 36, 0));
        assert_eq!(reach(36, 5, 5000), (0, 5, 31, 0));
        assert_eq!(reach(36, 5000 - 320, 5000), (0, 36, 0, 0));
        // A level no wider than the original picture: black beside it.
        assert_eq!(reach(36, 0, 320), (18, 0, 0, 18));
        // A level a little wider: what there is, the rest black.
        assert_eq!(reach(36, 4, 330), (13, 4, 6, 13));
        // Further than objects are kept: as far as they are, black beyond.
        assert_eq!(reach(800, 2000, 9000), (250, 150, 150, 250));
    }

    #[test]
    fn the_spawners_strips_go_out_to_the_sides() {
        // Moving right (right and above): the right strip at the right side's reach, above
        // both ways.
        assert_eq!(
            spawner_passes(1, 77, 77, false),
            vec![(1, 77), (2, -77), (2, 77)]
        );
        // Moving left (left and right): the left strip to the left, the right to the right.
        assert_eq!(spawner_passes(0, 77, 77, false), vec![(3, -77), (1, 77)]);
        // At a level's side: no reach there, the strip where the game has it.
        assert_eq!(
            spawner_passes(3, 0, 150, false),
            vec![(2, 0), (2, 150), (3, 0)]
        );
        // A level's start: steps out to the reach.
        assert_eq!(
            spawner_passes(1, 0, 150, true),
            vec![(1, 0), (1, 80), (1, 150), (2, 0), (2, 80), (2, 150)]
        );
    }

    #[test]
    fn a_background_row_moves_along_its_ring() {
        let (buf, pitch) = (0x1000, 336);
        // Row 3's place, 8 past the pitch's multiple, less a sub-cell offset of 5; cell 10.
        let base = buf + 8 + 3 * 8 * pitch;
        let (cell, place) = (0x8000_0300 | (10 << 1), base - 5);
        // 85 → 85 + 320 = 405: cell 50, sub-cell 5; the flag and the row's part kept.
        assert_eq!(
            moved_row(cell, place, buf, pitch, 320),
            (0x8000_0300 | (50 << 1), base - 5)
        );
        // 85 - 90 = -5 → 507: cell 63, sub-cell 3.
        assert_eq!(
            moved_row(cell, place, buf, pitch, -90),
            (0x8000_0300 | (63 << 1), base - 3)
        );
    }

    #[test]
    fn a_menu_moves_to_the_middle() {
        // A 474-wide view whose original picture starts at column 0 (a level's start): the
        // menu moves right by half the extra width; drawn over the right side picture, which
        // starts at column 320, it moves left by what lies before it.
        let l = Layout {
            wide: 474,
            black_left: 0,
            left: 0,
            right: 154,
            black_right: 0,
        };
        assert_eq!(l.centring(l.original()), 77);
        assert_eq!(l.centring(l.original() + W), 77 - 320);
        // In the middle of a level: already in the middle.
        let m = Layout {
            wide: 474,
            black_left: 0,
            left: 77,
            right: 77,
            black_right: 0,
        };
        assert_eq!(m.centring(m.original()), 0);
    }

    #[test]
    fn the_width_follows_the_shape() {
        set_aspect(0);
        assert_eq!(width(), 320);
        set_aspect(1778);
        assert_eq!(width(), 354);
        set_aspect(2370);
        assert_eq!(width(), 474);
        // Wider than the sides reach: as wide as they reach.
        set_aspect(9000);
        assert_eq!(width(), 620);
        // Narrower than the original: the original.
        set_aspect(1333);
        assert_eq!(width(), 320);
        set_aspect(0);
    }
}
