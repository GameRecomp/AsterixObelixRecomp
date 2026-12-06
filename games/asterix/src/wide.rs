// SPDX-License-Identifier: MIT
//! The wide view (`widescreen` in the settings: 16:9, 21:9 or as wide as the window): in a
//! level the picture is wider than the original's 320 × 200, the level going on beside it, as
//! WarioLand3Recomp's and WarioLandVirtualBoyRecomp's wider views have it. The original's
//! picture is not changed away from a level's ends; the game's state is only read. Near its start
//! or end, where the view cannot reach as far on one side and the original picture lies off its
//! middle, the background planes and the status bar follow the middle instead
//! ([`Layout::shift`]), so they keep still while the view's world does.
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

use rc_runtime::cpu::{EAX, ECX, ESI};
use rc_runtime::dispatch::{call_guest, call_original, hook};
use rc_runtime::imports::ret_stdcall;
use rc_runtime::mem::Mem;
use rc_runtime::Cpu;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};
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
/// The palette [`UPLOAD`] converts the buffer through (`0x421ef4`, a converter for each pixel
/// format): 256 entries of 16 bytes, red, green and blue as 6-bit values in the first three
/// words.
const PALETTE: u32 = 0x0044_8c30;
/// Loads a picture (`eax` its file's name) and gives where (`eax`).
const LOAD_PICTURE: u32 = 0x0040_9882;
/// Copies a 320 × 200 picture (`esi`) into the buffer as a screen's background (the story's
/// screens, the menus).
const PICTURE_BACKGROUND: u32 = 0x0041_7412;
/// The forest's picture: the boar's run before the main menu, and the main menu.
const FOREST_FILE: &str = "intro2.lbm";
/// The second display list (its entries and count), and how its drawer works through it: the
/// next entry, the entries left, the depth to draw to (2000: all, as the boar's loop has it).
const LIST1: u32 = 0x0042_f3fc;
const LIST1_COUNT: u32 = 0x0042_dff4;
const LIST1_AT: u32 = 0x0042_d2f4;
const LIST1_LEFT: u32 = 0x0042_d2f8;
const LIST1_DEPTH: u32 = 0x0042_d2f0;
const LIST1_ALL: u32 = 0x7d0;
/// The display lists' drawers (in the order the game calls them), the last of them hooked.
const LIST_DRAWERS: [u32; 3] = [0x0040_dded, 0x0040_de28, 0x0040_de77];
/// Lays out a background plane's rows for the picture (`ecx` its table of 26 rows: the 8-pixel
/// cell in a ring of 64 and the row's place in the buffer less the sub-cell offset): each row
/// at `camera x × its factor >> 8` plus its offset, the offsets of rows with waves nudged first
/// unless bit 0 of `SCROLL` is set.
const BACKGROUND: u32 = 0x0040_d354;
const BACKGROUND_ROWS: u32 = 26;
/// Makes the level's objects near the camera (each step), in strips chosen by the low two bits
/// of `SCROLL` (a count of the level's drawn frames: the strips are scanned in turn).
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
/// The frame's [`Layout::shift`] (0 with no wide view), set as its scene is drawn.
static SHIFT: AtomicI32 = AtomicI32::new(0);
/// A side picture is being drawn.
static SIDE: AtomicBool = AtomicBool::new(false);

/// What a frame's sides are made of, kept from [`upload`] to [`frame`].
#[derive(Clone)]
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
    /// The status bar, to be moved to the middle (with a shift).
    hud: Option<Hud>,
    /// [`PALETTE`] as the frame is uploaded (6-bit red, green, blue): the colours of entries
    /// the original picture does not show.
    palette: Vec<[u32; 3]>,
}

/// The status bar as drawn over the original picture (its palette entries where it drew, and
/// what lay beneath), and the wide view's column it is moved to.
#[derive(Clone)]
struct Hud {
    bar: Vec<Option<u8>>,
    under: Vec<u8>,
    at: u32,
}

static HUD: Mutex<Option<Hud>> = Mutex::new(None);

static SIDES: Mutex<Option<Sides>> = Mutex::new(None);

