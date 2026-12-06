// SPDX-License-Identifier: MIT
//! The SDL3 window (through the `sdl3` crate): the game's frames as a streaming texture scaled by
//! SDL's renderer (whichever GPU API it picks: Vulkan, Direct3D, Metal, OpenGL) with their
//! proportions kept, the keyboard, the mouse and gamepads, and the sound as an audio stream.
//!
//! The guest runs on a thread of its own ([`run`]'s `guest`); this thread (the program's main
//! thread, as SDL wants it) runs the event loop and shows each frame the guest hands over
//! (`crate::submit_frame`).

use crate::screen::{Over, Screen};
use crate::{audio, input, letterbox, pad, render, Input};
use sdl3::audio::{AudioCallback, AudioFormat, AudioSpec, AudioStream};
use sdl3::event::{Event, WindowEvent};
use sdl3::gamepad::{Axis, Button, Gamepad};
use sdl3::joystick::JoystickId;
use sdl3::keyboard::Scancode;
use sdl3::mouse::MouseButton;
use sdl3::render::FRect;
use std::collections::BTreeMap;
use std::time::Duration;

/// The sound: the HLE layer's mixer pulled by SDL's audio thread.
struct Mixer {
    buf: Vec<f32>,
}

impl AudioCallback<f32> for Mixer {
    fn callback(&mut self, stream: &mut AudioStream, requested: i32) {
        // `requested` counts samples (both channels), rounded to whole frames.
        let n = (requested.max(0) as usize + 1) & !1;
        self.buf.resize(n, 0.0);
        audio::mix(&mut self.buf);
        let _ = stream.put_data_f32(&self.buf);
    }
}

/// The gamepads as one: buttons held and the left stick.
#[derive(Default)]
struct Pads {
    open: BTreeMap<JoystickId, Gamepad>,
    buttons: u16,
    stick: (i16, i16),
    dpad: (i16, i16),
    last: Option<(u16, i16, i16)>,
}

impl Pads {
    fn button(&mut self, b: Button, down: bool) {
        let bit = match b {
            Button::South => pad::SOUTH,
            Button::East => pad::EAST,
            Button::West => pad::WEST,
            Button::North => pad::NORTH,
            Button::Back => pad::BACK,
            Button::Start => pad::START,
            Button::LeftShoulder => pad::LEFT_SHOULDER,
            Button::RightShoulder => pad::RIGHT_SHOULDER,
            Button::DPadLeft => return self.dpad_dir(0, -1, down),
            Button::DPadRight => return self.dpad_dir(0, 1, down),
            Button::DPadUp => return self.dpad_dir(1, -1, down),
            Button::DPadDown => return self.dpad_dir(1, 1, down),
            _ => return,
        };
        if down {
            self.buttons |= bit;
        } else {
            self.buttons &= !bit;
        }
    }

    fn dpad_dir(&mut self, axis: usize, dir: i16, down: bool) {
        let v = if axis == 0 {
            &mut self.dpad.0
        } else {
            &mut self.dpad.1
        };
        if down {
            *v = dir;
        } else if *v == dir {
            *v = 0;
        }
    }

    fn axis(&mut self, a: Axis, value: i16) {
        let trigger = |bits: &mut u16, bit: u16| {
            if value > 16_000 {
                *bits |= bit;
            } else {
                *bits &= !bit;
            }
        };
        match a {
            Axis::LeftX => self.stick.0 = value,
            Axis::LeftY => self.stick.1 = value,
            Axis::TriggerLeft => trigger(&mut self.buttons, pad::LEFT_TRIGGER),
            Axis::TriggerRight => trigger(&mut self.buttons, pad::RIGHT_TRIGGER),
            _ => {}
        }
    }

    /// The joystick's state to the HLE layer when it changed.
    fn report(&mut self) {
        let dir = |stick: i16, d: i16| match d {
            -1 => -32768,
            1 => 32767,
            _ if stick.unsigned_abs() < 8000 => 0,
            _ => stick,
        };
        let now = (
            self.buttons,
            dir(self.stick.0, self.dpad.0),
            dir(self.stick.1, self.dpad.1),
        );
        if self.last != Some(now) {
            self.last = Some(now);
            input(Input::Pad {
                buttons: now.0,
                x: now.1,
                y: now.2,
            });
        }
    }
}

