# Development

## Setup

- Rust stable (`rust-toolchain.toml`), CMake and a C compiler for the SDL3 build from source (the `sdl3` crate
  does it on the first build; nothing to install otherwise). Ninja for the optional CMake front end (VS Code,
  below).
- `git config core.hooksPath tools/hooks` once per clone.
- Your copy of the CD as `orig/Asterix.iso` (or `cargo run -p rc-cli --release -- download asterix multi --dest orig`).

## Build and run

```sh
cargo run -p rc-cli --release -- identify orig/Asterix.iso    # which medium, which binaries
cargo run -p rc-cli --release -- extract orig/Asterix.iso     # orig/asterix/cd-multi/
cargo run -p rc-cli --release -- discover orig/asterix/cd-multi/obelixw.exe   # the coverage report
cargo run -p rc-cli --release -- lift orig/asterix/cd-multi   # generated/asterix/
cargo build --release -p asterix
target/release/asterix --game-dir orig/asterix/cd-multi
target/release/asterix --game-dir orig/asterix/cd-multi --check   # the imports the HLE layer lacks
```

Without `generated/` the shell still builds (it then needs a converter package's native code). The build stops
when `generated/` was lifted with other discovery hints than the manifest has now: lift again.

SDL3: the shell's default feature `sdl-static` builds SDL3 from source and links it statically. To link the
system's SDL3 instead: `cargo build -p asterix --no-default-features --features window`. Headless (no SDL at
all): `--no-default-features`, or `--headless` at run time.

## VS Code (CMake)