/// The last drawn frame's sides and layout, for a frame the game uploads again unchanged.
static DRAWN_SIDES: Mutex<Option<(Layout, Sides)>> = Mutex::new(None);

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

    /// How far the original picture lies right of the wide view's middle (0 within a level,
    /// negative near its start, where the view cannot reach left). The view's world stays where
    /// it is while the camera moves within this, so what is fixed to the screen (the status bar)
    /// and what scrolls with the camera's own factor (background planes) follow the middle
    /// instead: they are laid out as for a picture there, whose camera is the frame's less this.
    fn shift(&self) -> i32 {
        -self.centring(self.original())
    }
}

fn layout(m: Mem) -> Option<Layout> {
    let wide = width();
    let fits = m.ld32(PITCH) >= m.ld32(VIEW_X) + W && m.ld32(BUFFER_HEIGHT) >= m.ld32(VIEW_Y) + H;
    if wide <= W || !fits {
        return None;
    }
    let camera = frame_camera(m);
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
    let forest = FOREST_DRAWN.swap(false, Ordering::Relaxed);
    let lists = LISTS_DRAWN.swap(false, Ordering::Relaxed);
    let l = layout(c.mem());
    let s = if drawn {
        let s = l.map(|l| (l, sides(c, l)));
        DRAWN_SIDES.lock().expect("sides").clone_from(&s);
        s
    } else if forest {
        // The forest's screens (the boar's run, the main menu): as wide as the level's.
        LISTS_DRAWN.store(lists, Ordering::Relaxed);
        if lists {
            note_standing(c.mem());
        }
        let fl = forest_layout(c.mem());
        let s = fl.map(|l| (l, forest_sides(c, l)));
        LISTS_DRAWN.store(false, Ordering::Relaxed);
        DRAWN_SIDES.lock().expect("sides").clone_from(&s);
        s
    } else {
        // The game uploads its picture again without drawing the scene (often, where it runs
        // behind: a slow phone): the same picture as last drawn takes that frame's sides, else
        // every such frame would be the original's width between wide ones (a flicker).
        let m = c.mem();
        DRAWN_SIDES
            .lock()
            .expect("sides")
            .clone()
            // The same picture (and view's width); not the whole layout: with smooth motion
            // the drawn frame's was the blended camera's, a frame shown again sees the game's.
            .filter(|(last, s)| {
                l.is_some_and(|l| l.wide == last.wide) && s.centre == view_columns(m, 0, W)
            })
    };
    trace(c.mem(), drawn, forest, s.as_ref().map(|(l, _)| l.wide));
    LAST.store(
        s.as_ref().map_or(0, |(l, _)| (l.left << 16) | l.right),
        Ordering::Relaxed,
    );
    let m = c.mem();
    *SIDES.lock().expect("sides") = s.map(|(_, mut s)| {
        s.palette = (0..256)
            .map(|i| {
                let e = PALETTE + 16 * i;
                [m.ld32(e), m.ld32(e + 4), m.ld32(e + 8)]
            })
            .collect();
        s
    });
    // Smooth motion's frame is made: its camera served the sides.
    crate::smooth::frame_done();
    // The frame rate's label in the game's font, when its number changed.
    crate::label::frame(c, drawn);
    call_original(c, UPLOAD);
}

/// The last background copied that was not the forest (while it is known): its address, and in
/// how many of its pixels it differs.
static LAST_OTHER: Mutex<(u32, usize)> = Mutex::new((0, 0));

/// The log's line of what a frame got from the wide view (`[wide]`), when that changes: a
/// level's, the forest's, a frame shown again with the last one's sides, or the original's
/// picture, with why (a few lines a screen; on a phone the log is what tells it).
fn trace(m: Mem, drawn: bool, forest: bool, wide: Option<u32>) {
    static LAST_LINE: Mutex<String> = Mutex::new(String::new());
    let kind = match (drawn, forest, wide) {
        (true, _, Some(w)) => format!("a level's, {w} wide"),
        (false, true, Some(w)) => format!("the forest's, {w} wide"),
        // A frame shown again keeps its sides: no change worth a line.
        (false, false, Some(_)) => return,
        (true, _, None) | (false, true, None) => format!(
            "the original's: no room (view {} wide, output {:?}, buffer {} for {}+{})",
            width(),
            rc_platform::render::output_size(),
            m.ld32(PITCH),
            m.ld32(VIEW_X),
            W
        ),
        (false, false, None) => {
            let known = !FOREST.lock().expect("forest").is_empty();
            let (at, differ) = *LAST_OTHER.lock().expect("trace");
            format!(
                "the original's: no scene, forest {} (last other background at {at:#x}, {differ} \
                 pixels apart)",
                if known { "known" } else { "not loaded" }
            )
        }
    };
    static LINES: AtomicU32 = AtomicU32::new(0);
    let mut last = LAST_LINE.lock().expect("trace");
    if *last != kind && LINES.fetch_add(1, Ordering::Relaxed) < 300 {
        rc_runtime::log!("[wide] frame {}: {kind}", rc_platform::frame_number());
        *last = kind;
    }
}

