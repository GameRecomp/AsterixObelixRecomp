// SPDX-License-Identifier: MIT
//! The host below the HLE layer:
//!
//! - `sdl` ([`sdl_app`]): the game's backend. Window, picture, keyboard, mouse, gamepads and the
//!   sound through SDL3 (the `sdl3` crate). The guest runs on a thread of its own and hands over
//!   finished frames; the main thread runs SDL's event loop and shows them.
//! - null: no window, no sound, for tests, CI and scripted runs (`--headless`): frames are kept
//!   for screenshots (`RC_SCREENSHOT`).
//!
//! Nothing above this crate names SDL types: the HLE layer submits frames ([`submit_frame`]),
//! takes input through its sink ([`set_input_sink`]) and fills the sound ([`audio`]).

#[cfg(not(target_family = "wasm"))]
use std::sync::Condvar;
use std::sync::{Mutex, OnceLock};

pub mod chain;
pub mod hud;
pub mod mmpx;
pub mod omniscale;
pub mod touch;
/// OmniScale's shader source, the body every GPU version shares (`shaders/omniscale.glsl`;
/// `chain::Shader::body`).
pub const OMNISCALE_GLSL: &str = include_str!("../shaders/omniscale.glsl");
#[cfg(all(feature = "sdl", target_os = "android"))]
pub mod android;
#[cfg(all(feature = "sdl", not(target_family = "wasm")))]
pub mod device_haptic;
#[cfg(all(feature = "sdl", not(target_family = "wasm")))]
pub mod gpu;
#[cfg(target_os = "horizon")]
pub mod horizon;
#[cfg(all(feature = "sdl", target_os = "horizon"))]
pub mod horizon_hid;
#[cfg(all(feature = "sdl", target_os = "ios"))]
pub mod ios;
pub mod overlay;
#[cfg(all(feature = "sdl", not(target_family = "wasm")))]
pub mod screen;
#[cfg(all(feature = "sdl", not(target_family = "wasm")))]
pub mod sdl_app;
pub mod superxbr;
#[cfg(target_os = "vita")]
pub mod vita;
#[cfg(windows)]
pub mod windows;

/// Input from the host, in the terms the HLE layer needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    /// A key: scan code (set 1, as in a `WM_KEYDOWN`'s `lParam`) and Windows virtual key.
    /// `repeat`: the key held, repeated by the system.
    Key {
        scan: u8,
        vk: u32,
        down: bool,
        repeat: bool,
    },
    /// Relative mouse motion.
    MouseMotion { dx: i32, dy: i32 },
    /// Mouse wheel (120 per notch).
    Wheel { dz: i32 },
    /// A mouse button: 0 left, 1 right, 2 middle.
    MouseButton { button: u8, down: bool },
    /// The pointer's position in the game's frame.
    Cursor { x: i32, y: i32 },
    /// The gamepads, as one joystick: the buttons held ([`pad`]'s bits) and the direction (the
    /// left stick or the directional buttons, each -32768 to 32767, y down).
    Pad { buttons: u16, x: i16, y: i16 },
}

/// The gamepad's buttons as [`Input::Pad`] reports them (an Xbox-style layout, SDL's names).
pub mod pad {
    pub const SOUTH: u16 = 1 << 0;
    pub const EAST: u16 = 1 << 1;
    pub const WEST: u16 = 1 << 2;
    pub const NORTH: u16 = 1 << 3;
    pub const BACK: u16 = 1 << 4;
    pub const START: u16 = 1 << 5;
    pub const LEFT_SHOULDER: u16 = 1 << 6;
    pub const RIGHT_SHOULDER: u16 = 1 << 7;
    pub const LEFT_TRIGGER: u16 = 1 << 8;
    pub const RIGHT_TRIGGER: u16 = 1 << 9;

    use std::sync::atomic::{AtomicBool, Ordering};

    static CONNECTED: AtomicBool = AtomicBool::new(false);
    /// The key a gamepad's Start stands for (scan code << 8 | virtual key; 0: none).
    static START_KEY: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

    /// Start also presses key `(scan, vk)`: for a game that has no button for it (its pause
    /// menu on Esc, say), on every system and in the browser.
    pub fn set_start_key(scan: u8, vk: u32) {
        START_KEY.store(u32::from(scan) << 8 | (vk & 0xff), Ordering::Relaxed);
    }

