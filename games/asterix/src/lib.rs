// SPDX-License-Identifier: MIT
//! Astérix & Obélix shell: finds the install (`--game-dir`, `$RC_GAME_DIR`), checks the
//! executable against the lifted builds' hashes, maps it into guest memory and runs its entry
//! point on the runtime, in an SDL3 window.
//!
//! `--check` lists the imports the HLE layer does not implement yet, without running the game.

mod developer;
mod frame;
mod haptics;
mod label;
mod language;
mod patches;
mod settings;
mod smooth;
mod wide;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

// The shards hold the lifted functions; naming them links them in.
use asterix_shard_00 as _;
use asterix_shard_01 as _;
use asterix_shard_02 as _;
use asterix_shard_03 as _;

#[allow(clippy::all)]
mod generated {
    include!(concat!(env!("OUT_DIR"), "/generated.rs"));
}

/// The executable's name in the install, as the game's installer writes it.
pub const EXE: &str = "obelixw.exe";
/// Where the game believes it is installed (the guest's view, `rc_runtime::vfs`).
pub const GAME_ROOT: &str = "C:\\ASTERIX";
/// The application id (reverse DNS): the window's name for the desktop.
pub const APP_ID: &str = "io.github.gamerecomp.asterixobelixrecomp";

struct Args {
    game_dir: Option<PathBuf>,
    check: bool,
    headless: bool,
    language: Option<String>,
}

fn args() -> Args {
    let mut a = Args {
        game_dir: std::env::var_os("RC_GAME_DIR").map(PathBuf::from),
        check: false,
        headless: std::env::var_os("RC_HEADLESS").is_some(),
        language: std::env::var("RC_LANGUAGE").ok(),
    };
    let mut it = std::env::args().skip(1);
    while let Some(x) = it.next() {
        match x.as_str() {
            "--game-dir" => a.game_dir = it.next().map(PathBuf::from),
            "--check" => a.check = true,
            "--headless" => a.headless = true,
            "--language" => a.language = it.next(),
            _ => {}
        }
    }
    a
}

/// The file in `dir` whose name matches `name` case-insensitively.
fn find(dir: &Path, name: &str) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .find_map(|e| {
            e.file_name()
                .to_string_lossy()
                .eq_ignore_ascii_case(name)
                .then(|| e.path())
        })
}

fn sha256_hex(data: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[cfg(rc_have_generated)]
fn lifted() -> &'static [&'static rc_runtime::lifted::GeneratedBinary] {
    generated::set::SET.binaries
}

#[cfg(not(rc_have_generated))]
fn lifted() -> &'static [&'static rc_runtime::lifted::GeneratedBinary] {
    &[]
}

/// A converter package's `data/`: beside this program, or (Windows: one `.exe`) appended to it
/// and unpacked on the first start, or (Android) unpacked from the app's assets, or (the
/// Switch) the program's RomFS.
fn data_dir() -> Option<PathBuf> {
    #[cfg(all(target_os = "android", feature = "window"))]
    return rc_platform::android::bundled_data();
    #[cfg(target_os = "horizon")]
    return Some(PathBuf::from(rc_platform::horizon::PACKAGE_DIR));
    // The PlayStation Vita: a converter package's files are installed with the program (app0:).
    #[cfg(target_os = "vita")]
    return Some(PathBuf::from(rc_platform::vita::PACKAGE_DIR));
    #[allow(unreachable_code)]
    let exe = std::env::current_exe().ok()?;
    if let Some(d) = unpacked(&exe) {
        return Some(d.join("data"));
    }
    exe.parent().map(|d| d.join("data"))
}

/// The files appended to this program, unpacked once into the user's local data (Windows:
/// `%LOCALAPPDATA%\asterixobelixrecomp`, else the user directory); none when it carries none.
fn unpacked(exe: &Path) -> Option<PathBuf> {
    static DIR: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        rc_runtime::bundle::files_in(exe)?;
        let base = std::env::var_os("LOCALAPPDATA")
            .filter(|_| cfg!(windows))
            .map(|d| PathBuf::from(d).join("asterixobelixrecomp"))
            .or_else(user_dir)?;
        eprintln!("asterix: the game's files in {}", base.display());
        match rc_runtime::bundle::unpack(exe, &base) {
            Ok(d) => d,
            Err(e) => {
                eprintln!("asterix: unpacking the game's files: {e}");
                None
            }
        }
    })
    .clone()
}

