// SPDX-License-Identifier: MIT
//! The Nintendo Switch's controllers and touch screen through libnx's HID service, for what
//! SDL's Switch backend leaves out: the game's rumble on the Joy-Cons (attached or held apart)
//! and a Pro Controller, and the touch screen's fingers for the on-screen controls (handheld
//! mode; docked there is none).

use std::time::{Duration, Instant};

/// `HidNpadIdType`: the first player's controllers, and the Joy-Cons attached to the console.
const PLAYERS: [u32; 4] = [0, 1, 2, 3];
const HANDHELD: u32 = 0x20;
/// `HidNpadStyleTag`s, and how many vibration devices each has (a Joy-Con each, or the two
/// motors of a Pro Controller).
const STYLES: [(u32, i32); 5] = [
    (1 << 0, 2), // Pro Controller
    (1 << 1, 2), // Joy-Cons attached
    (1 << 2, 2), // Joy-Cons, both held
    (1 << 3, 1), // the left Joy-Con alone
    (1 << 4, 1), // the right Joy-Con alone
];
/// The touch screen's size (its coordinates).
const SCREEN: (f32, f32) = (1280.0, 720.0);

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct VibrationValue {
    amp_low: f32,
    freq_low: f32,
    amp_high: f32,
    freq_high: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct TouchState {
    delta_time: u64,
    attributes: u32,
    finger_id: u32,
    x: u32,
    y: u32,
    diameter_x: u32,
    diameter_y: u32,
    rotation_angle: u32,
    reserved: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct TouchScreenState {
    sampling_number: u64,
    count: i32,
    reserved: u32,
    touches: [TouchState; 16],
}

unsafe extern "C" {
    fn hidGetNpadStyleSet(id: u32) -> u32;
    fn hidInitializeVibrationDevices(handles: *mut u32, total: i32, id: u32, style: u32) -> u32;
    fn hidSendVibrationValues(
        handles: *const u32,
        values: *const VibrationValue,
        count: i32,
    ) -> u32;
    fn hidInitializeTouchScreen();
    fn hidGetTouchScreenStates(states: *mut TouchScreenState, count: usize) -> usize;
}

/// The controllers connected now: each one's id and the style it is used in.
fn connected() -> Vec<(u32, u32, i32)> {
    let mut out = Vec::new();
    for id in PLAYERS.into_iter().chain([HANDHELD]) {
        // SAFETY: a plain query of libnx's HID service (initialised by libnx at start).
        let set = unsafe { hidGetNpadStyleSet(id) };
        if let Some(&(style, n)) = STYLES.iter().find(|(s, _)| set & s != 0) {
            out.push((id, style, n));
        }
    }
    out
}

/// The vibration devices (handles) of the controllers `connected`.
fn vibration_devices(connected: &[(u32, u32, i32)]) -> Vec<u32> {
    let mut out = Vec::new();
    for &(id, style, n) in connected {
        let mut handles = [0u32; 2];
        // SAFETY: room for `n` (at most 2) handles; the style is one the controller has.
        if unsafe { hidInitializeVibrationDevices(handles.as_mut_ptr(), n, id, style) } == 0 {
            out.extend_from_slice(&handles[..n as usize]);
        }
    }
    out
}

fn send(devices: &[u32], amp: f32) {
    if devices.is_empty() {
        return;
    }
    // Low and high band at the frequencies the system uses for its own rumble.
    let v = VibrationValue {
        amp_low: amp,
        freq_low: 160.0,
        amp_high: amp,
        freq_high: 320.0,
    };
    let values = vec![v; devices.len()];
    // SAFETY: as many values as handles, both arrays alive for the call.
    unsafe { hidSendVibrationValues(devices.as_ptr(), values.as_ptr(), devices.len() as i32) };
}

/// The game's rumble on the Switch's controllers.
#[derive(Default)]
pub struct Rumble {
    /// The controllers the devices were set up for, and their devices: set up again only when
    /// the controllers change (libnx's set-up is for once a controller, not once a rumble).
    connected: Vec<(u32, u32, i32)>,
    devices: Vec<u32>,
    until: Option<Instant>,
}

impl Rumble {
    /// Rumble at `strength` (0 to 1000) for `ms` milliseconds, on every controller connected.
    pub fn start(&mut self, strength: u32, ms: u32) {
        let now = connected();
        if now != self.connected {
            self.devices = vibration_devices(&now);
            self.connected = now;
        }
        send(&self.devices, strength.min(1000) as f32 / 1000.0);
        self.until = Some(Instant::now() + Duration::from_millis(u64::from(ms)));
    }

    /// Once a frame: the rumble stopped when its time is up.
    pub fn tick(&mut self) {
        if self.until.is_some_and(|t| Instant::now() >= t) {
            send(&self.devices, 0.0);
            self.until = None;
        }
    }
}

/// The touch screen: its fingers as they come, go and move.
pub struct Touch {
    down: Vec<(u32, f32, f32)>,
}

impl Default for Touch {
    fn default() -> Touch {
        // SAFETY: a plain call into libnx's HID service.
        unsafe { hidInitializeTouchScreen() };
        Touch { down: Vec::new() }
    }
}

impl Touch {
    /// The fingers' changes since the last call, in `output`'s pixels: (id, phase: 0 down,
    /// 1 moved, 2 up, x, y).
    pub fn poll(&mut self, output: (u32, u32)) -> Vec<(u64, u32, f32, f32)> {
        let mut state = TouchScreenState::default();
        // SAFETY: room for one state.
        let got = unsafe { hidGetTouchScreenStates(&mut state, 1) };
        let (sx, sy) = (output.0 as f32 / SCREEN.0, output.1 as f32 / SCREEN.1);
        let now: Vec<(u32, f32, f32)> = if got == 0 {
            self.down.clone()
        } else {
            state.touches[..state.count.clamp(0, 16) as usize]
                .iter()
                .map(|t| (t.finger_id, t.x as f32 * sx, t.y as f32 * sy))
                .collect()
        };
        let mut out = Vec::new();
        for &(id, x, y) in &now {
            match self.down.iter().find(|d| d.0 == id) {
                None => out.push((u64::from(id), 0, x, y)),
                Some(&(_, px, py)) if (px, py) != (x, y) => out.push((u64::from(id), 1, x, y)),
                Some(_) => {}
            }
        }
        for &(id, x, y) in &self.down {
            if !now.iter().any(|n| n.0 == id) {
                out.push((u64::from(id), 2, x, y));
            }
        }
        self.down = now;
        out
    }
}
