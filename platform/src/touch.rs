// SPDX-License-Identifier: MIT
//! The on-screen controls (the setting `touch`: auto, on, off): where they are on the screen,
//! which keys the fingers hold, and their picture. The screen is the whole window (or the
//! browser's page), not only the game's picture: where the picture leaves black bars beside or
//! below it (the original's proportions in a wider window, a phone held upright), the controls
//! are there, off the game. Independent of SDL: the window and the browser's player both hand
//! fingers in ([`finger`], in the screen's pixels) and draw the picture over everything
//! ([`overlay`], again only when [`overlay_key`] changes).
//!
//! The controls press the game's own keys, so they work wherever the keyboard does (its menus,
//! the pause menu, a level): a pad at the bottom left (the arrows), jump (V), punch (B) and run
//! (C) at the bottom right, OK (Enter) at the bottom in the middle, the menu (Esc) at the top
//! right and left of it fast forward and rewind ([`crate::controls`]), each when its setting
//! allows it (the status bar is at the top left). With `auto` they show once the screen is touched, and hide again when the mouse
//! is used.

use std::collections::BTreeMap;
use std::sync::Mutex;

/// The setting `touch`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// Shown once a finger touches the screen.
    #[default]
    Auto,
    On,
    Off,
}

/// What a control does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// The arrows, by the finger's direction from the middle.
    Pad,
    /// A key: its scan code (set 1) and virtual key.
    Key(u8, u32),
    Rewind,
    FastForward,
}

/// A control: a circle in the frame's pixels, what it does and what it shows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Control {
    pub x: f32,
    pub y: f32,
    pub r: f32,
    pub action: Action,
    pub symbol: Symbol,
}

/// What a control shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Symbol {
    Pad,
    /// Jump: a chevron up.
    Up,
    /// Punch: a filled dot.
    Dot,
    /// Run: two chevrons to the right.
    Run,
    /// OK: a tick.
    Tick,
    /// The menu: two bars.
    Pause,
    /// Rewind and fast forward: two triangles to the left or to the right.
    Back,
    Forward,
}

const UP: (u8, u32) = (0x48, 0x26);
const DOWN: (u8, u32) = (0x50, 0x28);
const LEFT: (u8, u32) = (0x4b, 0x25);
const RIGHT: (u8, u32) = (0x4d, 0x27);
const JUMP: (u8, u32) = (0x2f, 0x56); // V
const PUNCH: (u8, u32) = (0x30, 0x42); // B
const RUN: (u8, u32) = (0x2e, 0x43); // C
const ENTER: (u8, u32) = (0x1c, 0x0d);
const ESC: (u8, u32) = (0x01, 0x1b);

/// The controls on a `w` × `h` frame (rewind and fast forward when allowed).
pub fn layout(w: f32, h: f32, rewind: bool, fast_forward: bool) -> Vec<Control> {
    let u = h.min(w) / 8.0;
    let c = |x: f32, y: f32, r: f32, action: Action, symbol: Symbol| Control {
        x,
        y,
        r,
        action,
        symbol,
    };
    let key = |k: (u8, u32)| Action::Key(k.0, k.1);
    let mut v = vec![
        c(2.0 * u, h - 2.2 * u, 1.5 * u, Action::Pad, Symbol::Pad),
        c(w - 1.3 * u, h - 1.5 * u, 0.75 * u, key(JUMP), Symbol::Up),
        c(w - 3.1 * u, h - 1.3 * u, 0.75 * u, key(PUNCH), Symbol::Dot),
        c(w - 2.0 * u, h - 3.2 * u, 0.75 * u, key(RUN), Symbol::Run),
        c(w / 2.0, h - 0.7 * u, 0.5 * u, key(ENTER), Symbol::Tick),
        c(w - 1.2 * u, 1.2 * u, 0.5 * u, key(ESC), Symbol::Pause),
    ];
    // Left of the menu (the status bar is at the top left).
    let mut x = w - 2.7 * u;
    if fast_forward {
        v.push(c(x, 1.2 * u, 0.5 * u, Action::FastForward, Symbol::Forward));
        x -= 1.5 * u;
    }
    if rewind {
        v.push(c(x, 1.2 * u, 0.5 * u, Action::Rewind, Symbol::Back));
    }
    v
}