fn run(a: &Args) -> Result<ExitCode, String> {
    // In a converter package the game's files are in data/game beside the program.
    let packaged = data_dir().map(|d| d.join("game")).filter(|d| d.is_dir());
    // The PlayStation Vita: the game's files on the memory card.
    #[cfg(target_os = "vita")]
    let packaged = packaged
        .or_else(|| Some(rc_platform::vita::data_dir().join("game")).filter(|d| d.is_dir()));
    let Some(dir) = a.game_dir.clone().or(packaged) else {
        return Err(
            "usage: asterix --game-dir DIR [--language en|fr|de|es|it|nl|sv|...] [--check] [--headless] (see docs/DEVELOPMENT.md)".into(),
        );
    };
    let dir = &dir;
    let exe_path = find(dir, EXE).ok_or_else(|| format!("{}: no {EXE}", dir.display()))?;
    let exe = std::fs::read(&exe_path).map_err(|e| format!("{}: {e}", exe_path.display()))?;
    let sha = sha256_hex(&exe);
    let rust = lifted().iter().find(|b| b.sha256 == sha);
    match rust {
        Some(b) => eprintln!(
            "asterix: {} ({}), {} lifted functions",
            b.name,
            b.variant,
            b.table.len()
        ),
        None if code_in_program(EXE).is_some() => {
            // An iOS, Switch or Vita package: the code in the program itself.
            let blob = code_in_program(EXE).expect("checked");
            let l = rc_runtime::native::load_in_place(blob)
                .map_err(|e| format!("the program's code: {e}"))?;
            eprintln!(
                "asterix: native code in the program, {} functions",
                l.functions
            );
            patches::set_code_kind("CRANELIFT");
        }
        None => {
            // A package: data/code-<target>-obelixw.exe.bin beside the program.
            let target =
                rc_runtime::native::target_name().ok_or("no native code for this machine")?;
            let blob_path = data_dir()
                .map(|d| d.join(format!("code-{target}-{EXE}.bin")))
                .filter(|p| p.is_file())
                .ok_or_else(|| {
                    format!(
                        "{}: no lifted code for this build ({}): run `recomp lift`, or use a converter package",
                        exe_path.display(),
                        &sha[..16]
                    )
                })?;
            let blob =
                std::fs::read(&blob_path).map_err(|e| format!("{}: {e}", blob_path.display()))?;
            let l = rc_runtime::native::load(&blob)
                .map_err(|e| format!("{}: {e}", blob_path.display()))?;
            eprintln!("asterix: native code, {} functions", l.functions);
            patches::set_code_kind("CRANELIFT");
        }
    }

    rc_runtime::vfs::set_game(GAME_ROOT, EXE);
    rc_runtime::clock::init_from_env();
    // The program's settings (the file read in `main`): the volumes, the frame limit (60 a
    // second by default: the game draws as fast as it can, its logic keeps its own time), the
    // picture's scaling and full screen.
    let cfg = settings::current();
    settings::apply(&cfg);
    let language = a
        .language
        .clone()
        .or(cfg.language.clone())
        .unwrap_or_else(system_language);
    if !rc_hle::kernel32::set_language(&language) {
        eprintln!("asterix: language {language:?} unknown, English instead");
    }
    rc_runtime::vfs::init(dir, user_dir());
    rc_hle::register_all();
    patches::register();
    wide::register();
    frame::register();
    developer::register();
    language::register();
    label::register();
    haptics::register();
    smooth::register();
    if std::env::var("RC_TRACE").is_ok_and(|v| v.contains("imports")) {
        rc_runtime::imports::set_trace(true);
    }
    let mem = rc_runtime::mem::GuestMemory::get(u64::from(rc_runtime::mem::GUEST_TOP)).mem();
    let image = rc_runtime::process::image_of(&exe).map_err(|e| e.to_string())?;
    let module =
        rc_runtime::process::map(mem, EXE, &image, None, &[]).map_err(|e| e.to_string())?;
    rc_runtime::vm::set_floor(module.base + module.size);
    rc_hle::kernel32::set_image_base(module.base);
    rc_runtime::process::add_module(module.clone());
    if let Some(b) = rust {
        rc_runtime::dispatch::add_lifted(b.table);
    }

    if a.check {
        let missing = rc_runtime::imports::missing();
        for m in &missing {
            println!("missing {m}");
        }
        println!("{} imports not implemented", missing.len());
        return Ok(if missing.is_empty() {
            ExitCode::SUCCESS
        } else {
            ExitCode::from(1)
        });
    }

    rc_runtime::threads::init_main();
    let mut cpu = rc_runtime::Cpu::new(mem);
    rc_runtime::process::main_thread(&mut cpu, module.base);
    rc_runtime::dispatch::dispatch(&mut cpu, module.entry);
    Ok(ExitCode::from(cpu.r[rc_runtime::cpu::EAX] as u8))
}

