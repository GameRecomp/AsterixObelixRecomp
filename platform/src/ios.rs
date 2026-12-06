// SPDX-License-Identifier: MIT
//! iOS: UIKit runs the app, SDL inside it (`SDL_RunApp`, which starts UIKit's application and
//! calls the program's main on its main thread). The program's code comes from the program
//! itself (the converter writes it into a section the shell reserves, `rc_convert::macho`);
//! the settings and saves go to the app's Documents (shown by the Files app).

use std::ffi::{c_char, c_int};
use std::sync::OnceLock;

static MAIN: OnceLock<fn() -> i32> = OnceLock::new();

unsafe extern "C" fn app_main(_argc: c_int, _argv: *mut *mut c_char) -> c_int {
    MAIN.get().map_or(1, |f| f())
}

/// Run `main` the way iOS wants an SDL program run; returns its exit code.
pub fn run_app(main: fn() -> i32) -> i32 {
    let _ = MAIN.set(main);
    // SAFETY: SDL starts UIKit and calls `app_main` (a valid function) with no arguments.
    unsafe {
        sdl3::sys::main::SDL_RunApp(
            0,
            std::ptr::null_mut(),
            Some(app_main),
            std::ptr::null_mut(),
        )
    }
}
