// SPDX-License-Identifier: MIT
//! The Astérix & Obélix player in a browser: the runtime and the HLE layer for
//! `wasm32-unknown-unknown`, driven by web/player.js (taken over from TechnoMageRecomp).
//!
//! The page instantiates this module, then the game's code (the converter's WebAssembly
//! module, `code.wasm`), which shares this module's memory and function table and calls the
//! runtime through the helper table ([`rc_helpers`]). It hands the code's tables over
//! ([`rc_load_code`]) and runs [`rc_main`] as a JSPI `promising` export. The game's files are
//! the page's (`/game`, the user's writes in `/user`), see `rc_runtime::host`.
//!
//! Exports, all `extern "C"`:
//!
//! | export | what |
//! |---|---|
//! | `rc_alloc(n) -> ptr` | `n` bytes for the page to copy into |
//! | `rc_helpers() -> ptr` | the helper table slots (u32 each) |
//! | `rc_load_code(ptr, len, table_base) -> i32` | the code module's `rc.code` section; 0 or an error |
//! | `rc_main() -> i32` | run the game (suspends); its exit code, or 2 on an error |
//! | `rc_thread_main(id)` | guest thread `id`'s body (suspends) |
//! | `rc_key(scan, vk, down)`, `rc_mouse(dx, dy)`, `rc_button(b, down)`, `rc_wheel(dz)`, `rc_cursor(x, y)`, `rc_pad(buttons, x, y)`, `rc_pad_connected(on)` | input |
//! | `rc_mix(ptr, n)` | `n` interleaved stereo f32 samples at 44.1 kHz into `ptr` |
//! | `rc_show_fps() -> u32`, `rc_fps() -> f32` | the frame rate, and whether to show it |
//! | `rc_scale() -> u32` | how the picture is enlarged: 0 smooth, 1 sharp, 2 OmniScale, 3 Super-xBR, 4 MMPX, 5 CRT |
//! | `rc_scale_plan(scale, w, h, place_w, place_h) -> ptr` | how a scaler draws a `w × h` picture into its place (`rc_platform::chain::plan`): u32s, the passes' count, each pass's shader, width and height, then the last step's shader (`u32::MAX`: linear); null for smooth and sharp |
//! | `rc_shader_glsl(i) -> ptr`, `rc_shader_glsl_len(i) -> n` | scaler shader `i`'s body (UTF-8), its function as `scaler_run(position, output_resolution)` |
//!
//! | `rc_output(w, h)` | the size the page shows the picture at |
//!
//! | `rc_rumble() -> n`, `rc_rumble_by_touch() -> on` | the rumble now, 0 to 1000; whether it is the device's (played by touch) |
//! | `rc_touch_screen(w, h)`, `rc_finger(id, phase, x, y) -> taken`, `rc_touch_used(on)` | the on-screen controls, on the page |
//! | `rc_touch_key() -> u32`, `rc_touch_picture() -> ptr` | their layer (RGBA of the page's size) when it changed |
//! | `rc_fps_picture_key()`, `rc_fps_picture_size()`, `rc_fps_picture()`, `rc_fps_own_font()` | the frame rate's label in the game's font (and none in the page's while it is not drawn) |
//!
//! The player's other exports (`rc_pad_style`, `rc_hardware_cursor`) belong to TechnoMage's
//! options and do nothing here.

/// The game project's changes and the program's settings, as in the native shell.
#[cfg(target_family = "wasm")]
#[path = "../../asterix/src/patches.rs"]
mod patches;

#[cfg(target_family = "wasm")]
#[path = "../../asterix/src/settings.rs"]
mod settings;

#[cfg(target_family = "wasm")]
#[path = "../../asterix/src/wide.rs"]
mod wide;

#[cfg(target_family = "wasm")]
#[path = "../../asterix/src/frame.rs"]
mod frame;

#[cfg(target_family = "wasm")]
#[path = "../../asterix/src/developer.rs"]
mod developer;