/// The system's language as an ISO 639-1 code: from the locale's environment (`LC_ALL`,
/// `LC_MESSAGES`, `LANG`: `de_DE.UTF-8` → `de`), else English. The game shows its texts in it.
fn system_language() -> String {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|v| std::env::var(v).ok())
        .find(|v| !v.is_empty() && v != "C" && v != "POSIX")
        .map(|v| {
            v.chars()
                .take_while(char::is_ascii_alphabetic)
                .collect::<String>()
        })
        .filter(|l| rc_hle::kernel32::language_of(l).is_some())
        .unwrap_or_else(|| "en".to_string())
}

/// iOS runs only code the program was signed with: the converter writes the game's code into
/// this section of the program (`rc_convert::macho`; `rc_runtime::native::section_blob` reads
/// it), and a sideloading tool signs the program with it. Zeros in the shell: 8 MiB, page
/// aligned (the game's ARM64 code is about 2 MB).
#[cfg(target_os = "ios")]
#[repr(C, align(16384))]
struct CodeSection([u8; 8 << 20]);

#[cfg(target_os = "ios")]
#[used]
#[link_section = "__TEXT,__rcode,regular,pure_instructions"]
static CODE_SECTION: CodeSection = CodeSection([0; 8 << 20]);

/// The Switch gives homebrew no memory it may make executable (no JIT): the converter writes the
/// game's code into this section of the program's text segment (`rc_convert::nro`), which the
/// homebrew loader maps executable with the rest of it. 8 MiB, page aligned; the first bytes
/// mark it for the converter (`RCSPACE\0` and the size, `rc_convert::nro::SPACE_MAGIC`), zeros
/// else.
#[cfg(target_os = "horizon")]
const SWITCH_CODE: usize = 8 << 20;

#[cfg(target_os = "horizon")]
#[repr(C, align(4096))]
struct SwitchCode {
    mark: [u8; 16],
    rest: [u8; SWITCH_CODE - 16],
}

#[cfg(target_os = "horizon")]
#[used]
#[link_section = ".text.rcode"]
static CODE_SECTION: SwitchCode = SwitchCode {
    mark: space_mark(SWITCH_CODE),
    rest: [0; SWITCH_CODE - 16],
};

/// The PlayStation Vita's shell (built without the lifted code): as on the Switch, the
/// converter writes the game's 32-bit ARM code into this section of the program's text segment
/// and signs the program again (`rc_convert::vita`); the system maps it executable with the rest
/// of the program, so nothing is made executable at run time. 4 MiB, page aligned (the game's
/// code is about 1.3 MB), marked as on the Switch. A program built with the lifted code has none.
#[cfg(all(target_os = "vita", not(rc_have_generated)))]
const VITA_CODE: usize = 4 << 20;