/// The forest's picture as loaded (its 320 × 200 pixels; empty before): a background copied
/// from the same pixels is the forest's. By its content, not its address: where the game's
/// heap puts its pictures differs with what else it holds, and another picture may come where
/// the forest was (the information screens after the main menu).
static FOREST: Mutex<Vec<u8>> = Mutex::new(Vec::new());
/// The frame's background is the forest; it drew its display lists.
static FOREST_DRAWN: AtomicBool = AtomicBool::new(false);
/// The forest's pixels as the frame's background was copied (the game may load the picture
/// again, elsewhere, before the frame is shown).
static FOREST_PIXELS: Mutex<Vec<u8>> = Mutex::new(Vec::new());
static LISTS_DRAWN: AtomicBool = AtomicBool::new(false);

/// A picture loaded: where the forest is, noted.
fn load_picture(c: &mut Cpu) {
    let name = {
        let m = c.mem();
        let mut name = Vec::new();
        let at = c.r[EAX];
        for i in 0..64 {
            match m.ld8(at + i) {
                0 => break,
                b => name.push(b),
            }
        }
        String::from_utf8_lossy(&name).to_ascii_lowercase()
    };
    call_original(c, LOAD_PICTURE);
    let at = c.r[EAX];
    if name == FOREST_FILE && at != 0 {
        let mut px = vec![0; (W * H) as usize];
        c.mem().read(at, &mut px);
        *FOREST.lock().expect("forest") = px;
    }
}

/// A screen's background copied: the forest's noted for the frame.
fn picture_background(c: &mut Cpu) {
    let forest = FOREST.lock().expect("forest");
    if !SIDE.load(Ordering::Relaxed) && !forest.is_empty() {
        let mut px = FOREST_PIXELS.lock().expect("forest");
        px.resize((W * H) as usize, 0);
        c.mem().read(c.r[ESI], &mut px);
        if *px == *forest {
            FOREST_DRAWN.store(true, Ordering::Relaxed);
        } else {
            let differ = px.iter().zip(forest.iter()).filter(|(a, b)| a != b).count();
            *LAST_OTHER.lock().expect("trace") = (c.r[ESI], differ);
        }
    }
    drop(forest);
    call_original(c, PICTURE_BACKGROUND);
}

/// The display lists drawn (the last drawer): noted for the frame.
fn lists_drawn(c: &mut Cpu) {
    if !SIDE.load(Ordering::Relaxed) {
        LISTS_DRAWN.store(true, Ordering::Relaxed);
    }
    call_original(c, LIST_DRAWERS[2]);
}

/// The display lists' entries (20 bytes: x, y, sprite, set, depth) and counts.
const LISTS: [(u32, u32); 3] = [
    (0x0042_dffc, 0x0042_dff0),
    (LIST1, LIST1_COUNT),
    (0x0043_07fc, 0x0042_dff8),
];
/// The rows above the forest's ground (its trees' trunks): no sprites in its left side.
const TREE_ROWS: u32 = 120;
/// Frames a sprite stands in one place beside the picture before it counts as parked.
const PARKED: u32 = 10;

/// The forest's sprites as they stood (list, set, x, y) and for how many frames.
static STANDING: Mutex<Vec<(Spot, u32)>> = Mutex::new(Vec::new());

/// Where a sprite stands: its list, its set, x and y.
type Spot = (usize, u32, i32, i32);

