# Plan

## Goals

1. **Astérix & Obélix runs natively** from its original executable: the Windows version of Infogrames' platform
   game (the 2001 re-release, developed by East Point Software), from the multilingual European CD archived on archive.org
   ([TARGETS.md](TARGETS.md)).
2. **Platforms: Windows, Linux, macOS, Android, iOS and the browser (WebAssembly)**, as TechnoMageRecomp; the
   Nintendo Switch (homebrew) as the Wario Land projects (decision log, 2026-12-06).
3. **Rust only** for our code: the recompiler, the runtime, the HLE layer, the platform layer, the converter and
   the lifted game code. No C, C++ or assembly sources; `tools/audit.sh` refuses them.
4. **SDL3 as the platform, through the `sdl3` crate**: window, picture (SDL's renderer), keyboard, mouse,
   gamepads, sound. SDL3 is built from source by the crate and linked statically (nothing to install).
5. **Same architecture as TechnoMageRecomp**: its recompiler crates, runtime, HLE layer, manifest, converter
   (CLI and browser page), CI and packaging, taken over and kept general so fixes travel both ways.
6. **The input is the CD image (ISO)**, natively and in the browser: read by our own code (ISO 9660 and the
   InstallShield cabinet on it), no third-party tools.
7. **Faithful.** The game logic is the original code; anything added around it is an option of its own.

Non-goals: shipping game code or data, the DOS version, other releases until their hashes are known.

## Starting point

| Piece | Source | Work here |
|-------|--------|-----------|
| `rc-pe`, `rc-manifest`, `rc-media`, `rc-discover`, `rc-ir`, `rc-x86`, `rc-unpack`, `rc-emit-rust`, `rc-emit-native`, `rc-emit-wasm`, `rc-convert`, `rc-web`, `rc-cli` | TechnoMageRecomp (`af942fb`) | the old InstallShield 5 cabinet; Watcom's code (switches through a register, unaligned functions, `cs:`/`es:` overrides, DOS paths) as opt-in discovery hints; segment loads and far pointers of the flat selector in the lifter; 4 shards instead of 16 |
| `runtime/` (`rc-runtime`, `rc-abi`) | TechnoMageRecomp | the install's path and executable name set by the shell (`vfs::set_game`) |
| `hle/` (`rc-hle`) | TechnoMageRecomp: kernel32, user32, small (gdi32, ole32, winmm), ddraw, dsound, mixer | **removed**: d3d, raster, mss32, dinput, Bink; **new**: advapi32 (registry), winmm joystick and MCI (MIDI music), comctl32, 8-bit palettes in ddraw |
| `platform/` (`rc-platform`) | new, after WarioLand3Recomp's SDL3 layer | the `sdl3` crate's safe API instead of `sdl3-sys`; the frame sink, input and audio API of TechnoMage's platform crate |
| `games/asterix/` | new | the shell, the manifest, the lifted-code shards |
| `web/`, `.github/workflows`, Android/iOS shells | TechnoMageRecomp | M8 |

## Order of work

```
 M0 ─ M1 ─ M2 ─ M3 ─ M4 boots ─ M5 picture and input ─ M6 sound and music ─ M7 in game ─ M9 release
                                                                          └─ M8 converter, web, platforms
```

## Milestones

Status: ✅ done · 🔶 in progress · ⬜ not started

| #   | Milestone | Status | Exit criterion |
|-----|-----------|--------|----------------|
| M0  | Foundation | ✅ | Workspace builds with the shared crates, the SDL3 platform and the shell; manifest pins the medium and the binaries; `recomp identify` recognises them; audit and hooks. |
| M1  | Read the input | ✅ | `recomp extract` turns `Asterix.iso` into `orig/asterix/cd-multi/` with our own readers, every binary verified, byte-identical to `unshield -O`. |
| M2  | Find the code | ✅ | Coverage report for `obelixw.exe`: 100 % classified, every leftover settled by analysis or a manifest hint. |
| M3  | Lift and build | 🔶 | Every reachable function lifts without trap; the Rust compiles warning-free and links into `asterix`. |
| M4  | Boots | ✅ | Watcom's CRT start-up, registry, files and the CD check; the game opens its window and DirectDraw. |
| M5  | Picture and input | 🔶 | The title screen through DirectDraw (8-bit palette) in the SDL3 window; keyboard and joystick. |
| M6  | Sound and music | 🔶 | DirectSound effects; the MIDI music (MCI) played by a SoundFont synthesizer (`rustysynth`). |
| M7  | In game | 🔶 | Every level can be played through; settings and progress kept. |
| M8  | Converter and platforms | 🔶 | `recomp convert` and the browser page take (or download) the ISO and make Windows, Linux, macOS, Android, iOS, Nintendo Switch, PlayStation Vita and browser builds. |
| M9  | **Release v1.0** | ⬜ | Played through on Linux, Windows and in the browser; release notes. |

### M0 – Foundation

- [x] Shared crates from TechnoMageRecomp at `af942fb` (recompiler, runtime, HLE); TechnoMage's game crates, the
      Direct3D, Miles, DirectInput and Bevy/wgpu code left out
- [x] `rc-platform` on SDL3 (`sdl3` 0.23, `build-from-source-static` by default): window, streaming texture with
      the picture letterboxed, keyboard (scan codes and virtual keys), mouse, gamepads, audio stream; null backend
- [x] `games/asterix`: shell (`--game-dir`, `--check`, `--headless`), 4 shard crates, `game.toml`
- [x] `tools/audit.sh` and hooks for this game's file types; icon (`tools/icons/asterix.svg`, our own drawing)
- [x] Workspace tests, `cargo fmt`, clippy clean
- [x] CI workflow (`.github/workflows/ci.yml`, after WarioLand3Recomp's): audit; fmt, clippy and tests on
      Linux (the oldest runner), Windows and macOS with SDL3 built from source; the wasm crates; the ports'
      shells (Android, iOS, the Switch in devkitPro's container) built on every push (its checks pass here;
      the first run on GitHub is the maintainer's push)
- [x] The pages and release workflows, sharing `templates.yml` (the desktop shells and converters, SDL3 built
      from source on each runner); each system on or off in `platforms.json` (all on); the
      page published even when a template failed (that system off on the site; re-running the failed job
      publishes again with it); the Windows code cross-checked here (`cargo check --target x86_64-pc-windows-msvc`, without SDL)

### M1 – Read the input

- [x] The medium found on archive.org (`asterix_202012`, identical by size and MD5) and pinned
- [x] `rc-media`: an InstallShield cabinet in a folder of the CD (`disk1/`), the old format's header read from
      `data1.cab` (common header, cabinet descriptor and file table), its compressed data as one DEFLATE stream
- [x] `recomp extract orig/Asterix.iso`: 38 files, identical to `unshield -O`; `obelixw.exe` and `LOADPATS.EXE`
      verified by hash
- [ ] Whether the game needs files from the CD itself at run time (the CD check, `Obelix.bmp`?) **(open)**

### M2 – Find the code

- [x] Discovery with the relocations; Watcom's switches (`mov reg,[idx*4+table]; jmp reg` and the byte-offset
      form) as jump tables: 70 tables
- [x] `cs:` on import calls accepted; hints `unaligned_functions`, `flat_segments` (also `les`/`lds`) and
      `dos_paths` (port I/O of the DOS version's code) for Watcom's layout
- [x] 99.82 % classified, 46 271 instructions, 1 566 functions lifted, 0 warnings
- [x] Zero fill at a gap's start taken for padding (`unaligned_functions`); string port I/O in DOS code
      (`dos_paths`); the runtime's copyright text in the code a data hint
- [x] A gap's guess that failed no longer keeps a pointer to the same address from being tried (an
      alternate entry, `mov eax,1` falling into the next function, is reached only through a stored pointer)
- [x] The remaining 0.18 % (282 bytes in 30 runs) settled by analysis: no relocated pointer and no branch from
      known code reaches them (RESEARCH.md)
- [x] The 4 unresolved jumps explained: every one of their 157 possible targets (tables, two of them tables of
      tables) is a relocated pointer and so an entry the dispatcher finds (RESEARCH.md)

### M3 – Lift and build

- [x] `recomp lift`: 1 566 functions, 46 533 instructions, 11.9 MB of Rust in 4 shards, in 2 s
- [x] `cargo build --release -p asterix` warning-free in under 3 minutes on 16 cores
- [x] Lifter: loading DS, ES or SS (`mov`), popping FS, GS or SS and far pointers (`les`, `lds`) under the flat
      model, guarded: the flat selector changes nothing, any other value traps
- [x] Watcom's C runtime start-up runs as lifted code up to `WinMain`
- [ ] Traps in reachable code: none (27 left, all in the DOS version's code as far as seen: `int 10h/16h/21h/31h`,
      port I/O; plus one `int3`, one far call and one write to an immediate to check)
- [x] `cli`/`sti` lifted as nothing (Windows 95 and 98 allowed them in a 32-bit program; there are no
      interrupts here)

### M4 – Boots

- [x] kernel32: the 17 missing imports of the game and its runtime: TLS (`TlsAlloc`, `TlsGetValue`,
      `TlsSetValue`, `TlsFree`), events and mutexes (`CreateEventA`, `SetEvent`, `ReleaseMutex`),
      `SetConsoleCtrlHandler`, `GetFileSize`, `GetTickCount`, `GetUserDefaultLCID`, `GetProfileStringA`,
      `GetShortPathNameA`, `GetLogicalDriveStringsA`, `FormatMessageA`, `LocalFree`; both import descriptors
      (`KERNEL32.dll` and `KERNEL32.DLL`) bound
- [x] Watcom's C runtime start-up: its heap, its segment handling, `SetConsoleCtrlHandler`, the `cli`/`sti`
      pair around a flag (lifted as nothing, as Windows 95 lets it be); threads: none started up to the title
- [x] advapi32: the registry (`RegCreateKeyExA`, `RegOpenKeyA`, `RegQueryValueExA`, `RegSetValueExA`) in
      memory and in `registry.txt` in the user directory; the game creates its key itself (nothing pre-filled)
- [x] user32: `FindWindowA` (another instance), `RegisterClassExA`, `ShowWindow`, `MoveWindow`,
      `SetWindowLongA`, `CallWindowProcA`, `SystemParametersInfoA`, `WaitMessage`, `OffsetRect`, `LoadBitmapA`,
      `wsprintfA`; the menu (`CreateMenu`, `AppendMenuA`, `SetMenu`, `GetMenu`, `CheckMenuItem`, `DrawMenuBar`)
      kept as state and offered by the shell; dialogs (`DialogBoxParamA`, `GetDlgItem`, `SetDlgItemTextA`,
      `SendDlgItemMessageA`, `EndDialog`, `EnableWindow`) answered without a window of their own
- [x] comctl32 `PropertySheetA` (the settings dialog, from the window's menu): answered as cancelled; its pages
      are Display (screen size), Players, Sound (effects, music), Configure Keys and Configure Buttons
- [ ] The settings dialog's choices offered by the shell instead (M5)
- [x] gdi32 `GetDeviceCaps` (a 16-bit desktop: the game counts colours as `1 << (planes * bits)`),
      `GetStockObject`
- [x] winmm: the joystick (`joyGetDevCapsA`, `joyGetPos`, `joySetCapture`, `joyReleaseCapture`) from the
      platform's gamepads (joystick 1); MCI (`mciSendStringA`, `mciGetErrorStringA`) parsed and kept: the game
      opens `intro1.mid` and plays it with notify (M6 makes it sound)
- [x] DirectSound by ordinal 1 (`DirectSoundCreate`) bound to the HLE's `dsound`; the game creates 15 buffers
- [x] The CD check passes: it looks on every CD drive for `obelix.bmp` with its size (65 080 bytes); the
      manifest's `cd_dirs` now also takes a file at the disc's root, `recomp extract` copies it to `cd/`
- [x] The language: `GetProfileStringA("intl", "sLanguage")` preselects it (`ENU`, `FRA`, `DEU`, …, English when
      unknown), from the shell's `--language`/`RC_LANGUAGE` or the system locale; the game then asks with a
      screen of flags (French, English, German, Spanish, Brazilian Portuguese, Italian)
- [x] The game creates its window and DirectDraw; `asterix --check` lists nothing; the copyright screen, the
      Infogrames logo and the language screen are drawn

### M5 – Picture and input

- [x] The display mode: none is set, the game runs in a window (`DDSCL_NORMAL`, a clipper), draws into an
      offscreen surface in the desktop's format and blits it into its window's client area (640×400, the
      320×200 picture doubled); the frame shown is that client area (the status bar, not drawn, has no height)
- [x] The game's pacing: its logic steps 14 ms by `GetTickCount`; it draws as fast as it can, held to 60
      frames a second at its blit to the primary surface
- [ ] DirectDraw: the version 1 interface and what `QueryInterface` reaches, palettes (`CreatePalette`,
      `SetPalette`, `SetEntries`, `GetEntries`), 8-bit surfaces converted through the palette at `Flip`, palette
      animation (fades) shown as the game changes the entries, `Blt`/`BltFast` with colour keys at 8 bits,
      `Lock` on the primary and the back buffer, `WaitForVerticalBlank`
- [x] The title screen, the menus and the first level (headless and on SDL's offscreen driver; the window by
      hand is open)
- [x] Keyboard through window messages: the language screen (arrows, Enter or Space), the intro and menus
      (Enter), walking in the first level (arrows); Esc quits the game
- [ ] Keyboard through window messages (`WM_KEYDOWN`/`WM_KEYUP`, the scan codes the game reads); the controls as
      on the original, redefinable as the game allows
- [x] Joystick through winmm from SDL's gamepads (joystick 1): the stick or the directional buttons move,
      South jumps, East punches, West runs (the game's own default buttons; checked by scripted input with
      `RC_PAD=1`)
- [ ] A gamepad tried by hand in the window
- [x] Window: any size, the picture scaled with its proportions kept; F11 and Alt+Enter for full screen;
      `AsterixObelixRecomp.cfg` in the user directory: language, full screen at the start, sharp or smooth
      scaling, the frame limit, the music's volume
- [ ] Scripted runs: `RC_INPUT`, `RC_FRAMES`, `RC_SCREENSHOT`, `RC_CLOCK=virtual` reach the first level
- [x] OPTIONS in the pause menu (between CONTINUE and EXIT): a page in the game's font and language (French,
      English, German, Spanish, Portuguese, Italian; the texts translated for the project) with the music's and
      the sound effects' volume, full screen, the picture smooth, sharp or by OmniScale, and the frame rate's
      limit, applied at once and kept in `AsterixObelixRecomp.cfg`; natively and in the browser
- [x] OmniScale (SameBoy's, by way of WarioLand3Recomp; Expat licence) at exactly the window's size, from
      the game's 320×200: one shader (`platform/shaders/omniscale.glsl`) on SDL's GPU renderer natively
      (translated by naga at build time to SPIR-V for Vulkan and MSL for Metal; checked on Vulkan, lavapipe),
      by WebGL2 in the browser (checked in headless Firefox: the same picture as Vulkan's); without Vulkan or
      Metal (a Direct3D 12 only Windows, the Switch, old Android) on OpenGL 3.3 or ES 3.0, the window drawn by
      our own GL code (checked with Mesa: GL, ES and Vulkan give the same picture, smooth and sharp the
      same as SDL's renderer); with none of them on the CPU's threads, the same algorithm (to rounding the
      same picture; 11 ms a frame at 1080p, 21 ms at 4K on a busy 16-thread machine, in the window's
      thread so the game does not wait)
- [ ] OmniScale on Metal (macOS, iOS) seen running: built, not yet tried on a Mac
- [x] Sharp is sharp-bilinear on every system (the Switch and the Vita included): the picture enlarged by the
      largest whole factor that fits, nearest, on the CPU (no shader), then linearly by the renderer; at a
      size the factor fills, nearest neighbour itself (the GPU renderer, OpenGL and SDL's renderer give the
      same picture within 2 steps at 1920 × 1080, the same at 1280 × 800); in the browser the whole pixels
      drawn on the page's canvas, which the page enlarges linearly
- [x] Super-xBR (`scale = superxbr`; Hyllian's, MIT licence, from libretro's slang-shaders): the picture
      doubled by its three passes (`platform/shaders/superxbr.glsl`), twice for a window at least three
      times the picture's size, then enlarged linearly (`platform/src/chain.rs` plans the passes for every
      path): SDL's GPU renderer (render targets), OpenGL (framebuffers), WebGL2 (`web/scale.js`) and the CPU
      (`platform/src/superxbr.rs`, doubled once: about 11 ms a frame on a busy 16-thread laptop, twice
      about 40). Checked on a level's frame at 1728 × 1080: Vulkan (lavapipe) and WebGL2 in headless
      Firefox within 8 steps (0.007 % of the pixels more than 2 apart), OpenGL (VMware's SVGA3D) within 14
      (0.2 %), the CPU's against the GPU's at the same doubling within 8 (0.06 %); not on the Switch or the
      Vita
- [x] MMPX (`scale = mmpx`; McGuire's and Gagiu's, MIT licence, from the paper's supplement): the picture
      doubled by one pass (`platform/shaders/mmpx.glsl`, the supplement's compute shader as a fragment
      shader), as often as Super-xBR, then enlarged linearly; the CPU (`platform/src/mmpx.rs`) doubles as
      often (6 ms a frame for twice); every new pixel one of the picture's colours, so the GPU renderer,
      OpenGL and the CPU give the same picture (1 step apart, the linear step's rounding); not on the
      Switch or the Vita
- [x] CRT-Lottes (`scale = crt`; Timothy Lottes' public domain shader as libretro's slang-shaders have it,
      its parameters' defaults): one pass at the window's size (`platform/shaders/crt-lottes.glsl`) on SDL's
      GPU renderer, OpenGL and WebGL2 (Vulkan and OpenGL within 1 step at 1728 × 1080); no CPU version: a
      port with the Gaussians from two powers of two and a table back to sRGB took 37 ms a frame at
      1728 × 1080 on a busy 16-thread laptop, so where no shader runs the OPTIONS page leaves it out
      (`render::available`) and a settings file's `crt` draws OmniScale; not on the Switch or the Vita
- [x] The game's difficulty on the OPTIONS page (the game's variable, kept in its registry value as its dialog
      would); the frame rate shown in the window's top right corner (`show_fps`), natively over the scaled
      picture in a font of its own, in the browser by the page; the page's list scrolls once it outgrows the
      screen (seven entries above BACK fit)
- [x] Widescreen (`widescreen = off | 16:9 | 21:9 | window`, on the OPTIONS page too), as the Wario Land
      projects' wider views: in a level the scene drawn again with the camera moved left and right, the game's
      data and buffer put back after (the original picture in the middle pixel for pixel the same), kept
      within the level, menus at their proportions; natively and in the browser (the same frames); as wide
      as the window by default
- [x] Widescreen: objects made as far beyond the wide view as beyond the original picture (the spawner's
      strips moved out; none made in sight, probed at 16:9, 21:9 and 3.1:1, the widest), sides of at most 150
      pixels; the background planes' rows meet the picture's (parallax); the pause menu and OPTIONS in the
      view's middle, drawn over the sides too; checked in level 1 and the sea level
- [x] Smooth motion (`interpolate`, on by default): the camera and the players' and objects' places blended
      between the logic's steps (9 1/3 ms) for the time shown, put in before the game lists its sprites and
      back after the scene is drawn; the drawn camera's steps half as uneven (real-time measurement), the
      game's course unchanged, the same frames in the browser; with the wide view
- [x] Vsync as the default frame limit (`fps = vsync`): the game hands over a frame once the window has shown
      the last; 60 a second without a window; the browser paces by the page's refresh
- [ ] Smooth motion beyond whole pixels (the camera's fraction at the window's scale) and for palette cycling
      and tile animation, which step with each drawing
- [ ] Browser and native scripted runs drift apart after a few thousand frames under some input (open)
- [ ] The game's other settings (its property sheet: keys, joystick buttons) offered too
- [x] Fast forward (Tab, a gamepad's right trigger; four times as fast, `fast_forward`) and rewind (Backspace,
      the left trigger; `rewind`, off by default: the level's state kept every frame, about 2 KiB, 64 MiB at
      most, the frame drawn again from it), natively and in the browser; checked by scripted runs
- [x] Rumble (`rumble`): a gamepad rumbles when a player is hit or loses a life (natively SDL's, in the browser
      `vibrationActuator`)
- [x] Touch controls (`touch = auto | on | off`): a pad, jump, punch, run, OK, the menu, rewind and fast
      forward, drawn over the frame, the game's own keys pressed; natively and in the browser
- [x] The developer's tools (`developer`): the game's own debug menu (F1), its unlocking code at the logos no
      longer stopping the game (PC speaker ports); on OPTIONS the level to go to, the lives, invincibility
- [x] INFORMATION on the OPTIONS page: version, commit, build time, system, code
- [x] The browser's gamepad buttons in the platform's order (they were TechnoMage's PlayStation order)
- [ ] Further improvements decided one by one (decision log), each an option with the original as one choice

### M6 – Sound and music

- [x] DirectSound: secondary buffers played once (an effect) or round and round (`DSBPLAY_LOOPING`), `Stop`,
      volume, pan, frequency, `SetCurrentPosition`, `GetStatus`, `Lock`/`Unlock`; the HLE mixer at 44.1 kHz on
      the SDL audio stream
- [ ] Duplicate buffers (`DuplicateSoundBuffer`), should the game use them later
- [ ] The effects heard as on Windows (the maintainer, by hand)
- [x] MCI: the commands the game sends (`open sequencer!"<file>" alias <n> wait`, `play <n> from 0 notify`,
      `stop <n>`, `close <n>`) and `MM_MCINOTIFY` (`MCI_NOTIFY_SUCCESSFUL`) when a piece ends
- [x] MIDI: `rustysynth`'s sequencer and synthesizer (pure Rust, MIT) with GeneralUser GS v2.0.3 built in, cut to
      the 38 presets and the keys the 23 pieces play (`sf2-subset`, 10.4 MB instead of 32 MB, pinned by the
      audit); `RC_SOUNDFONT` for another; headless, a piece ends by the clock
- [x] `RC_AUDIO_DUMP`: the mixer's output recorded in headless runs (the intro's music, the title's, effects
      in the first level checked as levels per second)
- [x] The music's volume as a setting (`music_volume`)
- [ ] The music heard as on Windows' General MIDI synthesizer (the maintainer, by hand)

### M7 – In game

- [x] A new game starts and the first level plays with the keyboard (arrows, C run, V jump, B punch); a scripted
      run of running and jumping completes level 1 and plays level 2
- [x] The same with a gamepad (scripted: moving, jumping, punching)
- [x] A level's end stopped the game (a switch indexed by negative numbers in its score screen's animation): a
      `jump_tables` hint
- [ ] Scripted soak: an hour of input in the first levels without a trap (so far: 60 000 frames, about a quarter
      of an hour, of random keys in the first level, and 31 000 frames of running, jumping and punching: level 1
      completed, level 2, game over and back to the title four times, without a trap; under the virtual
      clock, at 300–500 frames a second)
- [ ] Settings and progress kept: what the game writes (registry, files) goes to the user directory and is read
      at the next start
- [ ] Every language of the executable starts (English, French, German, Spanish, Italian, Dutch, Swedish …: as
      many as the game has) **(open: which and how chosen)**
- [ ] All levels played through by hand, bonus levels included (the maintainer)

### M8 – Converter and platforms

- [ ] `recomp download asterix multi` from the fixed archive.org URL, size and SHA-256 checked; `recomp convert`
      builds with cargo into `out/asterix/`
- [x] Native code from the converter: a package's `data/code-<target>-obelixw.exe.bin` (Cranelift) with
      `data/game`; `RC_NO_GENERATED` builds the template shell; `recomp convert --system linux` end to end: the
      ISO to a 44 MiB package in 2.5 s, which plays the first level as the compiled build does (the same frame)
- [ ] CI: audit, fmt, clippy, tests on Linux, Windows and macOS, the wasm crates; the Pages workflow (the page and
      the templates) and the release workflow (the converters), SDL3 built from source on every runner
- [x] Converter page (`web/`, `rc-web`): one multilingual CD, the user's own ISO or archive.org's, read in the
      browser by the same `rc-media` (ISO 9660, the old cabinet)
- [ ] The page's packages for the native systems checked against `recomp convert`'s
- [x] Browser player: `games/asterix-web` (the Rust runtime for `wasm32-unknown-unknown`), guest code from
      `rc-emit-wasm` (2.3 MB, in 2 s), JSPI, frames on a canvas; runs through the logo and the language screen
      into the intro in headless Firefox 158 (`tools/web-test/run`, about 70 frames a second)
- [x] The page's whole flow in headless Firefox (`tools/web-test/flow.html` on a site from `tools/build-web`):
      the ISO read and converted by `rc-web` in a worker (5 s), stored in the browser, played by `play.html`
- [ ] The player's input, gamepads and Web Audio checked in a real browser (by hand)
- [ ] Windows x86-64 and ARM64: the shell with SDL3 linked statically (templates.yml) run on Windows
- [x] The Windows program's icon and file information, written by the build script in Rust (TechnoMageRecomp's
      `build_res.rs`)
- [ ] Linux x86-64 and ARM64: an AppImage with the desktop entry and AppStream metadata, built on the oldest
      Ubuntu runner
- [x] The AppStream metadata and the desktop entry in the game's six languages (`appstreamcli validate
      --pedantic`, `desktop-file-validate`)
- [ ] macOS: an app bundle with a universal shell (Apple silicon and Intel)
- [x] macOS: the app's icon (`.icns` in Contents/Resources, `CFBundleIconFile`)
- [x] Windows: the package one program (the code and the game's files appended, unpacked once on the first
      start into `%LOCALAPPDATA%`; checked with a Linux program so packed)
- [x] The window's title (the version and commit), its application id (Wayland, X11) and its icon
- [x] Android: the shell as `libmain.so` in an APK with SDL3's own `SDLActivity` (built from SDL's Java source by
      `tools/build-android`: no Java here), the data unpacked from the assets on the first start, touch controls,
      gamepads, the back button as Esc, the whole screen; the APK built and the converter's package verified
      (apksigner)
- [ ] Android: run on a device
- [x] iOS: the code in the program (`__TEXT,__rcode`), started by `SDL_RunApp`, settings in Documents, the IPA's
      icons; CI job (`templates.yml`); the shell checks for `aarch64-apple-ios`
- [ ] iOS: built on a Mac and run (on in platforms.json, so on the page, before that: the maintainer's
      decision)
- [x] Nintendo Switch (homebrew `.nro`, decision log 2026-12-06): Rust's std for a target of our own
      (`switch/`, aarch64 Horizon on devkitA64's newlib and libnx, a pinned nightly, libc patched for std and
      the workspace, `getrandom` and `sysconf` in `rc_platform::horizon`); SDL3 release-3.4.18 with the
      sdl3-switch backend; `tools/build-switch` in devkitPro's pinned image; the game's code in an 8 MiB
      section of the program's text segment, filled by the converter (`rc_convert::nro`, no JIT), the game's
      files (`game/`, with directories) and the licences in the `.nro`'s RomFS, the icon and the NACP in its
      assets; 128 MiB of guest memory there, checked (`rc_abi::mem`); the user directory
      `sdmc:/switch/AsterixObelixRecomp`, `env.txt` for the run-time options; + as Esc
- [x] `recomp convert --system switch` and the page ("Nintendo Switch") make the `.nro` from the ISO in about
      2 s (30 MiB; the template 13 MB, deflated); the templates workflow's job `switch` builds the shell in the
      container. **Not run on GitHub yet**
- [x] The Switch package started (not on a console): RomFS mounted, the code run from its own section,
      OpenGL ES 3.2 with OmniScale's shader; the logos, the flags, the intro, the attract demo, then by the
      pad the title's menu, 1 PLAYER START, the first level (walking, jumping, punching), the pause menu by
      +. It found that std's `fs::copy` leaves an empty file on the SD card (it cannot set permissions
      there): the game's copy of `OBELIX.EPF` in the user directory was empty, now copied by its bytes
- [ ] The Switch package on a real console (**(open)**: none here): its speed, memory in applet mode, rumble
      and touch (the backend has neither), the music's and effects' sound
- [x] PlayStation Vita (homebrew `.vpk`, decision log 2026-12-06): Rust's own `armv7-sony-vita-newlibeabihf`
      (std with `-Zbuild-std`, the nightly of `vita/rust-toolchain.toml`, no patches); SDL3 from the
      sdl3-src crate's source with VitaSDK's CMake toolchain, its GXM renderer; `tools/build-vita` in
      VitaSDK's pinned image, the lifted code compiled into the program; 96 MiB of guest memory (checked, as
      on 32-bit hosts) in a 192 MiB newlib heap, smaller stacks; `ux0:data/AsterixObelixRecomp` for the
      game's files (`game/`), settings, saves, `log.txt` (stderr through newlib's descriptor table) and
      `env.txt`; Start as Esc; the guest's thread below the others; sharp pixels by default, no OmniScale;
      the icon as an 8-bit palette PNG (`recomp icon --system vita`); jobs `vita` in the templates and CI
      workflows (the shell, without lifted code). **Not run on GitHub yet**
- [x] The Vita program started (not on a console): the logos, the flags, the intro, the attract demo, the
      title's menu, by the buttons 1 PLAYER START, the first level (walking), the pause menu by
      Start; the game at 30–43 frames a second (`RC_TRACE=fps`)
- [ ] The Vita program on a real console (**(open)**: none here): its speed (the picture's presentation,
      the music's synthesizer on 444 MHz), memory, the touch screen, the sound
- [x] Our own 32-bit ARM code generator (decision log 2026-12-06), `rc_emit_native::arm32`, targets
      `arm32-vita` and `arm32-linux` (the same code, the guest memory each runtime reserves): ARMv7-A (A32),
      the guest registers in r4–r11, the CPU state in r12, guest memory's base in r3; a C entry per function
      for the runtime and a body that lifted functions call directly (`bl`, tail jumps `b`) with the
      registers in place; flags in the CPU state; every guest access checked against the target's guest
      memory (recorded in the blob, compared by the loader; a fault traps naming the function and address);
      division a runtime helper (the Cortex-A9 has no divide instruction). Before it, the IR's own clean-ups
      (`rc_ir::opt`): a compare and its conditional jump as one comparison, dead flags dropped (the liveness
      moved from rc-emit-wasm to `rc_ir::flags`), temporaries folded
- [x] Its tests: the encodings against GNU as; random IR programs (every operation at every width, the
      lifter's flag patterns and jumps, calls, tail calls, jump tables, loops, the helpers) run under
      `qemu-arm` in a small static ARM program and compared with an interpreter of the IR, which also checks
      that the clean-ups keep each program's effect (600 seeds of 24 functions pass; skipped without
      `qemu-arm`); the game built for 32-bit ARM Linux runs the converter's `arm32-linux` code under
      `qemu-arm` with the virtual clock into the first level, every compared frame identical to the x86-64
      build's (60 s there for 2600 frames, the lifted Rust compiled by rustc 94 s; in the first level the game's
      own time 5.2 s for 250 frames against 6.3 s, `RC_TRACE=profile`)
- [x] Vita packages from the converter: the shell (`tools/build-vita --shell`, without lifted code) has a
      4 MiB code section in its text segment; the template holds the program as the Vita's ELF; the converter
      fills the section and signs the program as VitaSDK's `vita-make-fself -s` does, byte for byte
      (`rc_convert::vita`); the `.vpk` has the game's files in `data/game/`. `recomp convert --system vita`
      and the page ("PlayStation Vita") make it from the ISO in about 2 s (16 MiB; the code 1.3 MB, the
      template 12 MB); the templates workflow's job `vita` builds the template in VitaSDK's container.
      **Not run on GitHub yet**
- [x] The Vita package started (not on a console): the logos, the flags, the intro, the title's menu, by the
      buttons 1 PLAYER START and the first level; as fast there as the program built from source
- [ ] The Vita package on a real console (**(open)**: none here): HENkaku's loader with the converter's
      signed program, its speed against the program built from source
- [ ] Every system checked by hand (the maintainer)

### M9 – Release v1.0

- [x] Version 1.0.0 set (`VERSION`, the workspace's crates, the AppStream release); the tag follows the checks
- [ ] Played through by hand; every system checked (M8)
- [ ] Release notes with the known issues (`docs/RELEASE-NOTES.md`); README for players
- [ ] Tag `v1.0.0` and publish the release (the converters for Linux, Windows and macOS attached)

## Patches

No official patch for the Windows version is known **(open)**: the CD's executable (linked 1999-10-12) is the
one supported. Should a patch turn up on archive.org, it is pinned like a medium (fixed URL, size, SHA-256) and
applied by `recomp extract`, as the sister projects do.

## Platform: SDL3

The platform layer uses **SDL3 through the `sdl3` crate** (its safe API): window, renderer, keyboard, mouse,
gamepads, haptics, touch, audio, on Windows, Linux, macOS, Android and iOS. SDL3 is the one C dependency; the crate
builds it from source and links it statically (`sdl-static`, the shell's default), so neither players nor
developers install anything.

How the recompiled game fits into it:

- **Who owns the loop.** Natively SDL3 does, on the main thread: the guest (the game's own message loop) runs
  on its own thread, hands over finished frames (`rc_platform::submit_frame`) and takes input through the HLE
  layer's queues. In the browser there is no SDL: the guest is a JSPI coroutine on the page's thread that gives
  way at every frame (as in TechnoMageRecomp).
- **Drawing.** DirectDraw surfaces live in guest memory; at each flip the HLE layer converts the shown surface
  (through the palette at 8 bits) to RGBA and hands it over; the window uploads it into a streaming texture and
  SDL's renderer (Vulkan, Direct3D, Metal or OpenGL, as SDL picks) scales it with its proportions kept.
- **Audio.** The HLE mixer (DirectSound buffers and the MIDI synthesizer) fills an SDL audio stream through its
  callback at 44.1 kHz stereo.
- **Input.** SDL's keyboard events become window messages with scan codes and virtual keys; the mouse is mapped
  through the letterboxing; gamepads become one winmm joystick.
- **Scripted runs and CI.** The null backend (no SDL): frames kept for screenshots, scripted input, virtual
  clock, as in the sister projects.
- **Costs.** SDL3's build adds about a minute to a clean build and needs CMake and a C compiler on the build
  machine (not on the players'); the crate's version is pinned in the workspace and upgrades are their own
  commits.

## Definition of done (per release)

- The game can be played to the end natively and in the browser.
- No trap and no unimplemented import in a one-hour soak.
- The converter produces the builds from the archive.org ISO and from a local copy.
- Docs current: PLAN ticked, RESEARCH answered, TARGETS and the manifest in sync.

## Risks

| Risk | Impact | Plan |
|------|--------|------|
| Watcom code meets a recompiler built for MSVC | functions missed, wrong bounds, traps | opt-in hints per compiler, the coverage report to 100 %, every leftover explained (M2) |
| DOS code inside the Windows executable | traps if a DOS path is taken | named traps; find out which paths the Windows build can take (`int 31h` in the runtime's start-up?) |
| Segment register handling in Watcom's runtime | a far pointer to another selector | guarded loads trap with the address; the flat selector is all the game should use |
| MIDI through MCI | music silent or wrong | a MIDI player and `rustysynth` with a free General MIDI SoundFont, compared with Windows' synthesizer by ear |
| 8-bit palette effects | wrong colours, missing fades | the palette applied at every flip and on `SetEntries` of the primary's palette; screenshots compared with a capture from Windows (by hand) |
| The game's timing (vertical blank, `GetTickCount`) | runs too fast or uneven | the original rate measured on Windows; the frame limit as a setting |
| SDL3 on Android and iOS (its Java glue on Android) | a dependency beyond Rust | SDL's own `SDLActivity`, compiled from its source at build time (decision log) |
| archive.org item changes or vanishes | download fails | the pinned SHA-256 refuses a changed file; a local copy keeps working |

## Research questions

Tracked with answers in [RESEARCH.md](RESEARCH.md):

1. How does the CD check work (`GetLogicalDriveStringsA`, `GetDriveTypeA`, a file on the disc,
   `C:\asterix.CD\OBELIX.CFG`)?
2. How is the language chosen (registry, `GetUserDefaultLCID`, the launcher)? Which languages does the
   executable have?
3. Which display mode and pixel format, and which DirectDraw interface level?
4. Which MCI commands, and how does the game learn that a piece ended?
5. What does the property sheet (`PropertySheetA`) and the window's menu set?
6. Which threads does the game start?
7. Is any of the DOS code (`int 21h`, `int 31h`, port I/O) reachable on Windows?
8. `OBELIX.EPF`: its format, as far as the HLE or the shell need it (probably not at all).
9. Does an official patch exist?

## Decision log

| Date | Decision | Why |
|------|----------|-----|
| 2026-12-05 | TechnoMageRecomp is the template; its crates are copied at `af942fb`, not vendored | Rust only, the newest Win32 toolchain; same as the sister projects |
| 2026-12-05 | SDL3 through the `sdl3` crate (safe API), built from source and linked statically by default | the maintainer's choice; a 2D game needs no wgpu; nothing to install for players or developers |
| 2026-12-05 | The input is the ISO, read by `rc-media`, also in the browser | the maintainer's choice; the archived medium is the ISO |
| 2026-12-05 | Watcom's patterns are opt-in hints (`unaligned_functions`, `flat_segments`, `dos_paths`); the register switch form is recognised always (it needs a relocated table address) | shared code stays general and MSVC binaries keep their stricter checks |
| 2026-12-05 | Segment loads (`mov ds`, `pop fs`, `les`) are lifted as a guard: the flat selector is a no-op, another value traps | Watcom's runtime saves, restores and reloads segment registers with the values they hold; a real segment change cannot be honoured |
| 2026-12-05 | 4 shards instead of 16 | the game's code is about a ninth of TechnoMage's |
| 2026-12-05 | `rc-unpack` kept although the executable is not packed | a shared crate; removing it would change four others |
| 2026-12-05 | `cli`/`sti` lifted as nothing | the game guards a flag with them; Windows 95/98 allowed it, and guest threads switch only at calls |
| 2026-12-05 | Windowed DirectDraw: the frame is the window's client area; the status bar has no height | the game sizes its window from the picture and the status bar; a status bar we do not draw must not take room |
| 2026-12-05 | Frames held to 60 a second by default (at the blit to the primary surface too) | the game draws as fast as it can; its logic keeps its own time |
| 2026-12-06 | The music by `rustysynth` with GeneralUser GS cut to what the pieces play, built into the program | as WarioLand3Recomp; the licence allows it; players need nothing beside the program |
| 2026-12-06 | A DirectSound buffer played without `DSBPLAY_LOOPING` plays once | TechnoMage's HLE knew only Bink's streaming buffer; this game's effects are one-shots |
| 2026-12-06 | A function called through a table makes its entries functions | Watcom's state handlers: called, and also reached by a jump through the same table |
| 2026-12-06 | OPTIONS in the pause menu, drawn by the game's own routines in its font and language | the maintainer's request; it looks and works as the game's menus; the hook replaces the menu routine and calls the game's drawing, input and music routines |
| 2026-12-06 | Portuguese "AJUSTES" for options | the font has no Õ for "OPÇÕES" |
| 2026-12-06 | Smooth motion and vsync on by default | the maintainer's request; the game's places are blended before it lists its sprites (its display lists are made once a frame from the objects, so their places, not the lists, are kept per step); drawn two steps behind the game's clock, so the time always lies between two kept steps |
| 2026-12-06 | Widescreen as wide as the window by default | the maintainer's choice (the original's view one setting away) |
| 2026-12-06 | Widescreen by drawing the scene again beside the original, the game's state put back | as the Wario Land projects: the original picture unchanged, the game's state only read; the game's own drawing routines draw the sides (its planes, tiles and objects as they are), where making it draw a wider buffer would mean changing every routine that assumes 320 or 336; off by default, the original's look first |
| 2026-12-06 | Android with SDL's own `SDLActivity`, compiled from SDL's source by `tools/build-android` | as WarioLand3Recomp: no Java in the repository, the same SDL the other systems use; the data unpacked from the APK's assets into the app's storage (TechnoMageRecomp's index, `files.txt`), as the game reads files with the file system |
| 2026-12-06 | Rewind by the guest's memory at one point of the level's loop | the host's call stack holds the lifted functions' frames, so a state is only taken and put back where the game always arrives through the same calls (the frame's showing from the level's loop); pictures left out and drawn again; within one level |
| 2026-12-06 | The developer's tools are the game's own debug menu | it exists in the binary (shared with DOS), unlocked by a code; the shell only checks that code without the PC speaker and adds the level, the lives and invincibility to OPTIONS |
| 2026-12-06 | OpenGL (3.3 core, ES 3.0) for OmniScale's shader where SDL's GPU renderer has no Vulkan or Metal | the maintainer's request; SDL's own OpenGL renderer takes no custom shaders, so with OpenGL the window is drawn by our code (glow, pure Rust bindings), the shader's GLSL used as it is; chosen before the window opens (`SDL_GPUSupportsShaderFormats`), as an OpenGL window must be made as one |
| 2026-12-06 | OmniScale as one shader on every GPU (SDL's GPU renderer natively, WebGL2 in the browser), the CPU where there is no Vulkan or Metal | the maintainer's choice; SDL 3.4 runs custom shaders only on its GPU renderer; naga (pure Rust) translates GLSL to SPIR-V and MSL, Direct3D's DXIL would need Microsoft's compiler, so the renderer asks SDL for Vulkan or Metal (Windows gets Vulkan); exact window size on the CPU too, cheaper than the whole-factor version thanks to decisions cached per half row of texels |
| 2026-12-06 | (superseded by the line above) OmniScale on the CPU natively, as a WebGL2 shader in the browser | the maintainer's request for every system; CPU code runs on all of SDL's (Android, the Switch included) without a shader per graphics API; the browser's player has one thread, too few for the CPU version, and SameBoy's OmniScale is a GLSL shader in the first place |
| 2026-12-06 | **The Nintendo Switch as a homebrew `.nro`**, as WarioLand3Recomp and WarioLandVirtualBoyRecomp do it: SDL3 release-3.4.18 with the Switch backend of github.com/neomody77/sdl3-switch (both pinned), devkitPro's libnx, newlib, Mesa and the GCC runtime as the Switch's system libraries (`LICENSES/Switch.txt`, in each package), std from a target of our own (`switch/`) built by a pinned nightly with `-Zbuild-std` | Rust has no std target for the Switch; "Rust only" stays the rule for our sources, SDL3 the one C dependency we build; the sister projects' way, tried there |
| 2026-12-06 | **The Switch runs the game's code from the program's text segment** (an 8 MiB section `.text.rcode` marked `RCSPACE`, the iOS section's directory inside), the game's files from the `.nro`'s RomFS (a RomFS with directories: `game/` as a package's `data/game/`) | homebrew gets no memory it may make executable; the RomFS is read-only, and the game's writes go to the user directory anyway (`rc_runtime::vfs`); the Linux ARM64 code runs unchanged (the same calling convention, x18 left alone as Android needs) |
| 2026-12-06 | **128 MiB of guest memory on the Switch, checked**, instead of the whole 4 GiB address space | Horizon commits memory as it is allocated (no pages on first touch); the game uses about 40 MiB (the image, allocations from 32 MiB, the information blocks below the top); the Rust side checks every access as in the browser, the converter's code does not (the game stays inside, as it does on Windows) |
| 2026-12-06 | **On the Switch + is Esc** (the pause menu, OPTIONS) besides the game's button 8; `env.txt` in the user directory for the run-time options | the Switch has no keyboard, and the game takes no button for its pause menu; the homebrew menu starts programs without an environment |
| 2026-12-06 | **The PlayStation Vita as a homebrew `.vpk` built from source**: Rust's tier-3 `armv7-sony-vita-newlibeabihf` with `-Zbuild-std`, SDL3 (the sdl3-src crate's) with VitaSDK's toolchain, `tools/build-vita` in VitaSDK's image pinned by digest; the lifted code compiled into the program | the converter's native code is Cranelift's, which has no 32-bit ARM back end; a Vita package needs the game's code built for ARMv7. Open for the maintainer: an ARMv7 back end of our own, the WebAssembly code run by an interpreter (too slow on a 444 MHz Cortex-A9), or the Vita built from source only (as now) |
| 2026-12-06 | **96 MiB of guest memory on the Vita, 192 MiB of newlib heap**, the guest's thread with an 8 MiB stack (others 2 MiB) and a lower priority | the Vita commits memory as it is allocated; the game uses about 40 MiB of its address space; its scheduler gives a core to the highest priority until it waits, and the game polls its clock without waiting |
| 2026-12-06 | **On the Vita Start is Esc** (the pause menu); the picture sharp, no OmniScale (the OPTIONS page offers smooth and sharp) | the Vita has no keyboard; the maintainer's decision for the picture |
| 2026-12-06 | **A gamepad's Start is Esc in a level, Enter elsewhere, on every system** (the pause menu; the intro's screens skipped), the game's opt-in (`rc_platform::pad::set_start_key`, set each frame by `frame.rs`; the HLE layer presses the key and lets the same one go), replacing the Switch's and the Vita's own rules | the game takes no gamepad button for its pause menu; Esc outside a level ends the game (on the Switch it looked like a crash) |
| 2026-12-06 | **No OmniScale on the Switch** either (`rc_platform::render::OMNISCALE`): smooth or sharp, sharp by default | the maintainer's decision: the shader option misbehaved on the console |
| 2026-12-06 | **Sharp is sharp-bilinear** (rsn8887's, public domain; libretro's `sharp-bilinear-simple`), not a new option: whole pixels by the largest factor that fits, on the CPU, then linearly; plain nearest neighbour no longer offered | the maintainer's decision: even squares at sizes no whole factor fills (544 / 200 on the Vita, 720 / 200 on the Switch); no shader, so every renderer and system has it |
| 2026-12-06 | **CRT-Lottes as a picture option, as a shader only** (not on the Switch or the Vita): one pass at the place's size from the picture's own pixels; without a shader (no Vulkan, Metal or OpenGL) not offered, OmniScale drawn instead | the maintainer's request and rule: on the CPU only if it reaches 60 frames a second at 1080p with threads; it did not (37 ms a frame) |
| 2026-12-06 | **MMPX as a picture option** (not on the Switch or the Vita), doubled as Super-xBR (once, twice from three times the picture's size), then linearly; the same on the CPU (integer rules, cheap) | the maintainer's request |
| 2026-12-06 | **Super-xBR as a fourth picture option** (not on the Switch or the Vita), libretro's three passes with its preset's settings (mode "Details", edge strength 3), the picture doubled once, or twice from three times its size, then enlarged linearly (the preset's jinc2 and deblur passes left out); one GLSL source for every path, the passes planned once (`chain`); pass 0 writes a picture of twice the size holding the texels and the centres, so each pass reads one texture (SDL's render states bind one); on the CPU doubled once | the maintainer's request; doubling twice on the CPU takes about 40 ms a frame on a 16-thread laptop |
| 2026-12-06 | **The Vita's package carries its licences** (`LICENSES.txt` in the `.vpk`: the program's, `LICENSES/Vita.txt`, GeneralUser GS); pthread-embedded, linked statically, under the LGPL 2.1, the program's source and build script let it be linked again | the maintainer's decision; the LGPL's terms for a static link |
| 2026-12-06 | **Vita packages from the converter, with a 32-bit ARM code generator of our own** (`rc_emit_native::arm32`, Rust, no LLVM at conversion time); the code in the program's text segment, the program signed by the converter as `vita-make-fself` does | the maintainer's decision: Cranelift has no 32-bit ARM back end; code in the program needs no executable memory at run time, and one signed program is what HENkaku loads |
| 2026-12-06 | **The Vita offered on the page before a console test** (`"vita": true`); its code section 4 MiB (the game's ARM code 1.3 MB) | the maintainer's decision |
| 2026-12-06 | **32-bit ARM Linux is no system of its own**: `arm32-linux` stays the code generator's test target (the qemu-arm tests and the game's comparison run), not offered by the page, the converter or the workflows | the maintainer's decision |
| 2026-12-06 | **Every package carries `LICENSES.txt`** beside the game's files (`rc_convert::install::LICENSES`): the program's MIT licence, GeneralUser GS, OmniScale, Super-xBR, MMPX, CRT-Lottes, and the Rust crates' and SDL3's licences, collected by rc-convert's build script from `cargo metadata` (the programs `asterix` and `asterix-web`, every feature and platform, each text once; as WarioLand3Recomp's `recomp licenses`); the Switch's and the Vita's packages their system libraries' besides | the maintainer's decision: the notices of what the programs hold go with every copy |
| 2026-12-05 | Commits as `TerminShock` (author and committer), messages without AI tools or trailers | the maintainer's rule for the GameRecomp projects |
| 2026-12-12 | **Downloads on the command line accepted first too** (as in TechnoMageRecomp): before the first download of a run `recomp` (`download`, `--download`) shows the converter page's notice (a test keeps the two texts the same) and goes on only when "yes" is typed. No input, as in a script without one, is a refusal, and no option skips it; media already there are not asked about. |