    /// The key Start stands for, if any: `(scan, vk)`.
    pub fn start_key() -> Option<(u8, u32)> {
        let k = START_KEY.load(Ordering::Relaxed);
        (k != 0).then_some(((k >> 8) as u8, k & 0xff))
    }

    /// Whether a gamepad is connected (the backend sets it; the joystick's presence).
    pub fn set_connected(on: bool) {
        CONNECTED.store(on, Ordering::Relaxed);
    }

    pub fn connected() -> bool {
        CONNECTED.load(Ordering::Relaxed)
    }
}

/// Fast forward and rewind: held by their keys (Tab, Backspace), a gamepad's triggers (right,
/// left), the on-screen buttons or a script, and switched on or off by the settings.
pub mod controls {
    use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

    /// How many times as fast the game runs while fast forward is held.
    pub const FAST_FORWARD_SPEED: u32 = 4;

    /// What holds a control: bits for the key, the gamepad, a finger and a script.
    pub const KEY: u8 = 1;
    pub const PAD: u8 = 2;
    pub const TOUCH: u8 = 4;
    pub const SCRIPT: u8 = 8;

    /// The keys' scan codes (set 1).
    pub const FAST_FORWARD_SCAN: u8 = 0x0f; // Tab
    pub const REWIND_SCAN: u8 = 0x0e; // Backspace

    static FF_ON: AtomicBool = AtomicBool::new(true);
    static REWIND_ON: AtomicBool = AtomicBool::new(false);
    static FF: AtomicU8 = AtomicU8::new(0);
    static REWIND: AtomicU8 = AtomicU8::new(0);

    fn hold(c: &AtomicU8, by: u8, down: bool) {
        if down {
            c.fetch_or(by, Ordering::Relaxed);
        } else {
            c.fetch_and(!by, Ordering::Relaxed);
        }
    }

    /// The settings: fast forward and rewind allowed.
    pub fn set_enabled(fast_forward: bool, rewind: bool) {
        FF_ON.store(fast_forward, Ordering::Relaxed);
        REWIND_ON.store(rewind, Ordering::Relaxed);
    }

    pub fn rewind_enabled() -> bool {
        REWIND_ON.load(Ordering::Relaxed)
    }

    pub fn fast_forward_enabled() -> bool {
        FF_ON.load(Ordering::Relaxed)
    }

    /// A key pressed or released (its scan code).
    pub fn key(scan: u8, down: bool) {
        match scan {
            FAST_FORWARD_SCAN => hold(&FF, KEY, down),
            REWIND_SCAN => hold(&REWIND, KEY, down),
            _ => {}
        }
    }

    /// The gamepads' buttons held ([`super::pad`]'s bits).
    pub fn pad(buttons: u16) {
        hold(&FF, PAD, buttons & super::pad::RIGHT_TRIGGER != 0);
        hold(&REWIND, PAD, buttons & super::pad::LEFT_TRIGGER != 0);
    }

    /// Fast forward held (or let go) by `by` ([`TOUCH`], [`SCRIPT`]).
    pub fn hold_fast_forward(by: u8, down: bool) {
        hold(&FF, by, down);
    }

    /// Rewind held (or let go) by `by`.
    pub fn hold_rewind(by: u8, down: bool) {
        hold(&REWIND, by, down);
    }

    /// Fast forward is on: allowed and held (rewinding wins).
    pub fn fast_forward() -> bool {
        FF_ON.load(Ordering::Relaxed) && FF.load(Ordering::Relaxed) != 0 && !rewinding()
    }

    /// Rewind is on: allowed and held.
    pub fn rewinding() -> bool {
        REWIND_ON.load(Ordering::Relaxed) && REWIND.load(Ordering::Relaxed) != 0
    }

    /// Everything let go (the window lost the focus).
    pub fn release_all() {
        FF.store(0, Ordering::Relaxed);
        REWIND.store(0, Ordering::Relaxed);
    }
}

/// A gamepad's rumble: the game asks for it ([`rumble::start`]), the backend plays it on the
/// gamepads (the window natively, the page's `vibrationActuator` in the browser).
/// The app in the background (Android, iOS): the game waits at its next frame until it is in the
/// foreground again, so it neither runs unseen nor finds its time jumped on return.
pub mod suspend {
    use std::sync::{Condvar, Mutex};

    static SUSPENDED: Mutex<bool> = Mutex::new(false);
    static RESUMED: Condvar = Condvar::new();