#[cfg(all(target_os = "vita", not(rc_have_generated)))]
#[repr(C, align(4096))]
struct VitaCode {
    mark: [u8; 16],
    rest: [u8; VITA_CODE - 16],
}

#[cfg(all(target_os = "vita", not(rc_have_generated)))]
#[used]
#[link_section = ".text.rcode"]
static CODE_SECTION: VitaCode = VitaCode {
    mark: space_mark(VITA_CODE),
    rest: [0; VITA_CODE - 16],
};

/// `RCSPACE\0`, the section's size (u32, little-endian), zeros.
#[cfg(any(target_os = "horizon", all(target_os = "vita", not(rc_have_generated))))]
const fn space_mark(size: usize) -> [u8; 16] {
    let mut m = [0u8; 16];
    let magic = *b"RCSPACE\0";
    let size = (size as u32).to_le_bytes();
    let mut i = 0;
    while i < 8 {
        m[i] = magic[i];
        i += 1;
    }
    while i < 12 {
        m[i] = size[i - 8];
        i += 1;
    }
    m
}

/// The game's code the converter put into the program (iOS, the Switch, the Vita), if any.
fn code_in_program(exe: &str) -> Option<&'static [u8]> {
    #[cfg(target_os = "ios")]
    {
        // Read through a volatile pointer: the compiler sees zeros in the static, the program
        // file holds what the converter wrote.
        let section: &'static [u8] = {
            let p = std::ptr::addr_of!(CODE_SECTION.0);
            // SAFETY: the static lives for the program; reading it is all that happens.
            unsafe { &*std::ptr::read_volatile(&p) }
        };
        rc_runtime::native::section_blob(section, exe)
    }
    #[cfg(target_os = "horizon")]
    {
        // As on iOS: the program file holds the converter's code where the compiler sees the
        // empty section.
        let section: &'static [u8] = {
            let p = std::ptr::addr_of!(CODE_SECTION).cast::<u8>();
            // SAFETY: the static lives for the program and is SWITCH_CODE bytes; only read.
            unsafe { std::slice::from_raw_parts(std::ptr::read_volatile(&p), SWITCH_CODE) }
        };
        rc_runtime::native::section_blob(section, exe)
    }
    #[cfg(all(target_os = "vita", not(rc_have_generated)))]
    {
        // As on the Switch.
        let section: &'static [u8] = {
            let p = std::ptr::addr_of!(CODE_SECTION).cast::<u8>();
            // SAFETY: the static lives for the program and is VITA_CODE bytes; only read.
            unsafe { std::slice::from_raw_parts(std::ptr::read_volatile(&p), VITA_CODE) }
        };
        rc_runtime::native::section_blob(section, exe)
    }
    #[cfg(not(any(
        target_os = "ios",
        target_os = "horizon",
        all(target_os = "vita", not(rc_have_generated))
    )))]
    {
        let _ = exe;
        None
    }
}

/// Where the game's settings and saves go: `$XDG_DATA_HOME/asterixobelixrecomp` or the
/// platform's equivalent (Android: the app's own storage; iOS: the app's Documents, which the
/// Files app shows; the Switch: `sdmc:/switch/AsterixObelixRecomp` on the SD card; the
/// PlayStation Vita: `ux0:data/AsterixObelixRecomp`); elsewhere `RC_USER_DIR` overrides it.
fn user_dir() -> Option<PathBuf> {
    #[cfg(target_os = "horizon")]
    let d = rc_platform::horizon::user_dir();
    #[cfg(target_os = "vita")]
    let d = rc_platform::vita::data_dir();
    #[cfg(not(any(target_os = "horizon", target_os = "vita")))]
    let d = system_user_dir()?.join("asterixobelixrecomp");
    std::fs::create_dir_all(&d).ok()?;
    Some(d)
}