/// The pad's arrows for a finger at (x, y): eight directions, its rim a little larger to the
/// touch than drawn (a thumb sliding off keeps walking), nothing in its very middle.
fn pad_keys(c: &Control, x: f32, y: f32) -> Vec<(u8, u32)> {
    let (dx, dy) = (x - c.x, y - c.y);
    let d = (dx * dx + dy * dy).sqrt();
    if d > c.r * 1.4 || d < c.r * 0.2 {
        return Vec::new();
    }
    let a = dy.atan2(dx).to_degrees(); // 0 right, 90 down
    let mut k = Vec::new();
    if (-67.5..=67.5).contains(&a) {
        k.push(RIGHT);
    }
    if !(-112.5..=112.5).contains(&a) {
        k.push(LEFT);
    }
    if (22.5..=157.5).contains(&a) {
        k.push(DOWN);
    }
    if (-157.5..=-22.5).contains(&a) {
        k.push(UP);
    }
    k
}

/// The control a finger at (x, y) is on (the pad reaching a little further, the others a
/// little larger to the touch than drawn).
pub fn hit(controls: &[Control], x: f32, y: f32) -> Option<&Control> {
    controls.iter().find(|c| {
        let d = ((x - c.x).powi(2) + (y - c.y).powi(2)).sqrt();
        d <= c.r * if c.action == Action::Pad { 1.4 } else { 1.2 }
    })
}

/// What the fingers on `controls` hold: the keys, rewind, fast forward.
pub fn held(controls: &[Control], fingers: &[(f32, f32)]) -> (Vec<(u8, u32)>, bool, bool) {
    let mut keys = Vec::new();
    let (mut rewind, mut ff) = (false, false);
    for &(x, y) in fingers {
        match hit(controls, x, y).map(|c| (c, c.action)) {
            Some((c, Action::Pad)) => keys.extend(pad_keys(c, x, y)),
            Some((_, Action::Key(s, v))) => keys.push((s, v)),
            Some((_, Action::Rewind)) => rewind = true,
            Some((_, Action::FastForward)) => ff = true,
            None => {}
        }
    }
    keys.sort_unstable();
    keys.dedup();
    (keys, rewind, ff)
}

struct State {
    mode: Mode,
    used: bool,
    /// The screen's size (the window's pixels, the page's; 640 × 400, the doubled frame, in
    /// scripted runs without one): the controls' and the fingers' coordinates.
    frame: (u32, u32),
    /// The fingers on a control: id → position on the screen.
    fingers: BTreeMap<u64, (f32, f32)>,
    /// The keys held down now.
    keys: Vec<(u8, u32)>,
    /// The key the pause button presses while it is held: a gamepad's Start's
    /// (`pad::start_key`: Esc in a level, Enter elsewhere, where Esc would end the game).
    pause_as: Option<(u8, u32)>,
}

static STATE: Mutex<State> = Mutex::new(State {
    mode: Mode::Auto,
    used: false,
    frame: (640, 400),
    fingers: BTreeMap::new(),
    pause_as: None,
    keys: Vec::new(),
});

/// The setting `touch`.
pub fn set_mode(mode: Mode) {
    let mut s = STATE.lock().expect("touch");
    s.mode = mode;
    if mode == Mode::Off {
        release(&mut s);
    }
}

/// The controls are shown: on, or auto and the screen touched.
pub fn shown() -> bool {
    let s = STATE.lock().expect("touch");
    s.mode == Mode::On || (s.mode == Mode::Auto && s.used)
}

/// The mouse was used (auto: the controls hide) or the screen touched.
pub fn set_used(on: bool) {
    let mut s = STATE.lock().expect("touch");
    s.used = on;
    if !on {
        release(&mut s);
    }
}

/// The screen's size the controls are laid out on.
pub fn screen() -> (u32, u32) {
    STATE.lock().expect("touch").frame
}

