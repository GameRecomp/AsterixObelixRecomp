// SPDX-License-Identifier: MIT
//! The game's music: the MIDI pieces it opens and plays through MCI (`winmm`), played by a
//! SoundFont synthesizer (`rustysynth`, pure Rust) into the mixer's output, as Windows' General
//! MIDI synthesizer played them.
//!
//! The SoundFont is built in: the instruments of GeneralUser GS (v2.0.3, its licence in
//! `LICENSES/GeneralUser-GS.txt`) that the 23 pieces play, cut out with `sf2-subset`
//! (docs/DEVELOPMENT.md, "The music's SoundFont"). `RC_SOUNDFONT=file.sf2` takes another.
//!
//! When a piece played with `notify` ends, the window that asked is sent `MM_MCINOTIFY` with
//! `MCI_NOTIFY_SUCCESSFUL`, as Windows does; the game then plays the next one. Without an audio
//! device (headless) the pieces end by the clock.

use rc_runtime::host::Stamp;
use rustysynth::{MidiFile, MidiFileSequencer, SoundFont, Synthesizer, SynthesizerSettings};
use std::sync::{Arc, Mutex, OnceLock};

const MM_MCINOTIFY: u32 = 0x3b9;
const MCI_NOTIFY_SUCCESSFUL: u32 = 1;

/// The built-in instruments.
static BUILT_IN: &[u8] = include_bytes!("../../assets/music/GeneralUser-GS-subset.sf2");

fn font() -> Option<Arc<SoundFont>> {
    static FONT: OnceLock<Option<Arc<SoundFont>>> = OnceLock::new();
    FONT.get_or_init(|| {
        let own = rc_runtime::host::env("RC_SOUNDFONT")
            .and_then(|p| rc_runtime::host::read(std::path::Path::new(&p)).ok());
        let bytes = own.as_deref().unwrap_or(BUILT_IN);
        match SoundFont::new(&mut std::io::Cursor::new(bytes)) {
            Ok(f) => Some(Arc::new(f)),
            Err(e) => {
                rc_runtime::log!("[music] the SoundFont cannot be read: {e:?}");
                None
            }
        }
    })
    .clone()
}

/// The piece that plays.
struct Playing {
    sequencer: MidiFileSequencer,
    /// The MCI device id, and the window to notify at the end (0: none).
    device: u32,
    notify: u32,
    started: Stamp,
    length: f64,
    left: Vec<f32>,
    right: Vec<f32>,
}

static PLAYING: Mutex<Option<Playing>> = Mutex::new(None);

/// The music's volume, 0 to 1 (a setting of the shell).
static VOLUME: Mutex<f32> = Mutex::new(1.0);

pub fn set_volume(v: f32) {
    *VOLUME.lock().expect("music") = v.clamp(0.0, 1.0);
}

/// Play the MIDI file `data` (MCI device `device`), notifying `notify` when it ends. Returns
/// false when it cannot be played (no SoundFont, not a MIDI file).
pub fn play(data: &[u8], device: u32, notify: u32) -> bool {
    let Some(font) = font() else {
        return false;
    };
    let midi = match MidiFile::new(&mut std::io::Cursor::new(data)) {
        Ok(m) => Arc::new(m),
        Err(e) => {
            rc_runtime::log!("[music] not a MIDI file: {e:?}");
            return false;
        }
    };
    let settings = SynthesizerSettings::new(rc_platform::audio::RATE as i32);
    let Ok(synth) = Synthesizer::new(&font, &settings) else {
        return false;
    };
    let mut sequencer = MidiFileSequencer::new(synth);
    sequencer.play(&midi, false);
    *PLAYING.lock().expect("music") = Some(Playing {
        sequencer,
        device,
        notify,
        started: Stamp::now(),
        length: midi.get_length(),
        left: Vec::new(),
        right: Vec::new(),
    });
    true
}

/// Stop the piece of MCI device `device` (any piece: `None`).
pub fn stop(device: Option<u32>) {
    let mut p = PLAYING.lock().expect("music");
    if device.is_none() || p.as_ref().is_some_and(|x| Some(x.device) == device) {
        *p = None;
    }
}

/// The piece ended: tell the window that asked.
fn ended(device: u32, notify: u32) {
    if notify != 0 {
        crate::user32::post_input(crate::user32::Msg {
            hwnd: notify,
            msg: MM_MCINOTIFY,
            wparam: MCI_NOTIFY_SUCCESSFUL,
            lparam: device,
        });
    }
    crate::winmm::piece_ended(device);
}

/// Add the music to the mixer's output (interleaved stereo).
pub fn render_add(out: &mut [f32]) {
    let mut g = PLAYING.lock().expect("music");
    let Some(p) = g.as_mut() else {
        return;
    };
    let frames = out.len() / 2;
    p.left.resize(frames, 0.0);
    p.right.resize(frames, 0.0);
    p.sequencer.render(&mut p.left, &mut p.right);
    let v = *VOLUME.lock().expect("music");
    for (i, o) in out.as_chunks_mut::<2>().0.iter_mut().enumerate() {
        o[0] += p.left[i] * v;
        o[1] += p.right[i] * v;
    }
    if p.sequencer.end_of_sequence() {
        let (device, notify) = (p.device, p.notify);
        *g = None;
        drop(g);
        ended(device, notify);
    }
}

/// Without an audio device: a piece ends when its time is over (called at every frame).
pub fn poll_clock() {
    if crate::mixer::device_live() {
        return;
    }
    let mut g = PLAYING.lock().expect("music");
    if let Some(p) = g.as_ref() {
        if p.started.elapsed_secs() >= p.length {
            let (device, notify) = (p.device, p.notify);
            *g = None;
            drop(g);
            ended(device, notify);
        }
    }
}