/// Count how long each of the frame's sprites has stood where it is (once a frame).
fn note_standing(m: Mem) {
    let mut standing = STANDING.lock().expect("standing");
    let mut now = Vec::new();
    for (l, &(at, count)) in LISTS.iter().enumerate() {
        for i in 0..m.ld32(count).min(256) {
            let e = at + 20 * i;
            let key = (
                l,
                m.ld32(e + 12) & 0x3fff_ffff,
                m.ld32(e) as i32,
                m.ld32(e + 4) as i32,
            );
            let n = standing.iter().find(|(k, _)| *k == key).map_or(0, |s| s.1);
            now.push((key, n + 1));
        }
    }
    *standing = now;
}

/// The frame's sprites beside the picture that have stood still a while, moved out of the
/// lists' reach for the side drawings (the game's state is put back after them).
fn hide_parked(m: Mem) {
    let standing = STANDING.lock().expect("standing");
    for (l, &(at, count)) in LISTS.iter().enumerate() {
        for i in 0..m.ld32(count).min(256) {
            let e = at + 20 * i;
            let (x, y) = (m.ld32(e) as i32, m.ld32(e + 4) as i32);
            // On the screen: the lists' drawers add 8 (the camera is 0 here).
            let beside = !(0..W as i32).contains(&(x + 8));
            let key = (l, m.ld32(e + 12) & 0x3fff_ffff, x, y);
            let still = standing.iter().any(|(k, n)| *k == key && *n >= PARKED);
            if beside && still {
                m.st32(e, (-30_000i32) as u32);
            }
        }
    }
}

/// The forest's screens: the view as wide as it is, the picture in its middle.
fn forest_layout(m: Mem) -> Option<Layout> {
    let wide = width();
    let fits = m.ld32(PITCH) >= m.ld32(VIEW_X) + W && m.ld32(BUFFER_HEIGHT) >= m.ld32(VIEW_Y) + H;
    if wide <= W || !fits {
        return None;
    }
    let left = (wide - W) / 2;
    Some(Layout {
        wide,
        black_left: 0,
        left,
        right: wide - W - left,
        black_right: 0,
    })
}

/// A column of the forest beside its picture (`x` from its left edge, outside 0..320): the
/// picture mirrored at its edges, trees and ground going on.
fn mirrored(x: i32) -> u32 {
    let w = W as i32;
    let m = if x < 0 {
        -x - 1
    } else if x >= w {
        2 * w - 1 - x
    } else {
        x
    };
    m.clamp(0, w - 1) as u32
}

/// The sides of a forest screen: the picture mirrored, and the sprites (the boar's run) drawn
/// where they are, if the frame drew its lists (the main menu draws none); the game's state as
/// before.
fn forest_sides(c: &mut Cpu, l: Layout) -> Sides {
    let m = c.mem();
    let centre = view_columns(m, 0, W);
    let mut s = Sides {
        centre,
        black_left: 0,
        left: Vec::new(),
        left_w: l.left,
        right: Vec::new(),
        right_w: l.right,
        black_right: 0,
        hud: None,
        palette: Vec::new(),
    };
    let picture = FOREST_PIXELS.lock().expect("forest").clone();
    if picture.len() < (W * H) as usize {
        return s;
    }
    let lists = LISTS_DRAWN.load(Ordering::Relaxed);
    let saved = Saved::take(c);
    SIDE.store(true, Ordering::Relaxed);
    for (width, from) in [(l.left, -(l.left as i32)), (l.right, W as i32)] {
        if width == 0 {
            continue;
        }
        let m = c.mem();
        let (buf, pitch) = (m.ld32(BUFFER), m.ld32(PITCH));
        let (vx, vy) = (m.ld32(VIEW_X), m.ld32(VIEW_Y));
        let mut row = vec![0u8; width as usize];
        for y in 0..H {
            for (i, px) in row.iter_mut().enumerate() {
                *px = picture[(y * W + mirrored(from + i as i32)) as usize];
            }
            m.write(buf + (vy + y) * pitch + vx, &row);
        }
        if lists {
            // Sprites parked beside the picture (done with, walking on the spot where the
            // original does not show them) are moved out of the way.
            hide_parked(c.mem());
            // The sprites at their places (the lists' drawers place them by the camera). The
            // second list's drawer works through it by a pointer and a count, which the loop
            // sets up before it draws (as the boar's loop does): set up again.
            m.st32(CAMERA_X, from as u32);
            m.st32(LIST1_AT, LIST1);
            m.st32(LIST1_LEFT, m.ld32(LIST1_COUNT));
            m.st32(LIST1_DEPTH, LIST1_ALL);
            for d in LIST_DRAWERS {
                call_guest(c, d, &[]);
            }
        }
        let mut side = view_columns(c.mem(), 0, width);
        if from < 0 {
            // The boar leaves along the upper path into the tree at the picture's left edge:
            // the original's edge cuts it in the tree's middle (the trunk stands across the
            // edge, mirrored around it in the side). So above the ground the left side shows
            // the forest only.
            for y in 0..TREE_ROWS as usize {
                let row = &mut side[y * width as usize..(y + 1) * width as usize];
                for (i, px) in row.iter_mut().enumerate() {
                    *px = picture[y * W as usize + mirrored(from + i as i32) as usize];
                }
            }
            s.left = side;
        } else {
            s.right = side;
        }
    }
    SIDE.store(false, Ordering::Relaxed);
    saved.restore(c);
    s
}