/// The exit the game's thread asked for (`exit_from_guest`): its code, or none yet.
static EXIT: std::sync::Mutex<Option<i32>> = std::sync::Mutex::new(None);

/// End the program from the game's thread: the window's thread leaves its loop (it may be inside
/// the graphics driver now, which the process's exit handlers tear down) and ends the process;
/// this thread waits for that.
pub fn exit_from_guest(code: i32) -> ! {
    *EXIT.lock().expect("exit") = Some(code);
    loop {
        std::thread::park();
    }
}

/// What the window shows of the program: its title, its application id (reverse DNS: Wayland's
/// app id and X11's `WM_CLASS`, which the desktop entry's `StartupWMClass` names) and its icon
/// (RGBA, `icon_size` square; the task bar's and the window's).
pub struct App<'a> {
    pub title: &'a str,
    pub id: &'a str,
    pub version: &'a str,
    pub icon: &'a [u8],
    pub icon_size: u32,
}

/// Open the window and run the game: `guest` on a thread of its own, the event loop here.
/// Returns when the window is closed or the guest ends (the process exits then, from this
/// thread, after the window and its renderer are gone).
pub fn run(app: &App, guest: impl FnOnce() + Send + 'static) -> ! {
    match window_loop(app, guest) {
        Ok(code) => std::process::exit(code),
        Err(e) => {
            eprintln!("SDL: {e}");
            std::process::exit(2);
        }
    }
}

/// The system's character set for C code (X11 only): SDL hands the window's title to X11's
/// `WM_NAME` converted for the C locale, which a Rust program leaves at "C", Latin-1 to X, so
/// every UTF-8 letter beyond ASCII became two ("AstÃ©rix" in a window manager that shows
/// `WM_NAME`). The locale's, or C.UTF-8 where it has none in UTF-8.
fn use_system_charset() {
    #[cfg(all(
        unix,
        not(any(
            target_os = "macos",
            target_os = "ios",
            target_os = "android",
            target_os = "horizon",
            target_os = "vita"
        ))
    ))]
    {
        use sdl3::libc::{setlocale, LC_CTYPE};
        // SAFETY: called before SDL starts, while no other thread uses the C locale; the
        // strings are static and NUL-terminated.
        unsafe {
            let set = setlocale(LC_CTYPE, c"".as_ptr());
            let utf8 = !set.is_null() && {
                let name = std::ffi::CStr::from_ptr(set)
                    .to_string_lossy()
                    .to_ascii_lowercase();
                name.contains("utf-8") || name.contains("utf8")
            };
            if !utf8 {
                setlocale(LC_CTYPE, c"C.UTF-8".as_ptr());
            }
        }
    }
}

/// The program's name, version and id for SDL (before it starts): the id becomes the window's
/// app id (Wayland) and class (X11).
fn set_metadata(app: &App) {
    use std::ffi::CString;
    sdl3::hint::set("SDL_APP_ID", app.id);
    let (Ok(name), Ok(version), Ok(id)) = (
        CString::new(app.title),
        CString::new(app.version),
        CString::new(app.id),
    ) else {
        return;
    };
    // SAFETY: three valid C strings, copied by SDL.
    unsafe {
        sdl3::sys::init::SDL_SetAppMetadata(name.as_ptr(), version.as_ptr(), id.as_ptr());
    }
}

/// The icon on the window (its title bar and the task bar).
fn set_icon(window: &sdl3::video::Window, app: &App) {
    let n = app.icon_size;
    if n == 0 || app.icon.len() != (n * n * 4) as usize {
        return;
    }
    let mut px = app.icon.to_vec();
    let Ok(surface) =
        sdl3::surface::Surface::from_data(&mut px, n, n, n * 4, sdl3::pixels::PixelFormat::RGBA32)
    else {
        return;
    };
    // SAFETY: the window and the surface are alive; SDL copies the pixels.
    unsafe {
        sdl3::sys::video::SDL_SetWindowIcon(window.raw(), surface.raw());
    }
}