#[cfg(target_family = "wasm")]
#[path = "../../asterix/src/smooth.rs"]
mod smooth;

#[cfg(target_family = "wasm")]
#[path = "../../asterix/src/label.rs"]
mod label;

#[cfg(target_family = "wasm")]
#[path = "../../asterix/src/haptics.rs"]
mod haptics;

#[cfg(target_family = "wasm")]
#[path = "../../asterix/src/language.rs"]
mod language;

#[cfg(target_family = "wasm")]
mod web {
    use rc_platform::Input;
    use rc_runtime::host;
    use std::path::Path;

    const EXE: &str = "obelixw.exe";
    const GAME_ROOT: &str = "C:\\ASTERIX";

    #[link(wasm_import_module = "rc_js")]
    unsafe extern "C" {
        /// A frame: RGBA8, `width * height * 4` bytes at `ptr`.
        fn present_js(ptr: *const u8, width: u32, height: u32);
    }

    fn present(f: &rc_platform::Frame) {
        // The on-screen controls are the page's layer over everything (`rc_touch_picture`).
        // SAFETY: the frame's pixels are valid for the call.
        unsafe { present_js(f.rgba.as_ptr(), f.width, f.height) }
    }

    #[no_mangle]
    pub extern "C" fn rc_alloc(n: usize) -> *mut u8 {
        Box::leak(vec![0u8; n].into_boxed_slice()).as_mut_ptr()
    }

    #[no_mangle]
    pub extern "C" fn rc_helpers() -> *const *const () {
        rc_runtime::native::helper_table().as_ptr()
    }

    /// # Safety
    ///
    /// `ptr` must hold `len` bytes (from [`rc_alloc`]).
    #[no_mangle]
    pub unsafe extern "C" fn rc_load_code(ptr: *const u8, len: usize, table_base: u32) -> i32 {
        // SAFETY: the caller's promise.
        let b = unsafe { std::slice::from_raw_parts(ptr, len) };
        match rc_runtime::native::load_wasm(b, table_base) {
            Ok(l) => {
                rc_runtime::log!("asterix: {} functions as WebAssembly", l.functions);
                0
            }
            Err(e) => {
                rc_runtime::log!("asterix: the game's code: {e}");
                1
            }
        }
    }

    /// The file in `dir` whose name matches `name` case-insensitively.
    fn find(dir: &Path, name: &str) -> Option<std::path::PathBuf> {
        host::read_dir(dir)?
            .into_iter()
            .find(|n| n.eq_ignore_ascii_case(name))
            .map(|n| dir.join(n))
    }

    fn run() -> Result<i32, String> {
        let dir = Path::new("/game");
        let exe_path = find(dir, EXE).ok_or("no obelixw.exe in the game")?;
        let exe = host::read(&exe_path).map_err(|e| format!("{EXE}: {e}"))?;
        rc_runtime::vfs::set_game(GAME_ROOT, EXE);
        rc_runtime::clock::init_from_env();
        // The program's settings, kept in the browser's storage (the pause menu's OPTIONS).
        let cfg = crate::settings::load(Some(Path::new("/user")));
        // The browser's language (the page passes `navigator.language`), else English.
        let language = host::env("RC_LANGUAGE")
            .or_else(|| crate::settings::current().language)
            .unwrap_or_default();
        let language: String = language
            .chars()
            .take_while(char::is_ascii_alphabetic)
            .collect();
        if !rc_hle::kernel32::set_language(&language) {
            rc_hle::kernel32::set_language("en");
        }
        rc_runtime::vfs::init(dir, Some("/user".into()));
        crate::settings::apply(&cfg);
        rc_hle::register_all();
        crate::patches::register();
        crate::wide::register();
        crate::frame::register();
        crate::developer::register();
        crate::language::register();
        crate::label::register();
        crate::haptics::register();
        crate::patches::set_code_kind("WEBASSEMBLY");
        crate::smooth::register();
        rc_platform::set_present_hook(present);
        if host::env("RC_TRACE").is_some_and(|v| v.contains("imports")) {
            rc_runtime::imports::set_trace(true);
        }
        let mem = rc_runtime::mem::GuestMemory::get(u64::from(rc_runtime::mem::GUEST_TOP)).mem();
        let image = rc_runtime::process::image_of(&exe).map_err(|e| e.to_string())?;
        let module =
            rc_runtime::process::map(mem, EXE, &image, None, &[]).map_err(|e| e.to_string())?;
        rc_runtime::vm::set_floor(module.base + module.size);
        rc_hle::kernel32::set_image_base(module.base);
        rc_runtime::process::add_module(module.clone());
        rc_runtime::threads::init_main();
        let mut cpu = rc_runtime::Cpu::new(mem);
        rc_runtime::process::main_thread(&mut cpu, module.base);
        rc_runtime::dispatch::dispatch(&mut cpu, module.entry);
        Ok(cpu.r[rc_runtime::cpu::EAX] as i32)
    }