/// The screen's size (the controls' and the fingers' coordinates).
pub fn set_frame(w: u32, h: u32) {
    STATE.lock().expect("touch").frame = (w.max(1), h.max(1));
}

fn controls(frame: (u32, u32)) -> Vec<Control> {
    layout(
        frame.0 as f32,
        frame.1 as f32,
        crate::controls::rewind_enabled(),
        crate::controls::fast_forward_enabled(),
    )
}

/// Let go of everything held.
fn release(s: &mut State) {
    s.fingers.clear();
    update(s);
}

/// The keys, rewind and fast forward as the fingers hold them now: what changed handed on.
fn update(s: &mut State) {
    let fingers: Vec<(f32, f32)> = s.fingers.values().copied().collect();
    let (keys, rewind, ff) = held(&controls(s.frame), &fingers);
    // The pause button as Start: the key chosen when it went down, kept while it is held.
    let pause = if keys.contains(&ESC) {
        *s.pause_as
            .get_or_insert_with(|| crate::pad::start_key().unwrap_or(ESC))
    } else {
        s.pause_as = None;
        ESC
    };
    let keys: Vec<(u8, u32)> = keys
        .into_iter()
        .map(|k| if k == ESC { pause } else { k })
        .collect();
    for &(scan, vk) in s.keys.iter().filter(|k| !keys.contains(k)) {
        crate::input(crate::Input::Key {
            scan,
            vk,
            down: false,
            repeat: false,
        });
    }
    for &(scan, vk) in keys.iter().filter(|k| !s.keys.contains(k)) {
        crate::input(crate::Input::Key {
            scan,
            vk,
            down: true,
            repeat: false,
        });
    }
    s.keys = keys;
    crate::controls::hold_rewind(crate::controls::TOUCH, rewind);
    crate::controls::hold_fast_forward(crate::controls::TOUCH, ff);
}

/// A finger `id` put down (phase 0), moved (1) or lifted (2) at (x, y) in the frame's pixels.
/// True when the controls took it (it began on one of them).
pub fn finger(id: u64, phase: u32, x: f32, y: f32) -> bool {
    let mut s = STATE.lock().expect("touch");
    if s.mode == Mode::Off {
        return false;
    }
    if phase == 0 && !s.used {
        s.used = true;
    }
    if phase == 0 {
        // Played by touch: the device vibrates for the game's rumble, not the gamepads.
        crate::rumble::set_by_touch(true);
    }
    let on_control = hit(&controls(s.frame), x, y).is_some();
    let taken = match phase {
        0 if on_control => {
            s.fingers.insert(id, (x, y));
            true
        }
        1 if s.fingers.contains_key(&id) => {
            s.fingers.insert(id, (x, y));
            true
        }
        2 => s.fingers.remove(&id).is_some(),
        _ => false,
    };
    if taken {
        update(&mut s);
    }
    taken
}

/// What the controls' picture for a `w` × `h` screen shows now (none when hidden): it changes
/// with the size and the controls held, so the picture is made again only then.
pub fn overlay_key(w: u32, h: u32) -> Option<u64> {
    if !shown() {
        return None;
    }
    let (fingers, keys) = {
        let s = STATE.lock().expect("touch");
        (
            s.fingers.values().copied().collect::<Vec<_>>(),
            s.keys.clone(),
        )
    };
    let list = controls((w, h));
    let mut key = 0xcbf2_9ce4_8422_2325u64 ^ (u64::from(w) << 32 | u64::from(h));
    for (i, c) in list.iter().enumerate() {
        let on = fingers
            .iter()
            .any(|&(x, y)| hit(&list, x, y).is_some_and(|h| h == c))
            || matches!(c.action, Action::Key(s, v) if keys.contains(&(s, v)));
        key = (key ^ (i as u64 * 2 + u64::from(on))).wrapping_mul(0x0100_0000_01b3);
    }
    Some(key | 1)
}