`CMakeLists.txt` is a front end over cargo for IDEs; it compiles nothing itself (`LANGUAGES NONE`) and the
commands above stay the reference. With the CMake Tools, C/C++ and rust-analyzer extensions
(`.vscode/extensions.json`), VS Code picks a preset from `CMakePresets.json` (`release`: optimised with line
tables; `dev`: full debug information, the lifted code unoptimised; `template`: the converter's shell), and
`.vscode/` has the tasks (Ctrl+Shift+B builds the game, lifting it again first when the executable,
`game.toml` or the recompiler changed) and the debug configurations (F5):

- *Astérix & Obélix*, *(German)*: the game in its window;
- *scripted into the first level*: headless, virtual clock, the language screen and the intro passed by
  `RC_INPUT`, a screenshot to `target/level.ppm`;
- *every import call traced*: `RC_TRACE=imports,mci`;
- *recomp lift*, and *Attach to a running game*.

They use gdb through `rust-gdb` on Linux (rustup has it; VS Code must find it on the `PATH`) and the Visual
Studio debugger on Windows. A lifted function is named after its address: a breakpoint on
`obelixw_exe_cd_multi_0040119f` (the game's `WinMain`) stops when the game's code at `0x40119f` runs, in the
generated Rust (`generated/asterix/…/shard_NN.rs`), with the guest's registers in the `Cpu` (`c.r`).

```sh
cmake --preset release
cmake --build --preset release                 # lift if needed, build the game
cmake --build --preset release --target lift   # lift again
cmake --build --preset release --target run    # play (RC_LANGUAGE: -DRC_LANGUAGE=de at configure)
ctest --preset release                         # audit, fmt, clippy, tests
```

## The music's SoundFont

The game plays its music as MIDI files through MCI; `rc_hle::music` plays them with `rustysynth` and a
SoundFont built into the program: `assets/music/GeneralUser-GS-subset.sf2`, the presets and keys the game's 23
pieces use, cut out of GeneralUser GS v2.0.3 (S. Christian Collins; its licence, which allows changing and
passing it on, in `LICENSES/GeneralUser-GS.txt`). To make it again (the audit pins its SHA-256):

```sh
cargo run --release -p rc-hle --bin sf2-subset -- GeneralUser-GS.sf2 assets/music/GeneralUser-GS-subset.sf2 orig/asterix/cd-multi/*.MID
```

`RC_SOUNDFONT=file.sf2` plays the music with another SoundFont.

## Settings

`AsterixObelixRecomp.cfg` in the user directory (written with its defaults and explanations at the first
start): `language` (`en`, `fr`, `de`, `es`, `it`, `pt`: chosen with the game's flags at the first start and kept, then
the flags are skipped; `ask` shows them again; the OPTIONS page's LANGUAGE changes it;
`games/asterix/src/language.rs`), `fullscreen` (`yes`/`no`), `scale` (`omniscale`, the default,
`superxbr`, `mmpx`, `crt`, `smooth` or `sharp`, the Switch's and the PlayStation Vita's default, which have
neither of the others: `sharp` is sharp-bilinear on every system, the picture enlarged by the largest
whole factor that fits (nearest, on the CPU, `rc_platform::chain::sharp`; in the browser on a canvas),
then linearly to its size, so that every pixel is an even square at any size (nearest neighbour where the
factor fills the place); `omniscale`: the game's 320×200 pixel art redrawn at exactly the window's size by
one shader, `platform/shaders/omniscale.glsl`; `superxbr`: Hyllian's Super-xBR, the picture doubled by
three passes (`platform/shaders/superxbr.glsl`; twice when the window is at least three times the
picture's size), then enlarged linearly; `mmpx`: McGuire's and Gagiu's MMPX, the picture doubled by one
pass (`platform/shaders/mmpx.glsl`) in its own colours, as often as Super-xBR, then enlarged linearly;
`crt`: Timothy Lottes' CRT shader at the window's size (`platform/shaders/crt-lottes.glsl`: scanlines,
bloom, a curved screen, a shadow mask). All natively on SDL's GPU renderer (Vulkan or Metal;
`platform/src/gpu.rs`, the passes into render targets), else on OpenGL 3.3 or OpenGL ES 3.0 drawn by
`platform/src/screen.rs` (framebuffers), where there is neither on the CPU's threads
(`platform/src/omniscale.rs`, `platform/src/superxbr.rs`, `platform/src/mmpx.rs`, the same algorithms;
Super-xBR doubled once there: twice takes about 40 ms a frame on a 16-thread laptop, once 11 ms; MMPX
twice in 6 ms; CRT-Lottes has no CPU version, 37 ms a frame at 1080p on that laptop: the OPTIONS page
does not offer it there, and a settings file asking for it gets OmniScale); in the browser by WebGL2
(`web/scale.js`; without WebGL2 the page enlarges the picture smoothly). The passes of each, the same on
every path: `platform/src/chain.rs`),
`widescreen` (`window`, the default, `16:9`, `21:9` or `off`: in a level the view wider than the original's
320 × 200, the level drawn on beside it, `games/asterix/src/wide.rs`), `fps` (`vsync`, the default: a frame as the display shows one, the window telling the game when it has; 30, 60,
90, 120, 0 for no limit), `interpolate` (`yes`, the default: smooth motion, the level drawn between the game's
logic steps, `games/asterix/src/smooth.rs`; `no` as the original), `show_fps` (`yes`/`no`: the frame rate in the window's top right corner, over the scaled picture, in the game's
font: its letters drawn once by the game a second into a level, `games/asterix/src/label.rs`, the label made from
them; before that in a font of its own, `platform/src/hud.rs`; in the browser by the page), `music_volume` and `effects_volume` (0–100),
`fast_forward` (`yes`: four times as fast while Tab or a gamepad's right trigger is held; `rc_platform::controls`,
guest time faster in `rc_runtime::clock`), `rewind` (`no`: with `yes`, Backspace or the left trigger goes back
frame by frame in a level; `games/asterix/src/frame.rs` keeps the game's state each frame with
`rc_runtime::rewind`, about 2 KiB a frame, 64 MiB at most), `rumble` (`yes`: a gamepad rumbles when a player
is hit or loses a life, and lightly when a punch lands or an enemy is beaten, `games/asterix/src/haptics.rs`;
played by touch, the device itself vibrates instead: Android's motor, iOS's Taptic Engine, `navigator.vibrate`
in a phone's browser; `platform/src/device_haptic.rs`; `RC_TRACE=rumble`, `RC_TRACE=sounds`), `touch` (`auto`, `on`, `off`: the on-screen controls, `platform/src/touch.rs`, laid out on the whole window or page:
in the bars beside or below the picture where there are some; `auto` shows them once the screen is touched and
hides them when the mouse, a key or a gamepad is used) and
`developer` (`no`: with `yes` the OPTIONS page's LEVEL, LIVES, INVINCIBLE, MOVE WITH TAB, SHOW COLLISION, SHOW
ENEMY TYPES and AUTO BONUS LEVEL, the game's debug menu's switches; the menu itself, F1, is not shown;
`games/asterix/src/developer.rs`). `--language` and `RC_LANGUAGE` take precedence. The pause
menu's OPTIONS page (Esc in a level) changes all but the language and writes the file at once
(`games/asterix/src/patches.rs`); its INFORMATION page shows the version, commit, build time, system and code.

Keys the program adds: Tab (held) fast forward, Backspace (held) rewind, F11 and Alt+Enter full screen; the
gamepads' triggers fast forward (right) and rewind (left). The game's MOVE WITH TAB (developer) moves the
player with Tab held: with fast forward on, Tab does both.
The game's own settings (controls, sound, difficulty) stay in its registry, `registry.txt` beside it; the
OPTIONS page's DIFFICULTY is the game's, written there (the key made if the game never wrote it).
`label-letters.bin` beside them keeps the frame rate label's letters as the game drew them in its first
level: the game loads its font in levels only, so the label is shown from the first screen of later starts
(and not at all before the first level of the first start, never in another font).

## Run-time options

| Variable | Effect |
|----------|--------|
| `RC_GAME_DIR` | the install, as `--game-dir` |
| `RC_USER_DIR` | where settings and saves go (default `$XDG_DATA_HOME/asterixobelixrecomp`, `%APPDATA%\asterixobelixrecomp`) |
| `RC_HEADLESS` | no window, as `--headless` |
| `RC_TRACE` | comma-separated: `imports` (every import call), `files`, `debug` (`OutputDebugString`), `fps`, `profile`, `mci` (the music's commands), `windows` (window sizes), `rewind` (the states kept, every 600 frames) |
| `RC_PROFILE` | the profile's CSV file (`RC_TRACE=profile`) |
| `RC_CLOCK=virtual` | a virtual clock that moves one frame per flip (repeatable scripted runs); the frame limit is off, so such a run goes as fast as it can |
| `RC_FRAME_MS=n` | with the virtual clock: the guest time a frame takes (16 ms; more plays a slow device's frames, the game's logic taking several steps a frame) |
| `RC_FRAMES=n` | end after `n` frames |
| `RC_INPUT` | scripted input by frame: `150:esc 400:enter 450-500:right 520:v 540:click@320,240 600:pad-south` (keys: any letter or digit, `enter`, `esc`, `space`, `ctrl`, `alt`, `tab`, `backspace`, arrows, `f1`…`f4`, `f11`, `f12`; `a-b:key` held from `a` to `b`, `a-b:key+` with the system's repeats; `fullscreen`; `a-b:ff` and `a-b:rewind` hold fast forward and rewind; `a-b:finger@x,y` a finger on the on-screen controls at (x, y) of the screen they are laid out on: 640 × 400 without a window) |
| `RC_SCREENSHOT=file.ppm`, `RC_SCREENSHOT_FRAME=n` | frame `n` as a PPM picture; with `RC_SCREENSHOT_COUNT=k` the `k` frames from `n` (`file-0.ppm`, …) |
| `RC_WINDOW_SHOT=n:file.bmp` | the window's picture as drawn (scaled, OmniScale included) from frame `n` |
| `RC_WINDOW_SIZE=WxH` | the window's size when it opens (1280 × 960; checks of the picture at a size) |
| `RC_TRACE=smooth` | each frame's time, logic step and camera, the game's and as drawn (smooth motion) |
| `RC_WIDE_SPAWN=original` | the game's own spawning in a wide view (its middle then equals the original's frames: how the side drawings are checked) |
| `RC_RENDERER=gpu\|gl\|gles\|sdl` | where the search for a renderer starts: SDL's GPU renderer (Vulkan, Metal), OpenGL 3.3 (`gles`: ES 3.0), SDL's usual renderer (`SDL_RENDER_DRIVER`; the pixel art scalers on the CPU). The program says which it took |
| `RC_PAD=1` | a gamepad is connected from the start (for `RC_INPUT`'s `pad-…` in headless runs) |
| `RC_AUDIO_DUMP=file.wav` | headless: the mixer's output (effects and music) recorded as a WAV file |
| `RC_LANGUAGE=de` | the language (as `--language`): `en`, `fr`, `de`, `es`, `it`, `pt`, `nl`, `sv`, … |
| `RC_SOUNDFONT=file.sf2` | another SoundFont for the music |

## Packages

`recomp template` and `recomp package` (or the converter page) make the packages players run:

- **Windows**: one program, `Asterix-Windows.exe`: the shell with the code and the game's files appended
  (`rc_convert::bundle`); on its first start it unpacks them once into
  `%LOCALAPPDATA%\asterixobelixrecomp\package-<…>` (`rc_runtime::bundle`) and runs from there.
- **Linux**: an AppImage (with `--runtime` and `--icon`), with the desktop entry and the AppStream metadata of
  `games/asterix/linux/` (below).
- **macOS**: an app; `--icon` gives it its `.icns` (16 to 512 points at 1x and 2x).
- **Android**: `tools/build-android OUT.apk` builds the shell APK (SDL3 from the sdl3-src crate's source as
  `libSDL3.so` with the NDK, the shell without lifted code as `libmain.so` for arm64-v8a and x86_64, SDL's own
  `SDLActivity` from its Java source, `android/AndroidManifest.xml`, the launcher icon drawn by
  `recomp icon`); `recomp template --system android --shell OUT.apk` makes the template, whose packages are
  signed APKs with the code and the game's files as assets, unpacked into the app's storage on the first start
  (`platform/src/android.rs`; its log in `Android/data/io.github.gamerecomp.asterixobelixrecomp/files/log.txt`
  on the shared storage, readable over USB, with the wide view's decisions as `[wide]` lines). Needs the Android SDK (`ANDROID_HOME`, default
  `~/Android/Sdk`), the NDK, a JDK, CMake and zip. Check a package with `apksigner verify` and
  `aapt2 dump badging`.
- **iOS**: `cargo build --profile dist -p asterix --target aarch64-apple-ios` on a Mac, then
  `recomp template --system ios --icon tools/icons/asterix.svg --shell …/asterix`: the converter writes the
  code into the program's `__TEXT,__rcode` section; the IPA is unsigned (a sideloading tool signs it).
- **Nintendo Switch** (homebrew): one `.nro`, `tools/build-switch` (below); the converter writes the code into
  the program's own code section and the game's files into its RomFS.
- **PlayStation Vita** (homebrew): a `.vpk`; `tools/build-vita --shell` (below) builds the shell, `recomp
  template --system vita --shell build/Asterix-shell-vita.zip` the template; the converter writes the game's
  32-bit ARM code (`arm32-vita`, our own code generator: Cranelift has none for 32-bit ARM) into the program's
  code section, signs the program as VitaSDK does and puts the game's files beside it. It can also be built
  from source with the lifted code.

### Nintendo Switch (homebrew)

The Switch's shell is built inside devkitPro's Docker image, pinned by digest (as the templates workflow's
job `switch` does); `tools/build-switch` fetches and pins the rest: SDL3 release-3.4.18 (commit `829a65d7`)
with the Switch backend of [neomody77/sdl3-switch](https://github.com/neomody77/sdl3-switch) (commit
`182e5112`, its `sdl3-switch.patch` checked by SHA-256 and applied with `git apply -p3`), built as a static
library with devkitPro's `Switch.cmake`; rustup and the nightly of `switch/rust-toolchain.toml`; std built
for `switch/aarch64-nintendo-switch-newlib.json` (`-Zbuild-std`) from a copy of its source whose libc is
patched for aarch64 Horizon (`switch/libc-horizon-aarch64.patch`; the libc crate checked against std's lock
file; the workspace's crates get the same libc through a `[patch]` on the command line and a lock file of
their own in `build/switch/`, so `Cargo.lock` stays as it is); the shell as a static library without lifted
code (`--no-default-features --features window,nro-info`); devkitA64's gcc links it with SDL3, Mesa's
EGL/GLES, libnx and newlib; elf2nro makes the `.nro` with the icon (the SVG as a JPEG by the build script,
feature `nro-info`) and the NACP (nacptool: "Astérix & Obélix", GameRecomp, `VERSION`).

```sh
docker run --rm -u "$(id -u):$(id -g)" -e HOME=/tmp/home -v "$PWD:/src" -w /src \
  devkitpro/devkita64@sha256:1fc388c3a0d34bd2045a6dadcb1020e069d5f876a187fd705de14b4440c00282 \
  tools/build-switch build/Asterix-shell.nro              # about 2 GB image; build/switch/, target/switch/
cargo run --release -p rc-cli -- template --game asterix --system switch \
  --shell build/Asterix-shell.nro -o templates/Asterix-switch.zip
cargo run --release -p rc-cli -- convert --system switch --templates templates orig/Asterix.iso
#   Asterix-switch.nro, about 30 MiB
```

`tools/build-switch OUT.nro release` keeps the symbols (`addr2line` on `build/switch/asterix.elf`; the
game's code is in the 8 MiB section `.text.rcode`, without symbols). The template keeps the shell deflated
(13 MB instead of 26: the empty code section is zeros) with `LICENSES/Switch.txt` beside it, which the
packages carry in their RomFS as `LICENSES.txt`.

The `.nro` goes to `/switch/` on the SD card and starts from the homebrew menu (opened over a game, holding R,
it gets the console's full memory; started from the album about 440 MB, of which the game's guest memory
takes 128 MiB). The user directory is `sdmc:/switch/AsterixObelixRecomp/`: the settings, the game's registry
and its copy of `OBELIX.EPF` (the game opens it for writing), `log.txt` (what the program prints) and
`crash.log`. The homebrew menu passes no environment: `env.txt` there sets the run-time options below, a
`NAME=value` a line (`RC_TRACE=imports,files`, `RC_INPUT=…`, `RC_LANGUAGE=de`; `#` comments).

The controls are the pad's own: the stick or the d-pad moves, A jumps (SDL's backend reports the Switch's A
as the south button), B punches, X runs, + is Esc (the pause menu), ZR held fast forwards, ZL rewinds (with
the setting on). The picture is the whole screen, drawn with OpenGL ES 3 over Mesa (`platform/src/screen.rs`).

### PlayStation Vita (homebrew)

The Vita's program is built inside VitaSDK's Docker image, pinned by digest (as the workflows' jobs `vita`
do); `tools/build-vita` takes the rest: SDL3 from the sdl3-src crate's source (the version `Cargo.lock` pins
for the `sdl3` crate), built as a static library with VitaSDK's `vita.toolchain.cmake`; rustup and the
nightly of `vita/rust-toolchain.toml`; std built for Rust's own `armv7-sony-vita-newlibeabihf` (tier 3,
`-Zbuild-std`, no patches); the program (`--no-default-features --features window`) linked by VitaSDK's gcc
with SDL3 and the Vita's stub libraries; `vita-elf-create`, `vita-make-fself`, `vita-mksfoex` (title id
`ASTX00001`, "Astérix & Obélix", extended memory) and `vita-pack-vpk` with the icon (`recomp icon --system
vita`: the Vita takes only 8-bit palette PNGs) and `LICENSES.txt` (the program's licence, `LICENSES/Vita.txt`
for VitaSDK's libraries and SDL3, among them pthread-embedded under the LGPL 2.1, and GeneralUser GS). With the lifted code in `generated/` (`recomp lift`) the
game's code is compiled into the program, as in a desktop build; without it the program is the converter's
shell, which says so when it runs with its code section empty. For the converter, `tools/build-vita --shell OUT.zip` builds the program without the lifted code: it has a
4 MiB code section in its text segment (marked as the Switch's), and OUT.zip holds what the template takes:
the program as the Vita's ELF (`eboot.velf`, from `vita-elf-create`), `sce_sys/param.sfo`, `sce_sys/icon0.png`
and `LICENSES.txt`. A package (`recomp convert --system vita`, or the page) fills the code section with the
game's code for `arm32-vita` and makes `eboot.bin` from the ELF as `vita-make-fself -s` does, byte for byte
(`rc_convert::vita`: the module's NID and the ELF's digest from the filled ELF; uncompressed, the `.vpk` is
deflated); the game's files go to `data/game/` in the `.vpk`, which the program reads as `app0:data/game`.

```sh
cargo run -p rc-cli --release -- lift orig/asterix/cd-multi       # generated/asterix/
docker run --rm -u "$(id -u):$(id -g)" -e HOME=/tmp/home -v "$PWD:/src" -w /src \
  vitasdk/vitasdk@sha256:670d6569aac2e316195372568adde3a9ce2d84aae600167321dbfab4fa7993de \
  tools/build-vita build/Asterix.vpk                      # about 12 MB; build/vita/, target/vita/
# the converter's shell and template (without generated/):
#   tools/build-vita --shell build/Asterix-shell-vita.zip
#   recomp template --game asterix --system vita --shell build/Asterix-shell-vita.zip -o Asterix-vita.zip
```

`tools/build-vita OUT.vpk release` keeps the symbols (`arm-vita-eabi-addr2line` on
`target/vita/armv7-sony-vita-newlibeabihf/release/asterix.elf`); `RC_VITA_RUSTFLAGS` adds flags for the
program's Rust, std included (`-C target-feature=-neon` builds it without NEON).

Install the `.vpk` (VitaShell). A package from the converter carries the game's files; for one built from
source, copy them, the install as `recomp extract` makes it (`orig/asterix/cd-multi/`, with `cd/`), to
`ux0:data/AsterixObelixRecomp/game/`. That folder,
`ux0:data/AsterixObelixRecomp/`, is the user directory: the settings, the game's registry and its copy of
`OBELIX.EPF`, `log.txt` (what the program prints) and `crash.log`. The LiveArea passes no environment:
`env.txt` there sets the run-time options below, a `NAME=value` a line (`#` comments). The program asks for
192 MiB of heap (newlib's, `_newlib_heap_size_user`), of which the guest's memory takes 96 MiB from the start
(`rc_abi::mem::GUEST_TOP`; the game uses about 40 of its address space), and the extended memory mode.

The controls are the Vita's own buttons as a gamepad: the d-pad or the left stick moves, Cross jumps,
Circle punches (and confirms in the game's menus, as its punch does), Square runs, Start is Esc in a level (the
pause menu) and Enter elsewhere. The picture is sharp, every pixel a square (the default; smooth on the OPTIONS page, no OmniScale on
the Vita), at 960 × 544 with the wide view as wide as the screen, drawn by SDL's renderer on the Vita's GPU
(GXM). The guest's thread runs at a lower priority than the program's others (`rc_platform::vita`): the game
polls its clock in loops that never wait.

### Linux: AppStream and the desktop entry

`games/asterix/linux/` has the AppStream metadata and the desktop entry, named by the application id
`io.github.gamerecomp.asterixobelixrecomp` (the window gives it to the desktop: Wayland's app id, X11's class),
in the game's six languages (English, German, French, Spanish, Italian, Brazilian Portuguese). A new version:
its `<release>` at the top of `<releases>` (a test in `rc-cli` checks the newest is the workspace's version).
Check both after a change:

```sh
appstreamcli validate --pedantic games/asterix/linux/*.metainfo.xml
desktop-file-validate games/asterix/linux/*.desktop
```

## Tests and checks

```sh
cargo test --workspace --exclude asterix
cargo clippy --workspace --all-targets
cargo fmt --all --check
tools/audit.sh
cargo test -p rc-cli -- --ignored    # tests that read the media in orig/
```

The 32-bit ARM code generator's tests (`recomp/crates/rc-emit-native/tests/arm32.rs`) run random IR programs
as small static ARM Linux programs under `qemu-arm` (from QEMU's user mode; skipped where it is missing,
`RC_QEMU_ARM` names another) and compare them with an interpreter of the IR; `RC_ARM32_SEEDS=600` runs more
of them (default 24), `RC_ARM32_DUMP=DIR` writes a failing seed's functions, before and after the IR's
clean-ups. The whole game runs on that code under `qemu-arm` too: build the shell for 32-bit ARM Linux (Rust's
`armv7-unknown-linux-musleabihf` target, linked by `rust-lld`, no SDL) and put the `arm32-linux` code beside it:

```sh
rustup target add armv7-unknown-linux-musleabihf
CARGO_TARGET_ARMV7_UNKNOWN_LINUX_MUSLEABIHF_LINKER=rust-lld cargo build --release -p asterix \
  --no-default-features --target armv7-unknown-linux-musleabihf --target-dir target/arm32
recomp lift --native arm32-linux --out OUT orig/asterix/cd-multi    # OUT/code-arm32-linux.bin
#   DIR/asterix and DIR/data/code-arm32-linux-obelixw.exe.bin, then with the virtual clock:
RC_HEADLESS=1 RC_CLOCK=virtual RC_FRAMES=300 RC_SCREENSHOT=a.ppm RC_SCREENSHOT_FRAME=290 \
  qemu-arm DIR/asterix --game-dir orig/asterix/cd-multi             # the same picture as on x86-64
```

The pixel art scalers, from a screenshot of doubled pixels (`RC_SCREENSHOT`, a level's frame): their cost
on the CPU, and the picture each path draws compared with the GPU renderer's (SDL's offscreen driver needs
no display; `RC_BENCH_OUT=dir` keeps the pictures, `RC_BENCH_SIZE=WxH` another window size):

```sh
RC_BENCH_PPM=frame.ppm cargo test --release -p rc-platform -- --ignored scalers_cost --nocapture
SDL_VIDEO_DRIVER=offscreen RC_BENCH_PPM=frame.ppm cargo test --release -p rc-platform --features sdl-static \
    -- --ignored scalers_on_every_path --nocapture --test-threads=1
```

## The browser player

```sh
cargo build --release --target wasm32-unknown-unknown -p asterix-web
cargo run -p rc-cli --release -- lift --native wasm --out GAME_DIR orig/asterix/cd-multi   # code-wasm.wasm
#   GAME_DIR/code.wasm (renamed) and GAME_DIR/game/ (the install, with cd/) as the page stores them
PROFILE_PARENT=$PWD/target/ff tools/web-test/run GAME_DIR OUT_DIR "RC_FRAMES=1500&shots=700&RC_LANGUAGE=en"
```

`tools/web-test/run` needs Firefox 139 or later (JSPI); a snap-packaged Firefox has a `/tmp` of its own, hence
`PROFILE_PARENT`. `tools/build-web SITE [TEMPLATES]` assembles the page (needs `wasm-bindgen-cli` 0.2.130); the
page's own flow, the ISO from `orig/` converted in the page's worker and played:

```sh
tools/build-web target/site
SITE=target/site PAGE=flow.html PROFILE_PARENT=$PWD/target/ff tools/web-test/run GAME_DIR OUT_DIR "RC_FRAMES=1500"
```
