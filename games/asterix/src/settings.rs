// SPDX-License-Identifier: MIT
//! The program's own settings, `AsterixObelixRecomp.cfg` in the user directory: a line per
//! setting, `key = value`, `#` for comments. Written with its defaults and explanations at the first
//! start, and again when the pause menu's OPTIONS page changes them (`patches`); command-line
//! options and `RC_*` variables take precedence. The game's own settings (controls, sound,
//! difficulty) are the game's, kept in its registry (`registry.txt`; the pause menu's difficulty
//! is written there, `patches`).
//!
//! Files go through `rc_runtime::host`, so the browser player keeps the settings too.

use rc_platform::render::Scale;
use rc_runtime::host;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The file's name in the user directory.
pub const FILE: &str = "AsterixObelixRecomp.cfg";

/// The view's shape in a level (`wide`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Widescreen {
    /// The original's 320 × 200.
    Off,
    Wide16x9,
    Wide21x9,
    /// As wide as the window (the default).
    #[default]
    Window,
}

impl Widescreen {
    pub const ALL: [Widescreen; 4] = [
        Widescreen::Off,
        Widescreen::Wide16x9,
        Widescreen::Wide21x9,
        Widescreen::Window,
    ];

    /// The name in the settings file.
    pub fn name(self) -> &'static str {
        match self {
            Widescreen::Off => "off",
            Widescreen::Wide16x9 => "16:9",
            Widescreen::Wide21x9 => "21:9",
            Widescreen::Window => "window",
        }
    }

    /// The width per height in thousandths (`wide::set_aspect`).
    fn aspect(self) -> u32 {
        match self {
            Widescreen::Off => 0,
            Widescreen::Wide16x9 => 1778,
            Widescreen::Wide21x9 => 2370,
            Widescreen::Window => crate::wide::WINDOW,
        }
    }
}

/// The settings as read.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// The game's language, as chosen with its flags at the first start (or on the OPTIONS
    /// page); `None`: not chosen yet (the flags are shown, the system's language first).
    pub language: Option<String>,
    pub fullscreen: bool,
    /// How the picture is enlarged: smooth, sharp, OmniScale, Super-xBR, MMPX or CRT.
    pub scale: Scale,
    /// The view in a level: the original's, or wider.
    pub widescreen: Widescreen,
    /// Index into `rc_platform::render::FRAME_LIMITS` (0: no limit), or
    /// `rc_platform::render::VSYNC` (the default: the display's refresh).
    pub frame_limit: u8,
    /// Smooth motion: a level drawn between the logic's steps (`smooth`).
    pub interpolate: bool,
    /// The frame rate shown in the window's top right corner.
    pub show_fps: bool,
    pub music_volume: f32,
    pub effects_volume: f32,
    /// Fast forward while its key (Tab) or a gamepad's right trigger is held.
    pub fast_forward: bool,
    /// Rewind in a level while its key (Backspace) or a gamepad's left trigger is held.
    pub rewind: bool,
    /// A gamepad's rumble when the player is hit or loses a life.
    pub rumble: bool,
    /// The on-screen controls: auto (once the screen is touched), on, off.
    pub touch: rc_platform::touch::Mode,
    /// The developer's entries on the OPTIONS page (the level to go to, lives, immortality) and
    /// the game's own debug menu (F1 in a level).
    pub developer: bool,
}

/// The picture's scaling at the first start: OmniScale; on the handhelds (the Nintendo Switch's
/// Horizon, the PlayStation Vita) sharp, every pixel a square.
const DEFAULT_SCALE: Scale = if cfg!(any(target_os = "horizon", target_os = "vita")) {
    Scale::Sharp
} else {
    Scale::OmniScale
};

/// The scalings' names in the settings file.
const SCALE_NAMES: [(Scale, &str); 6] = [
    (Scale::Smooth, "smooth"),
    (Scale::Sharp, "sharp"),
    (Scale::OmniScale, "omniscale"),
    (Scale::SuperXbr, "superxbr"),
    (Scale::Mmpx, "mmpx"),
    (Scale::Crt, "crt"),
];