fn window_loop(app: &App, guest: impl FnOnce() + Send + 'static) -> Result<i32, String> {
    let e = |x: &dyn std::fmt::Display| x.to_string();
    use_system_charset();
    sdl3::hint::set("SDL_RENDER_VSYNC", "1");
    // Fingers are the on-screen controls', not a mouse's.
    sdl3::hint::set("SDL_TOUCH_MOUSE_EVENTS", "0");
    // Android: the back button as a key (Esc: the pause menu), not the end of the app.
    sdl3::hint::set("SDL_ANDROID_TRAP_BACK_BUTTON", "1");
    set_metadata(app);
    let sdl = sdl3::init().map_err(|x| e(&x))?;
    // The app into the background and back (Android, iOS): seen at once by a watch (the event
    // loop is held while the app is paused, and sees them only after).
    // SAFETY: SDL is initialised; the callback is a plain function for the program's life.
    unsafe {
        sdl3::sys::events::SDL_AddEventWatch(Some(app_state), std::ptr::null_mut());
    }
    let video = sdl.video().map_err(|x| e(&x))?;
    // The window and its renderer: GPU (Vulkan, Metal), OpenGL or SDL's usual (`screen`).
    // `RC_WINDOW_SIZE=WxH`: another size than 1280 × 960 (checks of the picture at a size).
    let size = std::env::var("RC_WINDOW_SIZE")
        .ok()
        .and_then(|v| {
            let (w, h) = v.split_once('x')?;
            Some((w.parse().ok()?, h.parse().ok()?))
        })
        .unwrap_or((1280, 960));
    let mut screen = Screen::open(&video, app.title, size)?;
    render::set_shaders(screen.shades(render::Scale::Crt));
    set_icon(screen.window(), app);
    // It shows the frames, at the display's refresh: vsync paces the game by it.
    render::set_window_shows_frames(true);

    // The sound: silent when there is no device.
    let audio_sub = sdl.audio().map_err(|x| e(&x))?;
    let spec = AudioSpec {
        freq: Some(audio::RATE as i32),
        channels: Some(2),
        format: Some(AudioFormat::f32_sys()),
    };
    let stream = audio_sub
        .open_playback_stream(&spec, Mixer { buf: Vec::new() })
        .map_err(|x| eprintln!("SDL: no sound ({x})"))
        .ok();
    if let Some(s) = &stream {
        let _ = s.resume();
    }

    let gamepad_sub = sdl.gamepad().map_err(|x| e(&x))?;
    let mut pads = Pads::default();
    let mut events = sdl.event_pump().map_err(|x| e(&x))?;

    // The guest: its end ends the program. Its calls nest on this stack (the PlayStation
    // Vita's memory is smaller, and so is the stack there).
    std::thread::Builder::new()
        .name("guest".into())
        .stack_size(if cfg!(target_os = "vita") {
            8 << 20
        } else {
            64 << 20
        })
        .spawn(move || {
            #[cfg(target_os = "vita")]
            crate::vita::lower_priority();
            guest();
            exit_from_guest(0);
        })
        .map_err(|x| e(&x))?;

    let mut shown = 0u64;
    let mut rumbled = crate::rumble::latest().0;
    // The key Android's back button pressed (it acts as a gamepad's Start).
    let mut back_as: Option<(u8, u32)> = None;
    // When to open the renderer anew (its context or the window's surface was lost), and whether
    // the app went to the background (Android) since.
    let mut rebuild: Option<std::time::Instant> = None;
    let mut backgrounded = false;
    // The device's own vibration, for a player who plays by touch (opened when first wanted).
    let mut device: Option<Option<crate::device_haptic::Device>> = None;
    // The Switch: its controllers' rumble and its touch screen, through libnx (SDL's Switch
    // backend has neither).
    #[cfg(target_os = "horizon")]
    let mut switch_rumble = crate::horizon_hid::Rumble::default();
    #[cfg(target_os = "horizon")]
    let mut switch_touch = crate::horizon_hid::Touch::default();
    // Android, iOS and the Switch: opened as the whole screen and kept so (`screen::MOBILE`).
    let mut fullscreen = crate::screen::MOBILE;
    let mut scale = render::scale();
    // The game's frame size (the texture's may be larger: OmniScale), for the pointer.
    let mut frame_size = (0, 0);
    let mut alt = false;
    let mut window_shot = window_shot();
    // The frame rate's label as last made: its text and picture.
    let mut label = (String::new(), (Vec::new(), 0, 0));
    // What the on-screen controls' layer shows (its key; 0 hidden).
    let mut touch_key = 0u64;
    loop {
        // Events: a short wait so a frame is shown as soon as it comes.
        let first = events.wait_event_timeout(Duration::from_millis(2));
        for ev in first
            .into_iter()
            .chain(events.poll_iter().collect::<Vec<_>>())
        {
            match ev {
                Event::Quit { .. } => return Ok(0),
                Event::KeyDown {
                    scancode: Some(sc),
                    repeat,
                    ..
                } => {
                    if matches!(sc, Scancode::LAlt | Scancode::RAlt) {
                        alt = true;
                    }
                    // A keyboard in use (auto: the on-screen controls hide); not Android's back
                    // button, which comes as a key.
                    if !repeat && sc != Scancode::AcBack && crate::touch::shown() {
                        crate::touch::set_used(false);
                    }
                    if sc == Scancode::F11 || (alt && sc == Scancode::Return) {
                        if !repeat {
                            render::toggle_fullscreen();
                        }
                        continue;
                    }
                    // Android's back button as a gamepad's Start (Esc in a level, Enter elsewhere,
                    // where Esc would end the game): the key chosen when it goes down.
                    let k = if sc == Scancode::AcBack {
                        if repeat {
                            back_as
                        } else {
                            back_as = crate::pad::start_key().or(key(sc));
                            back_as
                        }
                    } else {
                        key(sc)
                    };
                    if let Some((scan, vk)) = k {
                        input(Input::Key {
                            scan,
                            vk,
                            down: true,
                            repeat,
                        });
                    }
                }
                Event::KeyUp {
                    scancode: Some(sc), ..
                } => {
                    if matches!(sc, Scancode::LAlt | Scancode::RAlt) {
                        alt = false;
                    }
                    let k = if sc == Scancode::AcBack {
                        back_as.take()
                    } else {
                        key(sc)
                    };
                    if let Some((scan, vk)) = k {
                        input(Input::Key {
                            scan,
                            vk,
                            down: false,
                            repeat: false,
                        });
                    }
                }
                Event::MouseMotion {
                    x, y, xrel, yrel, ..
                } => {
                    input(Input::MouseMotion {
                        dx: xrel as i32,
                        dy: yrel as i32,
                    });
                    if let Some(p) = to_frame(&screen, frame_size, x, y) {
                        input(Input::Cursor { x: p.0, y: p.1 });
                    }
                }
                Event::FingerDown {
                    finger_id, x, y, ..
                }
                | Event::FingerMotion {
                    finger_id, x, y, ..
                }
                | Event::FingerUp {
                    finger_id, x, y, ..
                }
                | Event::FingerCanceled {
                    finger_id, x, y, ..
                } => {
                    // The on-screen controls, in the window's pixels (SDL: 0 to 1 of the
                    // window), where they are laid out (the bars beside the picture too).
                    let phase = match ev {
                        Event::FingerDown { .. } => 0,
                        Event::FingerMotion { .. } => 1,
                        _ => 2,
                    };
                    let (ow, oh) = screen.output_size();
                    crate::touch::finger(finger_id, phase, x * ow as f32, y * oh as f32);
                }
                Event::MouseButtonDown { mouse_btn, .. }
                | Event::MouseButtonUp { mouse_btn, .. } => {
                    let down = matches!(ev, Event::MouseButtonDown { .. });
                    // The mouse in use: the on-screen controls (auto) hide.
                    if down && crate::touch::shown() {
                        crate::touch::set_used(false);
                    }
                    let button = match mouse_btn {
                        MouseButton::Left => 0,
                        MouseButton::Right => 1,
                        MouseButton::Middle => 2,
                        _ => continue,
                    };
                    input(Input::MouseButton { button, down });
                }
                Event::MouseWheel { integer_y, .. } => input(Input::Wheel {
                    dz: integer_y * 120,
                }),
                Event::GamepadAdded { which, .. } => {
                    if let Ok(g) = gamepad_sub.open(which) {
                        pads.open.insert(which, g);
                    }
                    pad::set_connected(!pads.open.is_empty());
                }
                Event::GamepadRemoved { which, .. } => {
                    pads.open.remove(&which);
                    pad::set_connected(!pads.open.is_empty());
                }
                Event::GamepadButtonDown { button, .. } => {
                    // A gamepad in use (auto: the on-screen controls hide).
                    if crate::touch::shown() {
                        crate::touch::set_used(false);
                    }
                    pads.button(button, true)
                }
                Event::GamepadButtonUp { button, .. } => pads.button(button, false),
                Event::GamepadAxisMotion { axis, value, .. } => {
                    if value.unsigned_abs() > 16_000 && crate::touch::shown() {
                        crate::touch::set_used(false);
                    }
                    pads.axis(axis, value)
                }
                Event::Window {
                    win_event: WindowEvent::PixelSizeChanged(..),
                    ..
                } => shown = 0, // drawn again at the new size
                // The render targets reset (their content lost): made again, the frame drawn.
                Event::RenderTargetsReset { .. } => {
                    screen.reset();
                    // The on-screen controls' picture made again too (it is handed over only
                    // when it changes).
                    touch_key = 0;
                    shown = 0;
                }
                // The render device lost, or (Android) back from the background, where the
                // window's surface and the renderer's context were gone: the renderer opened
                // anew once the surface is back (below).
                Event::RenderDeviceReset { .. } => rebuild = Some(std::time::Instant::now()),
                // Only after the app was in the background: SDL reports the foreground at the
                // start too, where the renderer has just been opened (and opening it again at
                // once can fail).
                Event::AppDidEnterBackground { .. } => backgrounded = true,
                Event::AppDidEnterForeground { .. }
                    if cfg!(target_os = "android") && std::mem::take(&mut backgrounded) =>
                {
                    rebuild = Some(std::time::Instant::now());
                }
                // The window shown again: its surface may be new, the last frame drawn on it at
                // once.
                Event::Window {
                    win_event: WindowEvent::Exposed | WindowEvent::Restored | WindowEvent::Shown,
                    ..
                } => shown = 0,
                // Fast forward and rewind let go: their release goes to another window.
                Event::Window {
                    win_event: WindowEvent::FocusLost,
                    ..
                } => crate::controls::release_all(),
                _ => {}
            }
        }
        pads.report();
        // The game's rumble: the device itself when the player plays by touch (a phone), else
        // every gamepad.
        let (seq, strength, ms) = crate::rumble::latest();
        if seq != rumbled {
            rumbled = seq;
            if crate::rumble::by_touch() {
                let d = device.get_or_insert_with(crate::device_haptic::Device::open);
                if let Some(d) = d {
                    d.play(strength, ms);
                }
            } else {
                let s = (strength * 65_535 / 1000) as u16;
                for g in pads.open.values_mut() {
                    let _ = g.set_rumble(s, s, ms);
                }
                #[cfg(target_os = "horizon")]
                switch_rumble.start(strength, ms);
            }
        }
        #[cfg(target_os = "horizon")]
        {
            switch_rumble.tick();
            let (ow, oh) = screen.output_size();
            for (id, phase, x, y) in switch_touch.poll((ow, oh)) {
                crate::touch::finger(id, phase, x, y);
            }
        }
        // The game ended: leave the loop (the renderer and the window are dropped on the way).
        if let Some(code) = *EXIT.lock().expect("exit") {
            return Ok(code);
        }

        let mut want = render::take_fullscreen_request().unwrap_or(fullscreen);
        if render::take_fullscreen_toggle() {
            want = !want;
        }
        // Android, iOS and the Switch: the settings' and F11's requests ignored.
        if crate::screen::MOBILE {
            want = true;
        }
        if want != fullscreen {
            fullscreen = want;
            let _ = screen.window_mut().set_fullscreen(fullscreen);
            shown = 0;
        }
        // The picture's scaling changed (the options page): drawn again.
        if render::scale() != scale {
            scale = render::scale();
            shown = 0;
        }

        // A renderer to open anew (above): once the window's surface is there, a failed attempt
        // again half a second later.
        if let Some(at) = rebuild {
            if std::time::Instant::now() >= at && screen.surface_ready() {
                screen = screen.rebuild(&video);
                rebuild = None;
                touch_key = 0;
                shown = 0;
            }
        }

        // The latest frame, when there is a new one.
        let n = crate::frame_number();
        if n == shown {
            continue;
        }
        shown = n;
        // The frame copied out (the game goes on meanwhile), enlarged by OmniScale for the
        // window's size when that is the scaling.
        let (rgba, fw, fh) = crate::with_latest_frame(|f| (f.rgba.clone(), f.width, f.height));
        if fw == 0 || fh == 0 {
            continue;
        }
        // The letterbox's colour: the frame's edge's where it is one colour, else black.
        let bars = crate::border_colour(&rgba, fw, fh).unwrap_or([0, 0, 0]);
        frame_size = (fw, fh);
        let output = screen.output_size();
        render::set_output_size(output.0, output.1);
        let (ow, oh) = output;
        let (pixels, w, h, dst, how) = screen.prepare(scale, rgba, (fw, fh));
        screen.draw(&pixels, (w, h), dst, how, bars)?;
        // The on-screen controls over the whole window (in the bars beside or below the
        // picture where there are some), made again only when they change.
        crate::touch::set_frame(ow, oh);
        if let Some(key) = crate::touch::overlay_key(ow, oh) {
            let px = if key == touch_key {
                Vec::new()
            } else {
                touch_key = key;
                crate::touch::overlay(ow, oh).unwrap_or_default()
            };
            let all = FRect::new(0.0, 0.0, ow as f32, oh as f32);
            screen.draw_over(Over::Touch, &px, key, (ow, oh), all)?;
        } else {
            touch_key = 0;
        }
        // The frame rate in the window's top right corner (the settings' `show_fps`): in the
        // game's font, as large as its pixels, where it draws it; else in our own (unless the
        // game has a font of its own for it, not yet drawn).
        if render::show_fps() > 0 && (crate::hud::picture().is_some() || !crate::hud::own_font()) {
            if let Some((px, lw, lh, key)) = crate::hud::picture() {
                let scale = (dst.h / 200.0).floor() as u32;
                let (x, y, pw, ph) = crate::hud::place_picture((lw, lh), output, scale);
                let at = FRect::new(x as f32, y as f32, pw as f32, ph as f32);
                screen.draw_over(Over::Label, &px, key, (lw, lh), at)?;
            } else {
                let text = crate::hud::fps_text(crate::fps::get());
                if label.0 != text {
                    label = (text.clone(), crate::hud::label(&text));
                }
                let (px, lw, lh) = &label.1;
                let (x, y, pw, ph) = crate::hud::place((*lw, *lh), output);
                let key = text
                    .bytes()
                    .fold(7u64, |k, b| k.wrapping_mul(31) + u64::from(b));
                let at = FRect::new(x as f32, y as f32, pw as f32, ph as f32);
                screen.draw_over(Over::Label, px, key, (*lw, *lh), at)?;
            }
        }
        if let Some((at, path)) = &window_shot {
            if n >= *at {
                match screen.save(path) {
                    Ok(()) => eprintln!("SDL: the window's picture (frame {n}) in {path}"),
                    Err(x) => eprintln!("SDL: {path}: {x}"),
                }
                window_shot = None;
            }
        }
        screen.present();
        render::frame_shown(n);
    }
}