/// The last frame's reach left and right (`left << 16 | right`), for the spawner.
static LAST: AtomicU32 = AtomicU32::new(0);

/// The sides of the frame in the buffer as `l` lays them out; the game's state as before.
fn sides(c: &mut Cpu, l: Layout) -> Sides {
    let m = c.mem();
    let camera = frame_camera(m);
    let centre = view_columns(m, 0, W);
    let mut s = Sides {
        centre,
        black_left: l.black_left,
        left: Vec::new(),
        left_w: l.left,
        right: Vec::new(),
        right_w: l.right,
        black_right: l.black_right,
        hud: None,
        palette: Vec::new(),
    };
    let hud = HUD.lock().expect("hud").take();
    if l.shift() != 0 {
        s.hud = hud.map(|h| Hud {
            at: l.centring(0) as u32,
            ..h
        });
    }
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
/// picture's edges, as the low two bits of `SCROLL` (counted up each drawn frame) choose: 0 left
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
    // Each palette entry's colour: as the frame shows it where the original picture has the
    // entry (with the screen's gamma), else from the game's palette (an object or a tile only
    // beside the picture: black before).
    let px = rgba.as_chunks::<4>().0;
    let bpp = rc_hle::ddraw::display_mode().2;
    let mut colour = [[0u8, 0, 0, 255]; 256];
    for (c, &v) in colour.iter_mut().zip(&s.palette) {
        *c = pixel_colour(v, bpp);
    }
    for y in 0..H as usize {
        for x in 0..W as usize {
            colour[usize::from(s.centre[y * W as usize + x])] =
                px[(2 * y) * 2 * W as usize + 2 * x];
        }
    }
    let wide = s.black_left + s.left_w + W + s.right_w + s.black_right;
    let ow = 2 * wide as usize;
    if let Some(hud) = &s.hud {
        // The whole view from its palette entries, the status bar moved.
        let idx = wide_indices(&s, hud, wide);
        let mut out = Vec::with_capacity(ow * 2 * H as usize * 4);
        for row in idx.chunks(wide as usize) {
            for _ in 0..2 {
                for &i in row {
                    let c = i.map_or([0, 0, 0, 255], |i| colour[usize::from(i)]);
                    out.extend_from_slice(&c);
                    out.extend_from_slice(&c);
                }
            }
        }
        return Some((out, ow as u32, 2 * H));
    }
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

/// A palette entry (6-bit red, green, blue) as the screen shows it: in a 16-bit mode as the
/// game converts it (RGB565: red and blue lose their lowest bit) and the screen's pixel is
/// widened, else widened from 6 bits.
/// The colour the screen shows for palette entry `i` of the game's buffer now.
pub fn entry_colour(m: Mem, i: u8) -> [u8; 4] {
    let e = PALETTE + 16 * u32::from(i);
    pixel_colour(
        [m.ld32(e), m.ld32(e + 4), m.ld32(e + 8)],
        rc_hle::ddraw::display_mode().2,
    )
}

/// The game's buffer as its view shows it: for drawing into it and reading it back (the frame
/// rate's label).
pub struct View {
    buf: u32,
    pitch: u32,
    /// The view's top left corner in the buffer (the game's sprites are placed in the buffer's
    /// coordinates: the view's plus this).
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl View {
    pub fn of(m: Mem) -> Option<View> {
        let (buf, pitch) = (m.ld32(BUFFER), m.ld32(PITCH));
        let (x, y, rows) = (m.ld32(VIEW_X), m.ld32(VIEW_Y), m.ld32(BUFFER_HEIGHT));
        (buf != 0 && pitch > x && rows > y).then_some(View {
            buf,
            pitch,
            x,
            y,
            width: pitch - x,
            height: rows - y,
        })
    }

    /// The view's top left `area` (columns, rows) filled with palette entry `fill`.
    pub fn fill(&self, m: Mem, area: (u32, u32), fill: u8) {
        let row = vec![fill; area.0 as usize];
        for r in 0..area.1 {
            m.write(self.buf + (self.y + r) * self.pitch + self.x, &row);
        }
    }

    /// The view's top left `area`, row by row.
    pub fn read(&self, m: Mem, area: (u32, u32)) -> Vec<u8> {
        let mut out = vec![0u8; (area.0 * area.1) as usize];
        for (r, row) in out.chunks_mut(area.0 as usize).enumerate() {
            m.read(self.buf + (self.y + r as u32) * self.pitch + self.x, row);
        }
        out
    }
}

/// The game's data segment, its buffer and the registers, kept to be put back after drawing
/// that must leave no trace.
pub struct Saved {
    data: Vec<u8>,
    buf: u32,
    buffer: Vec<u8>,
    regs: [u32; 8],
}

impl Saved {
    pub fn take(c: &Cpu) -> Saved {
        let m = c.mem();
        let mut data = vec![0u8; (DATA.1 - DATA.0) as usize];
        m.read(DATA.0, &mut data);
        let (buf, size) = (m.ld32(BUFFER), m.ld32(PITCH) * m.ld32(BUFFER_HEIGHT));
        let mut buffer = vec![0u8; size as usize];
        m.read(buf, &mut buffer);
        Saved {
            data,
            buf,
            buffer,
            regs: c.r,
        }
    }

    pub fn restore(self, c: &mut Cpu) {
        c.r = self.regs;
        let m = c.mem();
        m.write(DATA.0, &self.data);
        m.write(self.buf, &self.buffer);
    }
}

fn pixel_colour([r, g, b]: [u32; 3], bpp: u32) -> [u8; 4] {
    let (r, g, b) = (r & 63, g & 63, b & 63);
    if bpp == 16 {
        let (r, b) = (r >> 1, b >> 1);
        [
            ((r << 3) | (r >> 2)) as u8,
            ((g << 2) | (g >> 4)) as u8,
            ((b << 3) | (b >> 2)) as u8,
            255,
        ]
    } else {
        [
            ((r << 2) | (r >> 4)) as u8,
            ((g << 2) | (g >> 4)) as u8,
            ((b << 2) | (b >> 4)) as u8,
            255,
        ]
    }
}

/// The wide view's palette entries (`None` black) for sides with a status bar to move: the
/// sides and the original picture, where the bar still shows in it what lay beneath, then the
/// bar at its column.
fn wide_indices(s: &Sides, hud: &Hud, wide: u32) -> Vec<Option<u8>> {
    let (w, original) = (wide as usize, (s.black_left + s.left_w) as usize);
    let mut out = vec![None; w * H as usize];
    for (y, row) in out.chunks_mut(w).enumerate() {
        let x = s.black_left as usize;
        let lw = s.left_w as usize;
        for (o, &i) in row[x..x + lw].iter_mut().zip(&s.left[y * lw..(y + 1) * lw]) {
            *o = Some(i);
        }
        for x in 0..W as usize {
            let p = y * W as usize + x;
            let i = s.centre[p];
            row[original + x] = Some(if hud.bar[p] == Some(i) {
                hud.under[p]
            } else {
                i
            });
        }
        let (x, rw) = (original + W as usize, s.right_w as usize);
        for (o, &i) in row[x..x + rw]
            .iter_mut()
            .zip(&s.right[y * rw..(y + 1) * rw])
        {
            *o = Some(i);
        }
        for x in 0..W as usize {
            if let Some(i) = hud.bar[y * W as usize + x] {
                row[hud.at as usize + x] = Some(i);
            }
        }
    }
    out
}

/// The scene drawn: the game's frame (not a side drawing's) is a level's.
fn draw_scene(c: &mut Cpu) {
    if SIDE.load(Ordering::Relaxed) {
        return call_original(c, DRAW_SCENE);
    }
    DRAWN.store(true, Ordering::Relaxed);
    let shift = layout(c.mem()).map_or(0, |l| l.shift());
    SHIFT.store(shift, Ordering::Relaxed);
    *HUD.lock().expect("hud") = None;
    call_original(c, DRAW_SCENE);
    // Smooth motion drew it between the logic's steps: the true places back.
    crate::smooth::drawn(c.mem());
}

/// The camera of the frame being made: the smooth motion's, or the game's.
fn frame_camera(m: Mem) -> i32 {
    crate::smooth::frame_camera().unwrap_or(m.ld32(CAMERA_X) as i32)
}

/// The status bar is being drawn to find where it draws.
static CAPTURING: AtomicBool = AtomicBool::new(false);

/// The status bar: skipped in a side drawing; with a shift, where it draws found first (drawn
/// over black and over white, the game's data and buffer put back after each), to be moved to
/// the middle ([`frame`]), then drawn as the game draws it.
fn status_bar(c: &mut Cpu) {
    // Immortality (the game's debug switch, the developer's OPTIONS): the game blinks the
    // energy bars, drawing them when bit 2 of the drawn frames' count is set, which flickers at
    // any frame rate but its own; they are left out instead.
    let m = c.mem();
    if m.ld32(crate::developer::IMMORTAL) != 0 {
        let count = m.ld32(SCROLL);
        m.st32(SCROLL, count & !4);
        status_bar_drawn(c);
        c.mem().st32(SCROLL, count);
    } else {
        status_bar_drawn(c);
    }
}

/// The status bar as the game draws it (see [`status_bar`]).
fn status_bar_drawn(c: &mut Cpu) {
    if SIDE.load(Ordering::Relaxed) {
        return not_beside(c, STATUS_BAR);
    }
    if CAPTURING.load(Ordering::Relaxed) || SHIFT.load(Ordering::Relaxed) == 0 {
        return call_original(c, STATUS_BAR);
    }
    CAPTURING.store(true, Ordering::Relaxed);
    let m = c.mem();
    let mut data = vec![0u8; (DATA.1 - DATA.0) as usize];
    m.read(DATA.0, &mut data);
    let (buf, size) = (m.ld32(BUFFER), m.ld32(PITCH) * m.ld32(BUFFER_HEIGHT));
    let mut buffer = vec![0u8; size as usize];
    m.read(buf, &mut buffer);
    let under = view_columns(m, 0, W);
    let regs = c.r;
    let over = |c: &mut Cpu, fill: u8| {
        let m = c.mem();
        let (pitch, vx, vy) = (m.ld32(PITCH), m.ld32(VIEW_X), m.ld32(VIEW_Y));
        let row = [fill; W as usize];
        for y in 0..H {
            m.write(buf + (vy + y) * pitch + vx, &row);
        }
        call_guest(c, STATUS_BAR, &[]);
        let drawn = view_columns(c.mem(), 0, W);
        c.r = regs;
        let m = c.mem();
        m.write(DATA.0, &data);
        m.write(buf, &buffer);
        drawn
    };
    let (black, white) = (over(c, 0), over(c, 0xff));
    CAPTURING.store(false, Ordering::Relaxed);
    *HUD.lock().expect("hud") = Some(Hud {
        bar: bar_pixels(&black, &white),
        under,
        at: 0,
    });
    call_original(c, STATUS_BAR);
}

/// Where a picture drawn over black (0) and over white (255) drew, and what.
fn bar_pixels(black: &[u8], white: &[u8]) -> Vec<Option<u8>> {
    black
        .iter()
        .zip(white)
        .map(|(&b, &w)| match (b, w) {
            (0, 0xff) => None,
            (_, 0xff) => Some(b),
            _ => Some(w),
        })
        .collect()
}

/// A background plane in a side drawing: its rows as the picture has them (the frame's camera,
/// the waves as they are), moved by the side's offset. Its rows scroll slower or faster than the
/// camera (parallax), so with the camera moved instead they would not meet the picture's.
///
/// With a shift ([`Layout::shift`]: near a level's start or end) the rows of every drawing,
/// the original picture's too, are laid out for the picture in the wide view's middle and
/// moved from there: the planes then stay still while the view's world does, as the camera
/// moves within the shift.
fn background(c: &mut Cpu) {
    let side = SIDE.load(Ordering::Relaxed);
    let shift = SHIFT.load(Ordering::Relaxed);
    if !side && shift == 0 {
        return call_original(c, BACKGROUND);
    }
    let table = c.r[ECX];
    let m = c.mem();
    let (camera, scroll) = (m.ld32(CAMERA_X), m.ld32(SCROLL));
    let (frame_camera, offset) = if side {
        (
            FRAME_CAMERA.load(Ordering::Relaxed),
            SIDE_OFFSET.load(Ordering::Relaxed) as i32,
        )
    } else {
        (camera, 0)
    };
    m.st32(CAMERA_X, frame_camera.wrapping_add_signed(-shift));
    if side {
        // The waves are nudged once a frame, by the original picture's drawing.
        m.st32(SCROLL, scroll | 1);
    }
    call_original(c, BACKGROUND);
    let m = c.mem();
    m.st32(SCROLL, scroll);
    m.st32(CAMERA_X, camera);
    let offset = offset + shift;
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
    hook(STATUS_BAR, status_bar);
    hook(SPAWNER, spawner);
    hook(BACKGROUND, background);
    hook(LOAD_PICTURE, load_picture);
    hook(PICTURE_BACKGROUND, picture_background);
    hook(LIST_DRAWERS[2], lists_drawn);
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
    fn near_a_levels_start_the_middle_leads() {
        // 474 wide at a level's start: the original picture at column 2 (the right side
        // reaches 150, 2 black beside), 75 left of the middle; the camera moved 30 in: 47.
        let at = |camera| {
            let (black_left, left, right, black_right) = reach(154, camera, 5000);
            Layout {
                wide: 474,
                black_left,
                left,
                right,
                black_right,
            }
        };
        assert_eq!(at(0).shift(), -75);
        assert_eq!(at(30).shift(), -47);
        assert_eq!(at(77).shift(), 0);
        assert_eq!(at(2000).shift(), 0);
        // At its end: right of the middle (a side reaches 150 at most, 2 black beyond).
        assert_eq!(at(5000 - 320).shift(), 75);
        // The middle's picture: the frame's camera less the shift, the same at each.
        assert_eq!(30 - at(30).shift(), 50 - at(50).shift());
        // A level narrower than the view: in the middle.
        assert_eq!(
            {
                let (black_left, left, right, black_right) = reach(154, 0, 320);
                Layout {
                    wide: 474,
                    black_left,
                    left,
                    right,
                    black_right,
                }
            }
            .shift(),
            0
        );
    }

    #[test]
    fn the_bar_is_found_and_moved() {
        // Drawn over black and white: nothing, its colour 7, black (0), white (255).
        assert_eq!(
            bar_pixels(&[0, 7, 0, 255], &[255, 7, 0, 255]),
            vec![None, Some(7), Some(0), Some(255)]
        );
        // A view 4 wider than the picture, the picture at column 0, the bar moved to column 2.
        let n = (W * H) as usize;
        let mut centre = vec![1u8; n];
        let mut bar = vec![None; n];
        bar[0] = Some(9);
        bar[1] = Some(9);
        centre[0] = 9; // the bar as drawn
        centre[1] = 5; // drawn over by an overlay
        let s = Sides {
            centre,
            black_left: 0,
            left: Vec::new(),
            left_w: 0,
            right: vec![3; 4 * H as usize],
            right_w: 4,
            black_right: 0,
            hud: None,
            palette: Vec::new(),
        };
        let hud = Hud {
            bar,
            under: vec![2; n],
            at: 2,
        };
        let v = wide_indices(&s, &hud, W + 4);
        assert_eq!(&v[..5], &[Some(2), Some(5), Some(9), Some(9), Some(1)]);
        assert_eq!(&v[W as usize..W as usize + 4], &[Some(3); 4]);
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