impl Default for Settings {
    fn default() -> Self {
        Settings {
            language: None,
            fullscreen: false,
            scale: DEFAULT_SCALE,
            widescreen: Widescreen::Window,
            frame_limit: rc_platform::render::VSYNC,
            interpolate: true,
            show_fps: false,
            music_volume: 1.0,
            effects_volume: 1.0,
            fast_forward: true,
            rewind: false,
            rumble: true,
            touch: rc_platform::touch::Mode::Auto,
            developer: false,
        }
    }
}

/// The file's text for `s`, with its explanations.
pub fn render(s: &Settings) -> String {
    let yes = |b: bool| if b { "yes" } else { "no" };
    let percent = |v: f32| (v * 100.0).round() as u32;
    format!(
        "\
# AsterixObelixRecomp's settings (the game's own are in registry.txt beside this file).
# A line per setting: key = value. The pause menu's OPTIONS page (Esc in a level) changes them
# too. Delete the file to get the defaults back.

# The game's language: en, fr, de, es, it, pt. Chosen with the game's flags at the first start
# and kept here (ask: the flags are shown again); the OPTIONS page changes it too.
language = {}

# Start in full screen (F11 or Alt+Enter switch at any time): yes or no.
fullscreen = {}

# How the picture is enlarged: omniscale (the pixel art redrawn at the window's size, its edges
# smooth; the default), superxbr (Super-xBR: the pixel art doubled, its edges smooth, then
# enlarged smoothly), mmpx (MMPX: the pixel art doubled in its own colours, then enlarged
# smoothly), crt (a CRT monitor's scanlines and shadow mask), smooth, or sharp (every pixel an
# even square at any size; the default on the Switch and the Vita, which have only these two).
scale = {}

# The view in a level: window (as wide as the window), 16:9, 21:9, or off (the original's
# 320 x 200). The level goes on beside the original picture; menus keep their proportions.
widescreen = {}

# Frames a second at most: vsync (the display's refresh), 30, 60, 90, 120, or 0 for as many as
# the game draws.
fps = {}

# Smooth motion: scrolling and figures drawn between the game's steps (yes), or at its steps,
# as the original (no).
interpolate = {}

# The frame rate shown in the window's top right corner: yes or no.
show_fps = {}

# The volumes, 0 to 100: the music, and the sound effects.
music_volume = {}
effects_volume = {}

# Fast forward (four times as fast) while Tab or a gamepad's right trigger is held: yes or no.
fast_forward = {}

# Rewind in a level while Backspace or a gamepad's left trigger is held, back as far as some
# minutes: yes or no (it keeps the game's state of every frame in memory).
rewind = {}

# Rumble when a punch lands or an enemy is beaten (lightly), the player is hit or loses a life
# (hard): the gamepad's motors, or the phone's when played by touch: yes or no.
rumble = {}

# The on-screen controls (a pad, jump, punch, run, OK, the menu; rewind and fast forward when
# on): auto (shown once the screen is touched, hidden when the mouse, a key or a gamepad is
# used), on or off.
touch = {}

# The developer's entries on the OPTIONS page (go to a level, lives, invincibility and the
# game's own debug switches): yes or no.
developer = {}
",
        s.language.as_deref().unwrap_or("ask"),
        yes(s.fullscreen),
        SCALE_NAMES
            .iter()
            .find(|(x, _)| *x == s.scale)
            .map_or("smooth", |(_, name)| name),
        s.widescreen.name(),
        fps_name(s.frame_limit),
        yes(s.interpolate),
        yes(s.show_fps),
        percent(s.music_volume),
        percent(s.effects_volume),
        yes(s.fast_forward),
        yes(s.rewind),
        yes(s.rumble),
        touch_name(s.touch),
        yes(s.developer),
    )
}

/// The name of a `touch` setting in the file.
pub fn touch_name(t: rc_platform::touch::Mode) -> &'static str {
    match t {
        rc_platform::touch::Mode::Auto => "auto",
        rc_platform::touch::Mode::On => "on",
        rc_platform::touch::Mode::Off => "off",
    }
}