/// The controls' picture for a `w` × `h` screen, RGBA with alpha (none when hidden): the
/// controls held now drawn brighter.
pub fn overlay(w: u32, h: u32) -> Option<Vec<u8>> {
    if !shown() {
        return None;
    }
    let (fingers, keys) = {
        let s = STATE.lock().expect("touch");
        (
            s.fingers.values().copied().collect::<Vec<_>>(),
            s.keys.clone(),
        )
    };
    let list = controls((w, h));
    let pressed: Vec<bool> = list
        .iter()
        .map(|c| {
            fingers
                .iter()
                .any(|&(x, y)| hit(&list, x, y).is_some_and(|h| h == c))
                || matches!(c.action, Action::Key(s, v) if keys.contains(&(s, v)))
        })
        .collect();
    let mut out = vec![0u8; (w * h * 4) as usize];
    for (c, &on) in list.iter().zip(&pressed) {
        draw(&mut out, w, h, c, on);
    }
    Some(out)
}

/// Blend `over` (RGBA with alpha) onto `frame` (RGBA), both `w` × `h`.
pub fn blend(frame: &mut [u8], over: &[u8]) {
    for (f, o) in frame
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(over.as_chunks::<4>().0)
    {
        let a = u32::from(o[3]);
        if a == 0 {
            continue;
        }
        for i in 0..3 {
            f[i] = ((u32::from(f[i]) * (255 - a) + u32::from(o[i]) * a) / 255) as u8;
        }
    }
}

/// How much of the symbol covers a point (dx, dy) of a control of radius r (0 to 1).
fn symbol_at(s: Symbol, dx: f32, dy: f32, r: f32) -> bool {
    let (x, y) = (dx / r, dy / r);
    // A triangle pointing in x's direction `dir` (1 right, -1 left) with its tip at `tip`.
    let triangle = |tip: f32, dir: f32, x: f32, y: f32| {
        let back = tip - dir * 0.45;
        let along = (x - back) * dir;
        (0.0..=0.45).contains(&along) && y.abs() <= 0.35 * (1.0 - along / 0.45)
    };
    // A chevron pointing up: its tip at the top (y grows downwards).
    let chevron_up = |x: f32, y: f32| {
        let d = (y - x.abs() * 0.9 + 0.2).abs();
        d <= 0.12 && x.abs() <= 0.45
    };
    match s {
        Symbol::Pad => {
            // Four small triangles at the rim, pointing out.
            let t = |a: f32, b: f32| triangle(0.85, 1.0, a, b * 1.6) && a > 0.5;
            t(x, y) || t(-x, y) || t(y, x) || t(-y, x)
        }
        Symbol::Up => chevron_up(x, y),
        Symbol::Dot => x * x + y * y <= 0.3 * 0.3,
        Symbol::Run => {
            let ch = |x: f32, y: f32| chevron_up(y, -x);
            ch(x + 0.2, y) || ch(x - 0.2, y)
        }
        Symbol::Tick => {
            // Two strokes: down to the right, then up to the right.
            let seg = |(ax, ay): (f32, f32), (bx, by): (f32, f32)| {
                let (vx, vy) = (bx - ax, by - ay);
                let t = (((x - ax) * vx + (y - ay) * vy) / (vx * vx + vy * vy)).clamp(0.0, 1.0);
                ((x - ax - t * vx).powi(2) + (y - ay - t * vy).powi(2)).sqrt() <= 0.1
            };
            seg((-0.4, 0.0), (-0.1, 0.3)) || seg((-0.1, 0.3), (0.45, -0.3))
        }
        Symbol::Pause => (x.abs() - 0.2).abs() <= 0.1 && y.abs() <= 0.4,
        Symbol::Back => triangle(-0.45, -1.0, x, y) || triangle(0.0, -1.0, x, y),
        Symbol::Forward => triangle(0.45, 1.0, x, y) || triangle(0.0, 1.0, x, y),
    }
}