    /// The app goes into the background (`true`) or comes back (`false`).
    pub fn set(on: bool) {
        *SUSPENDED.lock().expect("suspend") = on;
        if !on {
            RESUMED.notify_all();
        }
    }

    /// Wait while the app is in the background; whether it waited.
    pub fn wait() -> bool {
        let mut s = SUSPENDED.lock().expect("suspend");
        let waited = *s;
        while *s {
            s = RESUMED.wait(s).expect("suspend");
        }
        waited
    }
}

pub mod rumble {
    use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

    static ENABLED: AtomicBool = AtomicBool::new(true);
    /// The latest request: its number, its strength (thousandths) and length (ms).
    static SEQ: AtomicU64 = AtomicU64::new(0);
    static STRENGTH: AtomicU32 = AtomicU32::new(0);
    static LENGTH: AtomicU32 = AtomicU32::new(0);

    /// The setting `rumble`.
    pub fn set_enabled(on: bool) {
        ENABLED.store(on, Ordering::Relaxed);
    }

    pub fn enabled() -> bool {
        ENABLED.load(Ordering::Relaxed)
    }

    /// Rumble at `strength` (0 to 1000) for `ms` milliseconds (when allowed).
    pub fn start(strength: u32, ms: u32) {
        if !enabled() {
            return;
        }
        STRENGTH.store(strength.min(1000), Ordering::Relaxed);
        LENGTH.store(ms, Ordering::Relaxed);
        SEQ.fetch_add(1, Ordering::Release);
    }

    /// The player plays by touch (a finger the last control used; a gamepad's button or stick
    /// sets it back): the device itself vibrates then (a phone's motor, `navigator.vibrate`),
    /// else the gamepads rumble.
    static BY_TOUCH: AtomicBool = AtomicBool::new(false);

    pub fn set_by_touch(on: bool) {
        BY_TOUCH.store(on, Ordering::Relaxed);
    }

    pub fn by_touch() -> bool {
        BY_TOUCH.load(Ordering::Relaxed)
    }

    /// The latest request (number, strength, length): a backend plays it when the number is
    /// new.
    pub fn latest() -> (u64, u32, u32) {
        let seq = SEQ.load(Ordering::Acquire);
        (
            seq,
            STRENGTH.load(Ordering::Relaxed),
            LENGTH.load(Ordering::Relaxed),
        )
    }
}

static INPUT_SINK: OnceLock<fn(Input)> = OnceLock::new();

/// Where input goes (the HLE layer registers it).
pub fn set_input_sink(f: fn(Input)) {
    let _ = INPUT_SINK.set(f);
}

/// Hand input to the HLE layer.
pub fn input(i: Input) {
    if let Some(f) = INPUT_SINK.get() {
        f(i);
    }
}

/// The audio mixer's connection: the HLE layer registers a function that fills interleaved
/// stereo samples at [`audio::RATE`]; the backend calls it from its audio thread.
pub mod audio {
    use std::sync::OnceLock;

    pub const RATE: u32 = 44_100;

    static MIXER: OnceLock<fn(&mut [f32])> = OnceLock::new();

    pub fn set_mixer(f: fn(&mut [f32])) {
        let _ = MIXER.set(f);
    }

    /// Fill `out` (interleaved stereo); silence without a mixer.
    pub fn mix(out: &mut [f32]) {
        match MIXER.get() {
            Some(f) => f(out),
            None => out.fill(0.0),
        }
    }
}

/// How the picture is shown: options the shell and the HLE layer set, the backend follows.
pub mod render {
    use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

    static FULLSCREEN_TOGGLE: AtomicBool = AtomicBool::new(false);
    static WIDESCREEN: AtomicBool = AtomicBool::new(false);
    static SHOW_FPS: AtomicU8 = AtomicU8::new(0);
    static FRAME_LIMIT: AtomicU8 = AtomicU8::new(0);
    /// Full screen asked for (0: nothing asked, 1: a window, 2: full screen).
    static FULLSCREEN_WANT: AtomicU8 = AtomicU8::new(0);

    /// The size the picture is shown at (the window's drawable, the page's canvas), in pixels:
    /// for a wide view as wide as the window. 0 × 0 before it is known.
    static OUTPUT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

    pub fn set_output_size(width: u32, height: u32) {
        OUTPUT.store(
            (u64::from(width) << 32) | u64::from(height),
            Ordering::Relaxed,
        );
    }