/// The settings in `text`; a line it does not understand is reported and left out.
pub fn parse(text: &str) -> Settings {
    let mut s = Settings::default();
    let volume = |v: &str| {
        v.parse::<f32>()
            .map_or(1.0, |p| (p / 100.0).clamp(0.0, 1.0))
    };
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            rc_runtime::log!("asterix: {FILE}: not a setting: {line}");
            continue;
        };
        let (k, v) = (k.trim(), v.trim().to_ascii_lowercase());
        let yes = matches!(v.as_str(), "yes" | "on" | "true" | "1");
        match k {
            "language" => s.language = (!matches!(v.as_str(), "system" | "ask" | "")).then_some(v),
            "fullscreen" => s.fullscreen = yes,
            "scale" => {
                s.scale = match SCALE_NAMES.iter().find(|(_, name)| *name == v) {
                    Some(&(x, _)) if rc_platform::render::offered(x) => x,
                    // Where there are no pixel art scalers (the Vita, the Switch), the pixels
                    // are squares.
                    Some(_) => Scale::Sharp,
                    None => Scale::Smooth,
                }
            }
            "widescreen" => {
                s.widescreen = Widescreen::ALL
                    .into_iter()
                    .find(|w| w.name() == v)
                    .unwrap_or_default()
            }
            "fps" => {
                s.frame_limit = rc_platform::render::FRAME_LIMITS
                    .iter()
                    .position(|f| f.to_string() == v)
                    .map_or(rc_platform::render::VSYNC, |i| i as u8)
            }
            "interpolate" => s.interpolate = yes,
            "show_fps" => s.show_fps = yes,
            "music_volume" => s.music_volume = volume(&v),
            "effects_volume" => s.effects_volume = volume(&v),
            "fast_forward" => s.fast_forward = yes,
            "rewind" => s.rewind = yes,
            "rumble" => s.rumble = yes,
            "touch" => {
                s.touch = match v.as_str() {
                    "on" | "yes" => rc_platform::touch::Mode::On,
                    "off" | "no" => rc_platform::touch::Mode::Off,
                    _ => rc_platform::touch::Mode::Auto,
                }
            }
            "developer" => s.developer = yes,
            _ => rc_runtime::log!("asterix: {FILE}: unknown setting {k}"),
        }
    }
    s
}

/// The file's name for a frame limit: `vsync` or frames a second.
pub fn fps_name(limit: u8) -> String {
    rc_platform::render::FRAME_LIMITS
        .get(usize::from(limit))
        .map_or_else(|| "vsync".to_string(), u32::to_string)
}

/// The settings in use and the file they are kept in.
static CURRENT: Mutex<Option<(Option<PathBuf>, Settings)>> = Mutex::new(None);

/// Read the settings of the user directory `dir`, the file written with the defaults when it is
/// not there, and keep them as the current ones.
pub fn load(dir: Option<&Path>) -> Settings {
    let path = dir.map(|d| d.join(FILE));
    let s = match path.as_deref().and_then(host::read_to_string) {
        Some(text) => parse(&text),
        None => {
            let s = Settings::default();
            if let Some(p) = &path {
                write(p, &render(&s));
            }
            s
        }
    };
    *CURRENT.lock().expect("settings") = Some((path, s.clone()));
    s
}

/// A file `name` in the user directory (beside the settings), if there is one.
pub fn user_file(name: &str) -> Option<PathBuf> {
    let g = CURRENT.lock().expect("settings");
    let path = g.as_ref()?.0.as_ref()?;
    Some(path.with_file_name(name))
}

/// Write `data` to `path` (a file of the program's own, in the user directory).
pub fn write_bytes(path: &Path, data: &[u8]) {
    let how = host::Open {
        write: true,
        create: true,
        truncate: true,
        ..host::Open::default()
    };
    if let Err(e) = host::File::open(path, how).and_then(|mut f| f.write_all(data)) {
        rc_runtime::log!("asterix: {}: {e}", path.display());
    }
}

/// The current settings.
pub fn current() -> Settings {
    CURRENT
        .lock()
        .expect("settings")
        .as_ref()
        .map(|c| c.1.clone())
        .unwrap_or_default()
}