/// SDL's event watch: the game suspended while the app is in the background.
unsafe extern "C" fn app_state(
    _: *mut std::ffi::c_void,
    event: *mut sdl3::sys::events::SDL_Event,
) -> bool {
    use sdl3::sys::events::*;
    // SAFETY: SDL hands a valid event; its type is shared by every kind.
    let ty = unsafe { (*event).r#type };
    if ty == SDL_EVENT_WILL_ENTER_BACKGROUND.0 {
        crate::suspend::set(true);
    } else if ty == SDL_EVENT_DID_ENTER_FOREGROUND.0 {
        crate::suspend::set(false);
    }
    true
}

/// `RC_WINDOW_SHOT=N:file.bmp`: the window's picture as drawn, from the first frame numbered `N`
/// or later (the frame's own pixels are `RC_SCREENSHOT`'s).
fn window_shot() -> Option<(u64, String)> {
    let v = std::env::var("RC_WINDOW_SHOT").ok()?;
    let (n, path) = v.split_once(':')?;
    Some((n.parse().ok()?, path.to_string()))
}

/// A point of the window (in window coordinates) in the frame's pixels.
fn to_frame(screen: &Screen, frame: (u32, u32), x: f32, y: f32) -> Option<(i32, i32)> {
    map_point(frame, screen.window().size(), screen.output_size(), x, y)
}

/// A point of a `window`-sized window (in window coordinates) in a `frame`-sized frame shown
/// letterboxed in an `output`-sized drawable (pixels; larger on high pixel density displays),
/// held to the frame's edges. None before the first frame (no size yet).
fn map_point(
    frame: (u32, u32),
    window: (u32, u32),
    output: (u32, u32),
    x: f32,
    y: f32,
) -> Option<(i32, i32)> {
    if frame.0 == 0 || frame.1 == 0 {
        return None;
    }
    let ((ww, wh), (pw, ph)) = (window, output);
    // Window coordinates to output pixels.
    let (x, y) = (
        x * pw as f32 / ww.max(1) as f32,
        y * ph as f32 / wh.max(1) as f32,
    );
    let (lx, ly, lw, lh) = letterbox(frame.0, frame.1, pw, ph);
    if lw <= 0.0 || lh <= 0.0 {
        return None;
    }
    let fx = ((x - lx) * frame.0 as f32 / lw).floor() as i32;
    let fy = ((y - ly) * frame.1 as f32 / lh).floor() as i32;
    Some((
        fx.clamp(0, frame.0 as i32 - 1),
        fy.clamp(0, frame.1 as i32 - 1),
    ))
}

/// A key's scan code (set 1, without the `E0` prefix) and Windows virtual key.
fn key(sc: Scancode) -> Option<(u8, u32)> {
    key_of_usage(sc.to_i32())
}

/// The same by SDL's scancode, which is the key's USB HID usage.
fn key_of_usage(u: i32) -> Option<(u8, u32)> {
    // Letters A–Z (usages 4–29) as their set 1 scan codes.
    const LETTERS: [u8; 26] = [
        0x1e, 0x30, 0x2e, 0x20, 0x12, 0x21, 0x22, 0x23, 0x17, 0x24, 0x25, 0x26, 0x32, 0x31, 0x18,
        0x19, 0x10, 0x13, 0x1f, 0x14, 0x16, 0x2f, 0x11, 0x2d, 0x15, 0x2c,
    ];
    Some(match u {
        4..=29 => (LETTERS[(u - 4) as usize], 0x41 + (u - 4) as u32),
        30..=38 => ((u - 30 + 2) as u8, 0x31 + (u - 30) as u32), // 1–9
        39 => (0x0b, 0x30),                                      // 0
        40 => (0x1c, 0x0d),                                      // Return
        41 => (0x01, 0x1b),                                      // Escape
        42 => (0x0e, 0x08),                                      // Backspace
        43 => (0x0f, 0x09),                                      // Tab
        44 => (0x39, 0x20),                                      // Space
        45 => (0x0c, 0xbd),                                      // -
        46 => (0x0d, 0xbb),                                      // =
        47 => (0x1a, 0xdb),                                      // [
        48 => (0x1b, 0xdd),                                      // ]
        49 => (0x2b, 0xdc),                                      // backslash
        51 => (0x27, 0xba),                                      // ;
        52 => (0x28, 0xde),                                      // '
        53 => (0x29, 0xc0),                                      // `
        54 => (0x33, 0xbc),                                      // ,
        55 => (0x34, 0xbe),                                      // .
        56 => (0x35, 0xbf),                                      // /
        57 => (0x3a, 0x14),                                      // Caps Lock
        58..=67 => ((u - 58 + 0x3b) as u8, 0x70 + (u - 58) as u32), // F1–F10
        68 => (0x57, 0x7a),                                      // F11
        69 => (0x58, 0x7b),                                      // F12
        71 => (0x46, 0x91),                                      // Scroll Lock
        72 => (0x45, 0x13),                                      // Pause
        73 => (0x52, 0x2d),                                      // Insert
        74 => (0x47, 0x24),                                      // Home
        75 => (0x49, 0x21),                                      // Page Up
        76 => (0x53, 0x2e),                                      // Delete
        77 => (0x4f, 0x23),                                      // End
        78 => (0x51, 0x22),                                      // Page Down
        79 => (0x4d, 0x27),                                      // Right
        80 => (0x4b, 0x25),                                      // Left
        81 => (0x50, 0x28),                                      // Down
        82 => (0x48, 0x26),                                      // Up
        83 => (0x45, 0x90),                                      // Num Lock
        84 => (0x35, 0x6f),                                      // keypad /
        85 => (0x37, 0x6a),                                      // keypad *
        86 => (0x4a, 0x6d),                                      // keypad -
        87 => (0x4e, 0x6b),                                      // keypad +
        88 => (0x1c, 0x0d),                                      // keypad Enter
        89 => (0x4f, 0x61),                                      // keypad 1
        90 => (0x50, 0x62),
        91 => (0x51, 0x63),
        92 => (0x4b, 0x64),
        93 => (0x4c, 0x65),
        94 => (0x4d, 0x66),
        95 => (0x47, 0x67),
        96 => (0x48, 0x68),
        97 => (0x49, 0x69),  // keypad 9
        98 => (0x52, 0x60),  // keypad 0
        99 => (0x53, 0x6e),  // keypad .
        224 => (0x1d, 0x11), // left Ctrl
        225 => (0x2a, 0x10), // left Shift
        226 => (0x38, 0x12), // left Alt
        228 => (0x1d, 0x11), // right Ctrl
        229 => (0x36, 0x10), // right Shift
        230 => (0x38, 0x12), // right Alt
        270 => (0x01, 0x1b), // Android's back button (AC_BACK): Esc, the pause menu
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::{key_of_usage, map_point};

    #[test]
    fn points_map_into_the_frame() {
        // Before the first frame (the mouse moved over a new window): nothing, no panic.
        assert_eq!(
            map_point((0, 0), (1280, 960), (1280, 960), 10.0, 10.0),
            None
        );
        // A 640×400 frame in a 1280×960 window: letterboxed, 160 pixels above and below.
        let f = (640, 400);
        assert_eq!(
            map_point(f, (1280, 960), (1280, 960), 640.0, 480.0),
            Some((320, 200))
        );
        // Outside the picture (the black bars): held to the edge.
        assert_eq!(
            map_point(f, (1280, 960), (1280, 960), 0.0, 0.0),
            Some((0, 0))
        );
        assert_eq!(
            map_point(f, (1280, 960), (1280, 960), 1279.0, 959.0),
            Some((639, 399))
        );
        // High pixel density: the window's coordinates are half the drawable's pixels.
        assert_eq!(
            map_point(f, (640, 480), (1280, 960), 320.0, 240.0),
            Some((320, 200))
        );
        // A window of no size (minimised).
        assert_eq!(map_point(f, (0, 0), (0, 0), 5.0, 5.0), None);
    }

    #[test]
    fn keys_map_to_windows_codes() {
        assert_eq!(key_of_usage(4), Some((0x1e, 0x41))); // A
        assert_eq!(key_of_usage(29), Some((0x2c, 0x5a))); // Z
        assert_eq!(key_of_usage(30), Some((0x02, 0x31))); // 1
        assert_eq!(key_of_usage(39), Some((0x0b, 0x30))); // 0
        assert_eq!(key_of_usage(44), Some((0x39, 0x20))); // Space
        assert_eq!(key_of_usage(82), Some((0x48, 0x26))); // Up
        assert_eq!(key_of_usage(69), Some((0x58, 0x7b))); // F12
        assert_eq!(key_of_usage(1000), None);
    }
}