    #[no_mangle]
    pub extern "C" fn rc_main() -> i32 {
        std::panic::set_hook(Box::new(|p| host::log(&format!("asterix: {p}"))));
        match run() {
            Ok(c) => c,
            Err(e) => {
                rc_runtime::log!("asterix: {e}");
                2
            }
        }
    }

    #[no_mangle]
    pub extern "C" fn rc_thread_main(id: u32) {
        rc_runtime::threads::thread_main(id);
    }

    #[no_mangle]
    pub extern "C" fn rc_key(scan: u32, vk: u32, down: u32) {
        rc_platform::input(Input::Key {
            scan: scan as u8,
            vk,
            down: down != 0,
            repeat: false,
        });
    }

    #[no_mangle]
    pub extern "C" fn rc_mouse(dx: i32, dy: i32) {
        rc_platform::input(Input::MouseMotion { dx, dy });
    }

    #[no_mangle]
    pub extern "C" fn rc_button(button: u32, down: u32) {
        rc_platform::input(Input::MouseButton {
            button: button as u8,
            down: down != 0,
        });
    }

    #[no_mangle]
    pub extern "C" fn rc_wheel(dz: i32) {
        rc_platform::input(Input::Wheel { dz });
    }

    #[no_mangle]
    pub extern "C" fn rc_cursor(x: i32, y: i32) {
        rc_platform::input(Input::Cursor { x, y });
    }

    /// The gamepads as one joystick: `rc_platform::pad`'s buttons, the direction (-32768 to
    /// 32767, y down). A gamepad reporting makes the joystick present.
    #[no_mangle]
    pub extern "C" fn rc_pad(buttons: u32, x: i32, y: i32) {
        rc_platform::pad::set_connected(true);
        rc_platform::input(Input::Pad {
            buttons: buttons as u16,
            x: x.clamp(-32768, 32767) as i16,
            y: y.clamp(-32768, 32767) as i16,
        });
    }

    /// Whether a gamepad is connected (the page's `gamepadconnected`/`gamepaddisconnected`).
    #[no_mangle]
    pub extern "C" fn rc_pad_connected(on: u32) {
        rc_platform::pad::set_connected(on != 0);
    }

    /// # Safety
    ///
    /// `ptr` must hold `n` f32 (from [`rc_alloc`]).
    #[no_mangle]
    pub unsafe extern "C" fn rc_mix(ptr: *mut f32, n: usize) {
        // SAFETY: the caller's promise.
        let out = unsafe { std::slice::from_raw_parts_mut(ptr, n) };
        rc_platform::audio::mix(out);
    }

    /// How the page enlarges the picture: 0 smooth, 1 sharp; 2 OmniScale, 3 Super-xBR, 4 MMPX,
    /// 5 CRT
    /// (`web/scale.js`, on the GPU at the size it is shown in, [`rc_scale_plan`]).
    #[no_mangle]
    pub extern "C" fn rc_scale() -> u32 {
        rc_platform::render::scale() as u32
    }