/// Put `s` into effect: the volumes, the frame limit (not under the virtual clock: a scripted
/// run goes as fast as it can), the picture's scaling, the frame rate's display and full screen.
pub fn apply(s: &Settings) {
    rc_hle::music::set_volume(s.music_volume);
    rc_hle::mixer::set_effects_volume(s.effects_volume);
    if !rc_runtime::clock::is_virtual() {
        rc_platform::render::set_frame_limit(s.frame_limit);
    }
    rc_platform::render::set_scale(s.scale);
    crate::wide::set_aspect(s.widescreen.aspect());
    crate::smooth::set_enabled(s.interpolate);
    rc_platform::render::set_show_fps(u8::from(s.show_fps));
    rc_platform::render::set_fullscreen(s.fullscreen);
    rc_platform::controls::set_enabled(s.fast_forward, s.rewind);
    rc_platform::rumble::set_enabled(s.rumble);
    rc_platform::touch::set_mode(s.touch);
    crate::developer::set_enabled(s.developer);
    if let Some(c) = CURRENT.lock().expect("settings").as_mut() {
        c.1 = s.clone();
    }
}

/// Keep `s` in the file (and as the current settings).
pub fn save(s: &Settings) {
    let path = {
        let mut g = CURRENT.lock().expect("settings");
        let c = g.get_or_insert((None, s.clone()));
        c.1 = s.clone();
        c.0.clone()
    };
    if let Some(p) = path {
        write(&p, &render(s));
    }
}

fn write(path: &Path, text: &str) {
    let how = host::Open {
        write: true,
        create: true,
        truncate: true,
        ..host::Open::default()
    };
    if let Err(e) = host::File::open(path, how).and_then(|mut f| f.write_all(text.as_bytes())) {
        rc_runtime::log!("asterix: {}: {e}", path.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_round_trip() {
        let s = Settings::default();
        assert_eq!(parse(&render(&s)), s);
        let t = Settings {
            language: Some("de".into()),
            fullscreen: true,
            scale: Scale::OmniScale,
            widescreen: Widescreen::Wide21x9,
            frame_limit: 0,
            interpolate: false,
            show_fps: true,
            music_volume: 0.3,
            effects_volume: 0.7,
            fast_forward: false,
            rewind: true,
            rumble: false,
            touch: rc_platform::touch::Mode::On,
            developer: true,
        };
        assert_eq!(parse(&render(&t)), t);
    }

    #[test]
    fn settings_are_read() {
        let s = parse("language = DE\nfullscreen = yes # comment\nscale=sharp\nfps = 0\nmusic_volume = 50\nbogus\n");
        assert_eq!(s.language.as_deref(), Some("de"));
        assert!(s.fullscreen && s.scale == Scale::Sharp);
        assert_eq!(parse("scale = OmniScale").scale, Scale::OmniScale);
        assert_eq!(parse("scale = superxbr").scale, Scale::SuperXbr);
        assert_eq!(parse("scale = mmpx").scale, Scale::Mmpx);
        assert_eq!(parse("scale = crt").scale, Scale::Crt);
        assert_eq!(parse("scale = bogus").scale, Scale::Smooth);
        assert_eq!(s.frame_limit, 0);
        assert_eq!(s.music_volume, 0.5);
        assert_eq!(s.effects_volume, 1.0);
        assert_eq!(parse("fps = 120").frame_limit, 4);
        assert_eq!(parse("fps = vsync").frame_limit, rc_platform::render::VSYNC);
        assert_eq!(Settings::default().frame_limit, rc_platform::render::VSYNC);
        assert!(Settings::default().interpolate && !parse("interpolate = no").interpolate);
        assert!(parse("show_fps = yes").show_fps && !s.show_fps);
        assert_eq!(parse("widescreen = WINDOW").widescreen, Widescreen::Window);
        assert_eq!(parse("widescreen = 16:9").widescreen, Widescreen::Wide16x9);
        assert_eq!(s.widescreen, Widescreen::Window);
        assert_eq!(parse("widescreen = off").widescreen, Widescreen::Off);
    }
}
