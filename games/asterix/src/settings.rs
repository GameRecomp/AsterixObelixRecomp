// SPDX-License-Identifier: MIT
//! The program's own settings, `AsterixObelixRecomp.cfg` in the user directory: a line per
//! setting, `key = value`, `#` for comments. Written with its defaults and explanations at the first
//! start; command-line options and `RC_*` variables take precedence. The game's own settings
//! (controls, sound, difficulty) are the game's, kept in its registry (`registry.txt`).

use std::path::Path;

/// The file's name in the user directory.
pub const FILE: &str = "AsterixObelixRecomp.cfg";

const DEFAULT: &str = "\
# AsterixObelixRecomp's settings (the game's own are in registry.txt beside this file).
# A line per setting: key = value. Delete the file to get these defaults back.

# The language the game starts in (it asks with its flags too): en, fr, de, es, it, pt,
# or system for the system's.
language = system

# Start in full screen (F11 or Alt+Enter switch at any time): yes or no.
fullscreen = no

# How the picture is enlarged: smooth, or sharp (every pixel a square).
scale = smooth

# Frames a second at most: 30, 60, 90, 120, or 0 for as many as the game draws.
fps = 60

# The music's volume, 0 to 100 (the sound effects keep the game's).
music_volume = 100
";

/// The settings as read.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// `None`: the system's language.
    pub language: Option<String>,
    pub fullscreen: bool,
    pub sharp: bool,
    /// Index into `rc_platform::render::FRAME_LIMITS` (0: no limit).
    pub frame_limit: u8,
    pub music_volume: f32,
}

impl Default for Settings {
    fn default() -> Self {
        parse(DEFAULT)
    }
}

/// The settings in `text`; a line it does not understand is reported and left out.
pub fn parse(text: &str) -> Settings {
    let mut s = Settings {
        language: None,
        fullscreen: false,
        sharp: false,
        frame_limit: 2,
        music_volume: 1.0,
    };
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            eprintln!("asterix: {FILE}: not a setting: {line}");
            continue;
        };
        let (k, v) = (k.trim(), v.trim().to_ascii_lowercase());
        let yes = matches!(v.as_str(), "yes" | "on" | "true" | "1");
        match k {
            "language" => s.language = (v != "system" && !v.is_empty()).then_some(v),
            "fullscreen" => s.fullscreen = yes,
            "scale" => s.sharp = v == "sharp",
            "fps" => {
                s.frame_limit = rc_platform::render::FRAME_LIMITS
                    .iter()
                    .position(|f| f.to_string() == v)
                    .map_or(2, |i| i as u8)
            }
            "music_volume" => {
                s.music_volume = v
                    .parse::<f32>()
                    .map_or(1.0, |p| (p / 100.0).clamp(0.0, 1.0))
            }
            _ => eprintln!("asterix: {FILE}: unknown setting {k}"),
        }
    }
    s
}

/// The settings of the user directory `dir`, the file written with the defaults when it is not
/// there.
pub fn load(dir: Option<&Path>) -> Settings {
    let Some(dir) = dir else {
        return Settings::default();
    };
    let path = dir.join(FILE);
    match std::fs::read_to_string(&path) {
        Ok(text) => parse(&text),
        Err(_) => {
            let _ = std::fs::write(&path, DEFAULT);
            Settings::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults() {
        let s = Settings::default();
        assert_eq!(s.language, None);
        assert!(!s.fullscreen && !s.sharp);
        assert_eq!(s.frame_limit, 2);
        assert_eq!(s.music_volume, 1.0);
    }

    #[test]
    fn settings_are_read() {
        let s = parse("language = DE\nfullscreen = yes # comment\nscale=sharp\nfps = 0\nmusic_volume = 50\nbogus\n");
        assert_eq!(s.language.as_deref(), Some("de"));
        assert!(s.fullscreen && s.sharp);
        assert_eq!(s.frame_limit, 0);
        assert_eq!(s.music_volume, 0.5);
        assert_eq!(parse("fps = 120").frame_limit, 4);
    }
}