    pub fn output_size() -> (u32, u32) {
        let v = OUTPUT.load(Ordering::Relaxed);
        ((v >> 32) as u32, v as u32)
    }

    /// Ask the window to be in full screen (`on`) or a window; before it opens, how it opens.
    pub fn set_fullscreen(on: bool) {
        FULLSCREEN_WANT.store(if on { 2 } else { 1 }, Ordering::Relaxed);
    }

    /// What was asked since the last call (the backend's).
    pub fn take_fullscreen_request() -> Option<bool> {
        match FULLSCREEN_WANT.swap(0, Ordering::Relaxed) {
            1 => Some(false),
            2 => Some(true),
            _ => None,
        }
    }

    /// Ask the window to switch between full screen and a window (F11, Alt+Enter, a script).
    pub fn toggle_fullscreen() {
        FULLSCREEN_TOGGLE.store(true, Ordering::Relaxed);
    }

    /// Whether a switch was asked for since the last call (the backend's).
    pub fn take_fullscreen_toggle() -> bool {
        FULLSCREEN_TOGGLE.swap(false, Ordering::Relaxed)
    }

    /// Widescreen: the screen's surfaces wider than the game's display mode (off: the game is
    /// shown at its own proportions).
    pub fn set_widescreen(on: bool) {
        WIDESCREEN.store(on, Ordering::Relaxed);
    }

    pub fn widescreen() -> bool {
        WIDESCREEN.load(Ordering::Relaxed)
    }

    /// The margin in pixels on each side of a `width` × `height` screen with widescreen on
    /// (none so far: the game draws its own width only).
    pub fn margin_for(_width: u32, _height: u32) -> u32 {
        0
    }

    /// The frame rate in the corner: 0 off, 1 on, 2 with details.
    pub fn set_show_fps(mode: u8) {
        SHOW_FPS.store(mode, Ordering::Relaxed);
    }

    pub fn show_fps() -> u8 {
        SHOW_FPS.load(Ordering::Relaxed)
    }

    /// The frame rate limit: 0 none (the game's own pacing), else an index into
    /// [`FRAME_LIMITS`].
    pub fn set_frame_limit(v: u8) {
        FRAME_LIMIT.store(v, Ordering::Relaxed);
    }

    pub fn frame_limit() -> u8 {
        FRAME_LIMIT.load(Ordering::Relaxed)
    }

    pub const FRAME_LIMITS: [u32; 5] = [0, 30, 60, 90, 120];

    /// The frame limit that holds the game to the display: a frame handed over when the window
    /// has shown the last one (it waits for the display's refresh to show it). Without a
    /// window, 60 a second.
    pub const VSYNC: u8 = FRAME_LIMITS.len() as u8;

    /// The frames per second the game is held to at its flip, if any (by time: not with
    /// [`VSYNC`] when a window shows the frames).
    pub fn frame_rate_cap() -> Option<u32> {
        if frame_limit() == VSYNC {
            return (!window_shows_frames()).then_some(60);
        }
        FRAME_LIMITS
            .get(usize::from(frame_limit()))
            .copied()
            .filter(|&f| f > 0)
    }

    /// Whether the game waits for the window to show each frame ([`VSYNC`] with a window).
    pub fn waits_for_window() -> bool {
        frame_limit() == VSYNC && window_shows_frames()
    }

    static WINDOW: AtomicBool = AtomicBool::new(false);
    static SHOWN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

    /// A window shows the frames and reports each it has shown ([`frame_shown`]).
    pub fn set_window_shows_frames(on: bool) {
        WINDOW.store(on, Ordering::Relaxed);
    }

    fn window_shows_frames() -> bool {
        WINDOW.load(Ordering::Relaxed)
    }

    /// The window has shown frame `n` (presented, after the display's refresh).
    pub fn frame_shown(n: u64) {
        SHOWN.store(n, Ordering::Relaxed);
    }

    pub fn last_frame_shown() -> u64 {
        SHOWN.load(Ordering::Relaxed)
    }