    /// How scaler `scale` (as [`rc_scale`]) draws a `w × h` picture into a `place_w ×
    /// place_h` place (`rc_platform::chain::plan`), for `web/scale.js`: u32s, the passes' count,
    /// each pass's shader ([`rc_shader_glsl`]), width and height, then the last step's shader
    /// (`u32::MAX`: the last pass's picture enlarged linearly). Null for smooth and sharp. Valid
    /// until the next call.
    #[no_mangle]
    pub extern "C" fn rc_scale_plan(
        scale: u32,
        w: u32,
        h: u32,
        place_w: u32,
        place_h: u32,
    ) -> *const u32 {
        use rc_platform::chain::{plan, Last};
        static PLAN: std::sync::Mutex<Vec<u32>> = std::sync::Mutex::new(Vec::new());
        let Some(scale) = rc_platform::render::Scale::from_index(scale) else {
            return std::ptr::null();
        };
        let Some(p) = plan(scale, (w, h), (place_w, place_h)) else {
            return std::ptr::null();
        };
        let mut out = PLAN.lock().unwrap_or_else(|e| e.into_inner());
        out.clear();
        out.push(p.passes.len() as u32);
        for pass in &p.passes {
            out.extend([pass.shader as u32, pass.size.0, pass.size.1]);
        }
        out.push(match p.last {
            Last::Linear => u32::MAX,
            Last::Shader(s) => s as u32,
        });
        out.as_ptr()
    }

    /// Whether the frame rate is shown (the settings' `show_fps`): 1 yes, 0 no.
    #[no_mangle]
    pub extern "C" fn rc_show_fps() -> u32 {
        u32::from(rc_platform::render::show_fps() > 0)
    }

    /// The game's frame rate, frames a second.
    #[no_mangle]
    pub extern "C" fn rc_fps() -> f32 {
        rc_platform::fps::get()
    }

    /// Scaler shader `i`'s body (`platform/shaders/`, the native renderers' too) with its
    /// function as `scaler_run(position, output_resolution)`, for `web/scale.js`: its
    /// address (null past the last); [`rc_shader_glsl_len`] its length.
    #[no_mangle]
    pub extern "C" fn rc_shader_glsl(i: u32) -> *const u8 {
        shader_text(i).map_or(std::ptr::null(), str::as_ptr)
    }

    #[no_mangle]
    pub extern "C" fn rc_shader_glsl_len(i: u32) -> usize {
        shader_text(i).map_or(0, str::len)
    }

