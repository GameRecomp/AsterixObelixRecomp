// SPDX-License-Identifier: MIT
//! Smooth motion (`interpolate` in the settings, on by default): a level drawn at the moment it
//! is shown, between the game's logic steps, not at the last one.
//!
//! The game's logic runs in steps of 9 1/3 ms (3 for every 2 ticks of its 14 ms clock, so a
//! tick brings one step or two in turn), and it draws after them: shown at 60 or 144 frames a
//! second, the picture advances by uneven amounts. Here every step's result is kept (the camera,
//! and each object's and player's kind and place in the level), and a
//! frame is drawn at the game's time when it last read its clock (once a frame), less two steps
//! (19 ms: the steps come one or two per tick, so the time always lies between two kept steps):
//! the places and the camera blended from the earlier step's by how far the time is between
//! them. The game makes its display lists from the objects once a frame, after its steps
//! (`PLAYER_SPRITES`, then the objects'): the blended places are put in before, and the true
//! ones back after the scene is drawn.
//!
//! An object is the same in both steps when its slot holds the same kind, a player while it
//! plays; a new one, and one or a camera that jumps, are drawn where they are. Places are whole pixels: a moving object is
//! placed by its distance from the camera, so the player who scrolls with it keeps still on the
//! screen; a still one where it stands, so it keeps to the tiles. Menus over a level are drawn
//! as they are.
//!
//! What is changed for a frame is put back before the game goes on; the game's state is only
//! read. Addresses are of the one supported executable; docs/RESEARCH.md ("The level's loop").

use rc_runtime::cpu::ECX;
use rc_runtime::dispatch::{call_original, hook, on_point};
use rc_runtime::mem::Mem;
use rc_runtime::Cpu;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// The level loop's step: a patch point before each (`ecx` the steps left, this one included).
pub const STEP: u32 = 0x0040_e628;
/// After the steps, the players' sprites put in the display lists; the objects' follow
/// (`0x418548`), then the scene is drawn.
pub const PLAYER_SPRITES: u32 = 0x0041_3e50;
/// Ticks since the level started, the milliseconds past the last one, and the steps the logic
/// has reached (ticks × 3 / 2).
const TICKS: u32 = 0x0042_ab7e;
const REMAINDER: u32 = 0x0042_90d9;
const DONE: u32 = 0x0042_c221;
const CAMERA_X: u32 = 0x0043_1c04;
const CAMERA_Y: u32 = 0x0043_1c08;
/// The two players and the 64 object slots: the kind at +0 (-1 free), x at +6, y at +0xc
/// (whole pixels; their fractions at +4 and +0xa); a player's depth at +0x3c (its y, stored
/// when its sprite is put in the list).
const PLAYERS: [u32; 2] = [0x0043_30ac, 0x0043_3160];
const OBJECTS: u32 = 0x0043_5d08;
const SLOTS: u32 = 64;
const SLOT: u32 = 0x94;

fn things() -> impl Iterator<Item = u32> {
    PLAYERS
        .into_iter()
        .chain((0..SLOTS).map(|i| OBJECTS + i * SLOT))
}

/// A step's result: its number, the camera, and each player's and object's kind and place.
#[derive(Clone, Debug, PartialEq)]
struct State {
    step: u32,
    camera: (i32, i32),
    things: Vec<(u32, i32, i32)>,
}

fn read(m: Mem, step: u32) -> State {
    State {
        step,
        camera: (m.ld32(CAMERA_X) as i32, m.ld32(CAMERA_Y) as i32),
        things: things()
            .map(|a| (m.ld32(a), m.ld32(a + 6) as i32, m.ld32(a + 0xc) as i32))
            .collect(),
    }
}

/// The last steps' results, oldest first.
static KEPT: Mutex<VecDeque<State>> = Mutex::new(VecDeque::new());
static ON: AtomicBool = AtomicBool::new(true);
/// A menu is shown over the level.
static MENU: AtomicBool = AtomicBool::new(false);