    /// How the picture is enlarged to the window (the settings' `scale`; `crate::chain` says
    /// how each is drawn).
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    pub enum Scale {
        /// Smoothly (bilinear).
        #[default]
        Smooth,
        /// Every pixel a square: enlarged by the largest whole factor that fits (nearest), then
        /// linearly to the size it is shown at (sharp-bilinear, `chain::sharp`: even squares at any
        /// size; at a size the factor fills, nearest neighbour).
        Sharp,
        /// OmniScale (`crate::omniscale`): pixel art redrawn at the window's size.
        OmniScale,
        /// Super-xBR (`crate::superxbr`): doubled (twice for a large window), then linearly.
        SuperXbr,
        /// MMPX (`crate::mmpx`): doubled (twice for a large window), then linearly.
        Mmpx,
        /// CRT-Lottes (`shaders/crt-lottes.glsl`): scanlines and a shadow mask at the window's
        /// size; only as a shader ([`available`]).
        Crt,
    }

    static SCALE: AtomicU8 = AtomicU8::new(0);

    /// Whether this system offers the pixel art scalers (OmniScale, Super-xBR, MMPX, CRT). The handhelds
    /// do not (the PlayStation Vita, the Nintendo Switch): their picture is smooth or sharp
    /// (sharp by default), and the scalers' shaders and CPU threads stay out of their frames.
    pub const OMNISCALE: bool = !cfg!(any(target_os = "vita", target_os = "horizon"));

    /// The scalings this system offers, in the OPTIONS page's order.
    pub const OFFERED: &[Scale] = if OMNISCALE {
        &[
            Scale::Smooth,
            Scale::Sharp,
            Scale::OmniScale,
            Scale::SuperXbr,
            Scale::Mmpx,
            Scale::Crt,
        ]
    } else {
        &[Scale::Smooth, Scale::Sharp]
    };

    /// Whether this system offers `s` ([`OFFERED`]).
    pub fn offered(s: Scale) -> bool {
        OFFERED.contains(&s)
    }

    /// Whether the window's scalers run as shaders: 0 not known yet, 1 yes, 2 no.
    static SHADERS: AtomicU8 = AtomicU8::new(0);

    /// The window can draw the scalers' shaders (`on`) or not, as it opens.
    pub fn set_shaders(on: bool) {
        SHADERS.store(if on { 1 } else { 2 }, Ordering::Relaxed);
    }

    /// Whether `s` is offered here and now, on the OPTIONS page: CRT-Lottes only where its shader
    /// runs (on the CPU it is too slow, a frame at 1080p taking two; where it is chosen without
    /// one, OmniScale is drawn).
    pub fn available(s: Scale) -> bool {
        offered(s) && (s != Scale::Crt || SHADERS.load(Ordering::Relaxed) != 2)
    }

    /// The scaling: `s` where it is offered, else sharp.
    pub fn set_scale(s: Scale) {
        let s = if offered(s) { s } else { Scale::Sharp };
        SCALE.store(s as u8, Ordering::Relaxed);
    }

    pub fn scale() -> Scale {
        Scale::from_index(u32::from(SCALE.load(Ordering::Relaxed))).unwrap_or_default()
    }

    impl Scale {
        /// The scaling numbered `i` (`Scale::X as u32`).
        pub fn from_index(i: u32) -> Option<Scale> {
            Some(match i {
                0 => Scale::Smooth,
                1 => Scale::Sharp,
                2 => Scale::OmniScale,
                3 => Scale::SuperXbr,
                4 => Scale::Mmpx,
                5 => Scale::Crt,
                _ => return None,
            })
        }
    }
}

/// The frame rate as the HLE layer measures it, for the corner display.
pub mod fps {
    use std::sync::Mutex;

    static FPS: Mutex<(f32, Vec<String>)> = Mutex::new((0.0, Vec::new()));

    pub fn set(fps: f32) {
        FPS.lock().expect("fps").0 = fps;
    }

    pub fn get() -> f32 {
        FPS.lock().expect("fps").0
    }

    /// Lines of detail under the frame rate (`render::show_fps() == 2`).
    pub fn set_details(lines: Vec<String>) {
        FPS.lock().expect("fps").1 = lines;
    }

    pub fn details() -> Vec<String> {
        FPS.lock().expect("fps").1.clone()
    }
}

/// A finished frame: RGBA8, `width * height * 4` bytes.
#[derive(Debug, Clone, Default)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// Frames submitted so far, this one included.
    pub number: u64,
}

static FRAME: Mutex<Frame> = Mutex::new(Frame {
    width: 0,
    height: 0,
    rgba: Vec::new(),
    number: 0,
});
#[cfg(not(target_family = "wasm"))]
static NEW_FRAME: Condvar = Condvar::new();

static PRESENT: OnceLock<fn(&Frame)> = OnceLock::new();