/// The system's directory for programs' data (or `RC_USER_DIR`), where [`user_dir`] is.
#[cfg(not(any(target_os = "horizon", target_os = "vita")))]
fn system_user_dir() -> Option<PathBuf> {
    #[cfg(all(target_os = "android", feature = "window"))]
    let app = rc_platform::android::internal_dir();
    #[cfg(not(all(target_os = "android", feature = "window")))]
    let app: Option<PathBuf> = None;
    let app = app.or_else(|| {
        cfg!(target_os = "ios")
            .then(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Documents")))
            .flatten()
    });
    std::env::var_os("RC_USER_DIR")
        .map(PathBuf::from)
        .or(app)
        .or_else(|| {
            if cfg!(windows) {
                std::env::var_os("APPDATA").map(PathBuf::from)
            } else if cfg!(target_os = "macos") {
                std::env::var_os("HOME")
                    .map(|h| PathBuf::from(h).join("Library/Application Support"))
            } else {
                std::env::var_os("XDG_DATA_HOME")
                    .map(PathBuf::from)
                    .or_else(|| {
                        std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share"))
                    })
            }
        })
}

/// A panic (on any thread) also goes to `crash.log` in the user directory, with a backtrace:
/// started from a desktop, stderr is lost.
fn crash_log() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        previous(info);
        let Some(dir) = user_dir() else {
            return;
        };
        let thread = std::thread::current();
        let text = format!(
            "AsterixObelixRecomp {} ({} {}, {}), thread {}:\n{info}\n\n{}\n",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH,
            env!("RC_COMMIT"),
            thread.name().unwrap_or("?"),
            std::backtrace::Backtrace::force_capture(),
        );
        if std::fs::write(dir.join("crash.log"), text).is_ok() {
            eprintln!("asterix: written to {}", dir.join("crash.log").display());
        }
    }));
}

/// The window's icon: `tools/icons/asterix.svg` drawn at 64 pixels by the build script (RGBA).
const ICON: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/icon64.rgba"));

/// The window's title: the game's name, this program's version and the commit it was built
/// from.
fn title() -> String {
    format!(
        "Astérix & Obélix – AsterixObelixRecomp {} ({})",
        env!("CARGO_PKG_VERSION"),
        env!("RC_COMMIT")
    )
}

/// Android: SDL's `SDLActivity` loads the program as `libmain.so` and calls this on its own
/// thread.
#[cfg(all(target_os = "android", feature = "window"))]
#[no_mangle]
pub extern "C" fn SDL_main(
    _argc: std::ffi::c_int,
    _argv: *mut *mut std::ffi::c_char,
) -> std::ffi::c_int {
    rc_platform::android::log_to_file();
    let _ = main();
    0
}

/// The Switch: libnx's start calls `main` of the program linked from this library
/// (`tools/build-switch`).
#[cfg(target_os = "horizon")]
#[export_name = "main"]
pub extern "C" fn switch_main(
    _argc: std::ffi::c_int,
    _argv: *mut *mut std::ffi::c_char,
) -> std::ffi::c_int {
    rc_platform::horizon::start();
    i32::from(main() != ExitCode::SUCCESS)
}

/// The program: the game in a window (or headless, see [`Args`]).
pub fn main() -> ExitCode {
    #[cfg(target_os = "vita")]
    {
        rc_platform::vita::log_to_file();
        rc_platform::vita::env_from_file();
    }
    crash_log();
    let a = args();
    // What the window needs before it opens.
    let cfg = settings::load(user_dir().as_deref());
    rc_platform::render::set_fullscreen(cfg.fullscreen);
    rc_platform::render::set_scale(cfg.scale);
    #[cfg(feature = "window")]
    if !a.headless && !a.check {
        // The game's end comes to the window's thread, which ends the process.
        rc_runtime::host::set_exit_hook(rc_platform::sdl_app::exit_from_guest);
        let title = title();
        let app = rc_platform::sdl_app::App {
            title: &title,
            id: APP_ID,
            version: env!("CARGO_PKG_VERSION"),
            icon: ICON,
            icon_size: 64,
        };
        rc_platform::sdl_app::run(&app, move || {
            if let Err(e) = run(&a) {
                eprintln!("asterix: {e}");
                std::process::exit(2);
            }
        });
    }
    match run(&a) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("asterix: {e}");
            ExitCode::from(2)
        }
    }
}