/// One control onto the picture: a translucent disc with a ring, the symbol white.
fn draw(out: &mut [u8], w: u32, h: u32, c: &Control, on: bool) {
    let x0 = (c.x - c.r - 1.0).max(0.0) as u32;
    let y0 = (c.y - c.r - 1.0).max(0.0) as u32;
    let x1 = ((c.x + c.r + 1.0) as u32).min(w);
    let y1 = ((c.y + c.r + 1.0) as u32).min(h);
    let fill: u8 = if on { 150 } else { 80 };
    for py in y0..y1 {
        for px in x0..x1 {
            let (dx, dy) = (px as f32 + 0.5 - c.x, py as f32 + 0.5 - c.y);
            let d = (dx * dx + dy * dy).sqrt();
            if d > c.r {
                continue;
            }
            let i = ((py * w + px) * 4) as usize;
            let (rgb, a) = if symbol_at(c.symbol, dx, dy, c.r) {
                (255, 220)
            } else if d > c.r - (c.r / 12.0).max(1.5) {
                (255, 160)
            } else {
                (if on { 90 } else { 20 }, fill)
            };
            out[i..i + 4].copy_from_slice(&[rgb, rgb, rgb, a]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pad_has_eight_directions() {
        let l = layout(640.0, 400.0, false, false);
        let p = l[0];
        assert_eq!(held(&l, &[(p.x + p.r * 0.8, p.y)]).0, vec![RIGHT]);
        assert_eq!(held(&l, &[(p.x, p.y - p.r * 0.8)]).0, vec![UP]);
        let d = p.r * 0.6;
        let mut both = vec![RIGHT, DOWN];
        both.sort_unstable();
        assert_eq!(held(&l, &[(p.x + d, p.y + d)]).0, both);
        assert!(held(&l, &[(p.x, p.y)]).0.is_empty());
    }

    #[test]
    fn buttons_press_their_keys_together() {
        let l = layout(640.0, 400.0, true, true);
        let at = |a: Action| {
            l.iter()
                .find(|c| c.action == a)
                .map(|c| (c.x, c.y))
                .unwrap()
        };
        let jump = at(Action::Key(JUMP.0, JUMP.1));
        let left = (l[0].x - l[0].r * 0.8, l[0].y);
        let (keys, rewind, ff) = held(&l, &[jump, left]);
        let mut want = vec![LEFT, JUMP];
        want.sort_unstable();
        assert_eq!(keys, want);
        assert!(!rewind && !ff);
        let (_, rewind, ff) = held(&l, &[at(Action::Rewind), at(Action::FastForward)]);
        assert!(rewind && ff);
        // Nowhere near a control.
        assert_eq!(held(&l, &[(320.0, 150.0)]), (vec![], false, false));
    }

    #[test]
    fn no_two_controls_overlap() {
        for (w, h) in [(640.0, 400.0), (948.0, 400.0), (1280.0, 400.0)] {
            let l = layout(w, h, true, true);
            for (i, a) in l.iter().enumerate() {
                assert!(
                    a.x - a.r >= 0.0 && a.x + a.r <= w && a.y + a.r <= h,
                    "{a:?}"
                );
                for b in &l[i + 1..] {
                    let d = ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt();
                    let reach = |c: &Control| c.r * if c.action == Action::Pad { 1.4 } else { 1.2 };
                    assert!(d > reach(a) + reach(b) - 1.0, "{a:?} {b:?}");
                }
            }
        }
    }

    #[test]
    fn the_picture_has_the_controls() {
        let mut over = vec![0u8; 64 * 40 * 4];
        let c = Control {
            x: 20.0,
            y: 20.0,
            r: 10.0,
            action: Action::Rewind,
            symbol: Symbol::Dot,
        };
        draw(&mut over, 64, 40, &c, false);
        let px = |x: u32, y: u32| &over[((y * 64 + x) * 4) as usize..][..4];
        assert_eq!(px(20, 20), [255, 255, 255, 220], "the symbol");
        assert_eq!(px(0, 0)[3], 0, "outside");
        let mut frame = vec![100u8; 64 * 40 * 4];
        blend(&mut frame, &over);
        assert!(frame[((20 * 64 + 20) * 4) as usize] > 200);
        assert_eq!(frame[0], 100);
    }
}