/// Hold the game to `render::frame_rate_cap` (at its flip): wait until a frame's time has
/// passed since the last one's turn (late frames do not make the next ones come sooner).
#[cfg(not(target_family = "wasm"))]
pub fn pace() {
    use std::time::{Duration, Instant};
    // Vsync: the next frame once the window has shown the last (at most 100 ms: a hidden
    // window may show none).
    if render::waits_for_window() {
        let last = frame_number();
        let start = Instant::now();
        while render::last_frame_shown() < last && start.elapsed() < Duration::from_millis(100) {
            std::thread::sleep(Duration::from_micros(200));
        }
        return;
    }
    static DUE: Mutex<Option<Instant>> = Mutex::new(None);
    let mut due = DUE.lock().expect("pace");
    // Fast forward: as many frames as the game makes.
    let cap = render::frame_rate_cap().filter(|_| !controls::fast_forward());
    let Some(fps) = cap else {
        *due = None;
        return;
    };
    let interval = Duration::from_secs_f64(1.0 / f64::from(fps));
    let now = Instant::now();
    let at = match *due {
        Some(t) => (t + interval).max(now.checked_sub(interval).unwrap_or(now)),
        None => now,
    };
    loop {
        let now = Instant::now();
        if now >= at {
            break;
        }
        let left = at - now;
        if left > Duration::from_millis(2) {
            std::thread::sleep(left - Duration::from_millis(1));
        } else {
            std::thread::yield_now();
        }
    }
    *due = Some(at);
}

/// The browser paces its frames itself.
#[cfg(target_family = "wasm")]
pub fn pace() {}

/// Told of each frame handed over (the window, to draw it).
static WAKE: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

/// Have `f` called for each frame handed over.
pub fn set_wake(f: Box<dyn Fn() + Send + Sync>) {
    let _ = WAKE.set(f);
}

/// A backend that shows frames as they come (the browser player) instead of reading the latest.
pub fn set_present_hook(f: fn(&Frame)) {
    let _ = PRESENT.set(f);
}

/// Hand over a finished frame (the game's `Flip`, or a write to the primary surface).
pub fn submit_frame(width: u32, height: u32, rgba: Vec<u8>) {
    debug_assert_eq!(rgba.len(), (width * height * 4) as usize);
    let n = {
        let mut f = FRAME.lock().expect("frame");
        f.width = width;
        f.height = height;
        f.rgba = rgba;
        f.number += 1;
        if let Some(p) = PRESENT.get() {
            p(&f);
        }
        f.number
    };
    #[cfg(not(target_family = "wasm"))]
    NEW_FRAME.notify_all();
    if let Some(w) = WAKE.get() {
        w();
    }
    screenshot_if_asked(n);
}

/// Wait up to `ms` milliseconds for a frame newer than `after`; its number (or `after`).
#[cfg(not(target_family = "wasm"))]
pub fn wait_frame(after: u64, ms: u64) -> u64 {
    let f = FRAME.lock().expect("frame");
    let (f, _) = NEW_FRAME
        .wait_timeout_while(f, std::time::Duration::from_millis(ms), |f| {
            f.number <= after
        })
        .expect("frame");
    f.number
}

/// How many frames were submitted.
pub fn frame_number() -> u64 {
    FRAME.lock().expect("frame").number
}

/// The latest frame.
pub fn latest_frame() -> Frame {
    FRAME.lock().expect("frame").clone()
}

/// Run `f` on the latest frame without copying it.
pub fn with_latest_frame<R>(f: impl FnOnce(&Frame) -> R) -> R {
    f(&FRAME.lock().expect("frame"))
}

/// `RC_SCREENSHOT=path` with `RC_SCREENSHOT_FRAME=n` (default 1): frame `n` as a PPM file;
/// with `RC_SCREENSHOT_COUNT=k` the `k` frames from `n` on, `path` with `-0`, `-1`, … before
/// its extension (a series, to see what changes from frame to frame).
fn screenshot_if_asked(n: u64) {
    let Ok(path) = std::env::var("RC_SCREENSHOT") else {
        return;
    };
    let want: u64 = std::env::var("RC_SCREENSHOT_FRAME")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);
    let count: u64 = std::env::var("RC_SCREENSHOT_COUNT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    if n < want || n >= want + count.max(1) {
        return;
    }
    let path = if count == 0 {
        path
    } else {
        match path.rsplit_once('.') {
            Some((stem, ext)) => format!("{stem}-{}.{ext}", n - want),
            None => format!("{path}-{}", n - want),
        }
    };
    let f = latest_frame();
    let mut out = format!("P6\n{} {}\n255\n", f.width, f.height).into_bytes();
    for px in f.rgba.as_chunks::<4>().0 {
        out.extend_from_slice(&px[..3]);
    }
    if let Err(e) = std::fs::write(&path, out) {
        eprintln!("screenshot {path}: {e}");
    } else {
        eprintln!("screenshot of frame {n} in {path}");
    }
}

