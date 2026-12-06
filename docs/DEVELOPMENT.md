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
start): `language` (`system` or `en`, `fr`, `de`, …), `fullscreen` (`yes`/`no`), `scale` (`smooth`, `sharp` or
`omniscale`: the game's 320×200 pixel art redrawn at exactly the window's size by one shader,
`platform/shaders/omniscale.glsl`: natively on SDL's GPU renderer (Vulkan or Metal; `platform/src/gpu.rs`),
else on OpenGL 3.3 or OpenGL ES 3.0 drawn by `platform/src/screen.rs`, where there is neither on the
CPU's threads (`platform/src/omniscale.rs`, the same algorithm); in the browser by WebGL2
(`web/omniscale.js`)),
`widescreen` (`off`, `16:9`, `21:9` or `window`: in a level the view wider than the original's 320 × 200, the
level drawn on beside it, `games/asterix/src/wide.rs`), `fps` (30, 60, 90, 120, 0 for no limit), `show_fps` (`yes`/`no`: the frame rate in the window's top right
corner, drawn by the window over the scaled picture, `platform/src/hud.rs`; in the browser by the page), `music_volume` and `effects_volume` (0–100). `--language` and
`RC_LANGUAGE` take precedence. The pause menu's OPTIONS page (Esc in a level) changes all but the language
and writes the file at once (`games/asterix/src/patches.rs`).
The game's own settings (controls, sound, difficulty) stay in its registry, `registry.txt` beside it; the
OPTIONS page's DIFFICULTY is the game's, written there (the key made if the game never wrote it).

## Run-time options

| Variable | Effect |
|----------|--------|
| `RC_GAME_DIR` | the install, as `--game-dir` |
| `RC_USER_DIR` | where settings and saves go (default `$XDG_DATA_HOME/asterixobelixrecomp`, `%APPDATA%\asterixobelixrecomp`) |
| `RC_HEADLESS` | no window, as `--headless` |
| `RC_TRACE` | comma-separated: `imports` (every import call), `files`, `debug` (`OutputDebugString`), `fps`, `profile`, `mci` (the music's commands), `windows` (window sizes) |
| `RC_PROFILE` | the profile's CSV file (`RC_TRACE=profile`) |
| `RC_CLOCK=virtual` | a virtual clock that moves one frame per flip (repeatable scripted runs); the frame limit is off, so such a run goes as fast as it can |
| `RC_FRAMES=n` | end after `n` frames |
| `RC_INPUT` | scripted input by frame: `150:esc 400:enter 450-500:right 520:v 540:click@320,240 600:pad-south` (keys: any letter or digit, `enter`, `esc`, `space`, `ctrl`, `alt`, `tab`, arrows, `f1`…`f4`, `f11`, `f12`) |
| `RC_SCREENSHOT=file.ppm`, `RC_SCREENSHOT_FRAME=n` | frame `n` as a PPM picture |
| `RC_WINDOW_SHOT=n:file.bmp` | the window's picture as drawn (scaled, OmniScale included) from frame `n` |
| `RC_WIDE_SPAWN=original` | the game's own spawning in a wide view (its middle then equals the original's frames: how the side drawings are checked) |
| `RC_RENDERER=gpu\|gl\|gles\|sdl` | where the search for a renderer starts: SDL's GPU renderer (Vulkan, Metal), OpenGL 3.3 (`gles`: ES 3.0), SDL's usual renderer (`SDL_RENDER_DRIVER`; OmniScale on the CPU). The program says which it took |
| `RC_PAD=1` | a gamepad is connected from the start (for `RC_INPUT`'s `pad-…` in headless runs) |
| `RC_AUDIO_DUMP=file.wav` | headless: the mixer's output (effects and music) recorded as a WAV file |
| `RC_LANGUAGE=de` | the language (as `--language`): `en`, `fr`, `de`, `es`, `it`, `pt`, `nl`, `sv`, … |
| `RC_SOUNDFONT=file.sf2` | another SoundFont for the music |

## Tests and checks

```sh
cargo test --workspace --exclude asterix
cargo clippy --workspace --all-targets
cargo fmt --all --check
tools/audit.sh
cargo test -p rc-cli -- --ignored    # tests that read the media in orig/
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
