// SPDX-License-Identifier: MIT
//! The desktop program: the shell (`lib.rs`) run from the command line.
//!
//! On Windows a window program (no console window of its own when started from Explorer); from
//! a command prompt it writes to that prompt's console (`rc_platform::windows::attach_console`).
#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() -> std::process::ExitCode {
    #[cfg(windows)]
    rc_platform::windows::attach_console();
    // iOS: UIKit runs the app, and the program inside it.
    #[cfg(all(target_os = "ios", feature = "window"))]
    return std::process::ExitCode::from(rc_platform::ios::run_app(|| {
        let _ = asterix::main();
        0
    }) as u8);
    #[allow(unreachable_code)]
    asterix::main()
}