/// The colour of a frame's edge (RGBA, `w × h`) when it is one all round (its top and bottom
/// rows, its left and right columns): the letterbox bars take it, so a screen of one colour
/// (the game's first ones: beige, white, grey) fills the window. None for a picture whose edge
/// is not one colour (a level's).
pub fn border_colour(rgba: &[u8], w: u32, h: u32) -> Option<[u8; 3]> {
    let (w, h) = (w as usize, h as usize);
    if w == 0 || h == 0 || rgba.len() < w * h * 4 {
        return None;
    }
    let px = |x: usize, y: usize| {
        let i = (y * w + x) * 4;
        [rgba[i], rgba[i + 1], rgba[i + 2]]
    };
    let c = px(0, 0);
    let rows = (0..w).all(|x| px(x, 0) == c && px(x, h - 1) == c);
    let columns = (0..h).all(|y| px(0, y) == c && px(w - 1, y) == c);
    (rows && columns).then_some(c)
}

/// Where a `fw` × `fh` frame sits in a `ww` × `wh` output, scaled with its proportions kept
/// (pixels of 1:1, black bars where the output is wider or taller): x, y, width, height.
pub fn letterbox(fw: u32, fh: u32, ww: u32, wh: u32) -> (f32, f32, f32, f32) {
    if fw == 0 || fh == 0 || ww == 0 || wh == 0 {
        return (0.0, 0.0, ww as f32, wh as f32);
    }
    let s = (ww as f32 / fw as f32).min(wh as f32 / fh as f32);
    let (w, h) = (fw as f32 * s, fh as f32 * s);
    (((ww as f32 - w) / 2.0), ((wh as f32 - h) / 2.0), w, h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_screen_of_one_colour_gives_the_bars_its_colour() {
        // A 4 × 3 frame, beige all round, a picture inside.
        let beige = [198, 125, 66, 255];
        let mut f: Vec<u8> = std::iter::repeat_n(beige, 12).flatten().collect();
        f[(4 + 1) * 4..(4 + 1) * 4 + 4].copy_from_slice(&[0, 0, 0, 255]);
        assert_eq!(border_colour(&f, 4, 3), Some([198, 125, 66]));
        // One pixel of the edge otherwise: none.
        f[(2 * 4 + 3) * 4] = 0;
        assert_eq!(border_colour(&f, 4, 3), None);
        assert_eq!(border_colour(&[], 0, 0), None);
    }

    #[test]
    fn letterbox_keeps_the_proportions() {
        assert_eq!(letterbox(640, 480, 1280, 960), (0.0, 0.0, 1280.0, 960.0));
        assert_eq!(
            letterbox(640, 480, 1920, 1080),
            (240.0, 0.0, 1440.0, 1080.0)
        );
        assert_eq!(letterbox(640, 480, 640, 960), (0.0, 240.0, 640.0, 480.0));
    }

    #[test]
    fn frames_are_numbered() {
        let before = frame_number();
        submit_frame(1, 1, vec![1, 2, 3, 4]);
        assert_eq!(frame_number(), before + 1);
        assert_eq!(latest_frame().rgba, vec![1, 2, 3, 4]);
    }

    #[test]
    fn frame_limit_maps_to_a_rate() {
        render::set_frame_limit(2);
        assert_eq!(render::frame_rate_cap(), Some(60));
        render::set_frame_limit(0);
        assert_eq!(render::frame_rate_cap(), None);
        // Vsync without a window: 60 by time; with one, by the window.
        render::set_frame_limit(render::VSYNC);
        assert_eq!(render::frame_rate_cap(), Some(60));
        render::set_window_shows_frames(true);
        assert!(render::waits_for_window() && render::frame_rate_cap().is_none());
        render::set_window_shows_frames(false);
        render::set_frame_limit(0);
    }
}