    fn shader_text(i: u32) -> Option<&'static str> {
        use rc_platform::chain::Shader;
        static TEXTS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
        let texts = TEXTS.get_or_init(|| {
            Shader::ALL
                .iter()
                .map(|s| {
                    format!(
                        "{}\nvec4 scaler_run(vec2 position, vec2 output_resolution) {{\n  return {}(position, output_resolution);\n}}\n",
                        s.body(),
                        s.function()
                    )
                })
                .collect()
        });
        texts.get(i as usize).map(String::as_str)
    }

    /// The size the page shows the picture at (pixels): a wide view as wide as it.
    #[no_mangle]
    pub extern "C" fn rc_output(width: u32, height: u32) {
        rc_platform::render::set_output_size(width, height);
    }

    // Options of TechnoMage's the player still calls: nothing to do here.

    /// The page's size in CSS pixels: the on-screen controls are laid out on it (in the bars
    /// beside or below the picture too).
    #[no_mangle]
    pub extern "C" fn rc_touch_screen(width: u32, height: u32) {
        rc_platform::touch::set_frame(width.max(1), height.max(1));
    }

    /// A finger (phase 0 down, 1 moved, 2 lifted) at (x, y) of the page, in ten-thousandths of
    /// its width and height: 1 when the on-screen controls took it.
    #[no_mangle]
    pub extern "C" fn rc_finger(id: u32, phase: u32, x: i32, y: i32) -> u32 {
        let (w, h) = rc_platform::touch::screen();
        let fx = x as f32 * w as f32 / 10_000.0;
        let fy = y as f32 * h as f32 / 10_000.0;
        u32::from(rc_platform::touch::finger(u64::from(id), phase, fx, fy))
    }

    /// What the controls' layer shows now (0: hidden); it changes when they do.
    #[no_mangle]
    pub extern "C" fn rc_touch_key() -> u32 {
        let (w, h) = rc_platform::touch::screen();
        rc_platform::touch::overlay_key(w, h).map_or(0, |k| (k ^ (k >> 32)) as u32 | 1)
    }

    /// The controls' layer: RGBA of the page's size (`rc_touch_screen`), straight alpha.
    #[no_mangle]
    pub extern "C" fn rc_touch_picture() -> *const u8 {
        static PICTURE: std::sync::Mutex<Vec<u8>> = std::sync::Mutex::new(Vec::new());
        let (w, h) = rc_platform::touch::screen();
        let mut p = PICTURE.lock().expect("touch");
        *p = rc_platform::touch::overlay(w, h).unwrap_or_default();
        p.as_ptr()
    }

    /// The frame rate's label in the game's font: its number (0: none), its size
    /// (`width << 16 | height`) and its RGBA.
    #[no_mangle]
    pub extern "C" fn rc_fps_picture_key() -> u32 {
        rc_platform::hud::picture().map_or(0, |p| p.3 as u32)
    }

    /// 1: the label is the game's font only (none until it is drawn).
    #[no_mangle]
    pub extern "C" fn rc_fps_own_font() -> u32 {
        u32::from(rc_platform::hud::own_font())
    }

    #[no_mangle]
    pub extern "C" fn rc_fps_picture_size() -> u32 {
        rc_platform::hud::picture().map_or(0, |p| (p.1 << 16) | p.2)
    }

    #[no_mangle]
    pub extern "C" fn rc_fps_picture() -> *const u8 {
        static PICTURE: std::sync::Mutex<Option<std::sync::Arc<Vec<u8>>>> =
            std::sync::Mutex::new(None);
        let mut p = PICTURE.lock().expect("label");
        *p = rc_platform::hud::picture().map(|p| p.0);
        p.as_ref().map_or(std::ptr::null(), |v| v.as_ptr())
    }

    /// The mouse was used (0: the on-screen controls hide, as `auto` has it).
    #[no_mangle]
    pub extern "C" fn rc_touch_used(on: u32) {
        rc_platform::touch::set_used(on != 0);
    }

    #[no_mangle]
    pub extern "C" fn rc_pad_style(_style: u32) {}

    /// The gamepads' rumble now (0 to 1000): the game's latest request while it lasts.
    #[no_mangle]
    pub extern "C" fn rc_rumble() -> u32 {
        use std::sync::Mutex;
        // The request played and when it ends (host nanoseconds).
        static PLAYING: Mutex<(u64, u32, u64)> = Mutex::new((0, 0, 0));
        let (seq, strength, ms) = rc_platform::rumble::latest();
        let now = host::monotonic_ns();
        let mut p = PLAYING.lock().expect("rumble");
        if seq != p.0 {
            *p = (seq, strength, now + u64::from(ms) * 1_000_000);
        }
        if now < p.2 {
            p.1
        } else {
            0
        }
    }

    /// 1: the game is played by touch, the rumble is the device's (`navigator.vibrate`).
    #[no_mangle]
    pub extern "C" fn rc_rumble_by_touch() -> u32 {
        u32::from(rc_platform::rumble::by_touch())
    }

    #[no_mangle]
    pub extern "C" fn rc_hardware_cursor(_on: u32) {}
}