pub fn set_enabled(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

pub fn set_menu(open: bool) {
    MENU.store(open, Ordering::Relaxed);
}

/// Rewind shows the frames gone back to: drawn as they were, not between steps (the steps kept
/// are the ones rewound past), and the frame's blended camera dropped, or the wide view's sides
/// would be drawn with it beside the restored picture (a seam at its edges).
static REWINDING: AtomicBool = AtomicBool::new(false);

pub fn set_rewinding(on: bool) {
    REWINDING.store(on, Ordering::Relaxed);
    if on {
        *FRAME.lock().expect("frame") = None;
    }
}

/// Keep a step's result; one kept already for that step stays unless `replace` (the one after
/// the frame's steps, the step's true end).
fn keep(s: State, replace: bool) {
    let mut k = KEPT.lock().expect("kept");
    // A new level (or the game's clock reset after the pause menu): the old steps go.
    if k.back().is_some_and(|b| b.step > s.step + 8) {
        k.clear();
    }
    if k.iter().any(|x| x.step == s.step) {
        if !replace {
            return;
        }
        k.retain(|x| x.step != s.step);
    }
    // The frame's newest step: any kept beyond it are from before a rewind set the game back.
    if replace {
        k.retain(|x| x.step < s.step);
    }
    k.push_back(s);
    while k.len() > 8 {
        k.pop_front();
    }
}

/// Before each step: the last step's result kept.
fn step(c: &mut Cpu) {
    let m = c.mem();
    let step = m.ld32(DONE).wrapping_sub(c.r[ECX]);
    keep(read(m, step), false);
}

/// How far behind the game's time the picture is drawn, in steps.
const LAG: f64 = 2.0;
/// Farther than this between two steps (pixels), an object or the camera jumped.
const JUMP: i32 = 48;

/// A frame's blend: the camera, and the places to put objects at (address, x, y).
#[derive(Debug, PartialEq)]
struct Blend {
    camera: (i32, i32),
    places: Vec<(u32, i32, i32)>,
}

/// What the blend replaced: the camera, and each moved thing's place (bytes +4 to +0x10) and
/// a player's depth.
struct Saved {
    camera: (u32, u32),
    places: Vec<(u32, [u8; 12], u32)>,
}

/// The frame being made: its blend's camera (for the wide view's sides) and what to put back.
static FRAME: Mutex<Option<((i32, i32), Saved)>> = Mutex::new(None);

/// The players' sprites about to be listed: the blend put in for this frame.
fn player_sprites(c: &mut Cpu) {
    let m = c.mem();
    if let Some(b) = blend_now(m) {
        let saved = Saved {
            camera: (m.ld32(CAMERA_X), m.ld32(CAMERA_Y)),
            places: b
                .places
                .iter()
                .map(|&(a, _, _)| {
                    let mut bytes = [0u8; 12];
                    m.read(a + 4, &mut bytes);
                    (a, bytes, m.ld32(a + 0x3c))
                })
                .collect(),
        };
        m.st32(CAMERA_X, b.camera.0 as u32);
        m.st32(CAMERA_Y, b.camera.1 as u32);
        for &(a, x, y) in &b.places {
            m.st32(a + 6, x as u32);
            m.st32(a + 0xc, y as u32);
        }
        *FRAME.lock().expect("frame") = Some((b.camera, saved));
    }
    call_original(c, PLAYER_SPRITES);
}

/// The scene drawn: the true places back (the display lists keep the blend's).
pub fn drawn(m: Mem) {
    let mut f = FRAME.lock().expect("frame");
    if let Some((_, saved)) = f.as_mut() {
        m.st32(CAMERA_X, saved.camera.0);
        m.st32(CAMERA_Y, saved.camera.1);
        for (a, bytes, depth) in saved.places.drain(..) {
            m.write(a + 4, &bytes);
            if PLAYERS.contains(&a) {
                m.st32(a + 0x3c, depth);
            }
        }
    }
}

/// The camera the frame being made was drawn with, if smooth motion moved it.
pub fn frame_camera() -> Option<i32> {
    FRAME.lock().expect("frame").as_ref().map(|f| f.0 .0)
}

/// The frame is made (handed to DirectDraw).
pub fn frame_done() {
    *FRAME.lock().expect("frame") = None;
}

/// The blend for the frame the level's loop is making now.
fn blend_now(m: Mem) -> Option<Blend> {
    if !ON.load(Ordering::Relaxed)
        || MENU.load(Ordering::Relaxed)
        || REWINDING.load(Ordering::Relaxed)
    {
        return None;
    }
    let done = m.ld32(DONE);
    keep(read(m, done), true);
    // The game's time when it last read its clock (once a frame, before its steps were
    // decided): at most two steps past the last one, and as even as the frames.
    let ms = f64::from(m.ld32(TICKS)) * 14.0 + f64::from(m.ld32(REMAINDER));
    let at = (ms * 3.0 / 28.0 - LAG).min(f64::from(done));
    let k = at.floor();
    let f = at - k;
    let kept = KEPT.lock().expect("kept");
    let find = |step: f64| kept.iter().find(|s| f64::from(s.step) == step);
    let (a, b) = (find(k)?, find(k + 1.0)?);
    let blend = blend(a, b, f);
    if traced() {
        rc_runtime::log!(
            "[smooth] {} ms: step {done}, drawn at {at:.2}, camera {} drawn at {}, {} moved",
            rc_runtime::clock::ticks_ms(),
            m.ld32(CAMERA_X) as i32,
            blend.camera.0,
            blend.places.len()
        );
    }
    Some(blend)
}

/// `RC_TRACE=smooth`: each frame's time, step and camera, the game's and as drawn.
fn traced() -> bool {
    static T: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *T.get_or_init(|| rc_runtime::host::env("RC_TRACE").is_some_and(|v| v.contains("smooth")))
}

/// `b` drawn `f` of the way from `a` (0 at `a`, 1 at `b`): the camera, and the places of the
/// things that moved and are the same in both.
fn blend(a: &State, b: &State, f: f64) -> Blend {
    let lerp = |p: i32, q: i32| f64::from(p) + (f64::from(q) - f64::from(p)) * f;
    let jumped =
        |p: (i32, i32), q: (i32, i32)| (q.0 - p.0).abs() > JUMP || (q.1 - p.1).abs() > JUMP;
    let camera = if jumped(a.camera, b.camera) {
        (f64::from(b.camera.0), f64::from(b.camera.1))
    } else {
        (lerp(a.camera.0, b.camera.0), lerp(a.camera.1, b.camera.1))
    };
    let cam = (camera.0.round() as i32, camera.1.round() as i32);
    let places = things()
        .zip(a.things.iter().zip(&b.things))
        .filter_map(|(addr, (&(ka, xa, ya), &(kb, xb, yb)))| {
            // A player is the same while it plays (its first field is its state, which changes
            // as it moves); an object while its slot holds the same kind.
            let player = PLAYERS.contains(&addr);
            let alive = ka != u32::MAX && kb != u32::MAX;
            let same = alive && (player || ka == kb) && !jumped((xa, ya), (xb, yb));
            if !same || (xa, ya) == (xb, yb) {
                return None;
            }
            // Moving: by its distance from the camera.
            let x = cam.0 + (lerp(xa, xb) - camera.0).round() as i32;
            let y = cam.1 + (lerp(ya, yb) - camera.1).round() as i32;
            ((x, y) != (xb, yb)).then_some((addr, x, y))
        })
        .collect();
    Blend {
        camera: cam,
        places,
    }
}

pub fn register() {
    on_point(STEP, step);
    hook(PLAYER_SPRITES, player_sprites);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(step: u32, camera: (i32, i32), things: &[(u32, i32, i32)]) -> State {
        let mut t = vec![(u32::MAX, 0, 0); 2 + SLOTS as usize];
        t[..things.len()].copy_from_slice(things);
        State {
            step,
            camera,
            things: t,
        }
    }

    #[test]
    fn the_camera_and_moving_things_are_blended() {
        // The camera 100 → 104, the player with it 260 → 264, a still bonus at 300, an enemy
        // 400 → 396.
        let a = state(
            1,
            (100, 50),
            &[(1, 260, 150), (0, 0, 0), (9, 300, 120), (5, 400, 150)],
        );
        let b = state(
            2,
            (104, 50),
            &[(1, 264, 150), (0, 0, 0), (9, 300, 120), (5, 396, 150)],
        );
        let blend = blend(&a, &b, 0.5);
        assert_eq!(blend.camera, (102, 50));
        let objects = |i: u32| OBJECTS + i * SLOT;
        // The player keeps 160 from the camera; the bonus stays; the enemy halfway.
        assert_eq!(
            blend.places,
            vec![(PLAYERS[0], 262, 150), (objects(1), 398, 150)]
        );
        // At the later step itself, nothing to move.
        assert!(super::blend(&a, &b, 1.0).places.is_empty());
    }

    #[test]
    fn jumps_and_newcomers_are_not_blended() {
        // The camera jumps (a respawn); a slot taken by another kind; a thing that jumps.
        let a = state(1, (0, 0), &[(1, 10, 10), (0, 0, 0), (3, 50, 50), (4, 0, 0)]);
        let b = state(
            2,
            (500, 0),
            &[(1, 100, 10), (0, 0, 0), (7, 60, 50), (4, 2, 0)],
        );
        let blend = blend(&a, &b, 0.5);
        assert_eq!(blend.camera, (500, 0));
        // Only the slow mover: by its distance from the (jumped) camera.
        assert_eq!(blend.places, vec![(OBJECTS + SLOT, 1, 0)]);
    }
}
