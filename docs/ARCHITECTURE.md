# Architecture

## Overview

```
 your game file               recompiler (Rust, recomp/)                    build (cargo, Rust + SDL3)
 ──────────────               ──────────────────────────────────            ─────────────────────────────
 Asterix.iso ─ extract ─► orig/asterix/cd-multi/                  generated/asterix/obelixw.exe-cd-multi/*.rs
 (archive.org)  (ISO 9660, old InstallShield 5 cabinet)                             │
                                     │                                              ▼
                     load ─► discover ─► lift ─► emit Rust ──────────►  + runtime/ + hle/ + platform/ (SDL3)
                    rc-pe  rc-discover  rc-x86  rc-emit-rust              + games/asterix/ (the shell)
                                ▲                                                   │
                  games/asterix/game.toml (hashes, discovery hints)                 ▼
                                                                          native program (cargo build)

 end users (no compiler):  ISO ─► recomp convert ─► Cranelift (rc-emit-native) ─► shell template + code blob
                           ISO ─► converter page ─► WebAssembly (rc-emit-wasm) ─► browser player
```

The recompiler runs **ahead of time**. It turns the pinned executable into Rust, one function per guest function.
The program links that code against the runtime (guest memory, the dispatcher) and the HLE layer (every imported
API). At run time the game reads its own data files from the user's install. We never convert or redistribute
assets.

This is the seventh project on the toolchain of TechnoMageRecomp (whose crates it takes over) and its sister
projects. What differs from TechnoMageRecomp:

| TechnoMageRecomp | Astérix & Obélix | Why |
|------------------|------------------|-----|
| Bevy, wgpu | **SDL3** (the `sdl3` crate, built from source) | a 2D game; the maintainer's choice |
| DirectDraw 7 and Direct3D 7 | DirectDraw (version 1 interface), 2D, 8-bit palette (expected) | the game is 2D |
| Miles, Bink (lifted), DirectInput | DirectSound, MCI MIDI music, winmm joystick, window messages | the game's imports |
| MSVC 6, UPX packed | **Watcom C/C++ 11**, not packed | discovery hints for Watcom's layout |
| InstallShield 7 and 5 | InstallShield 5, **old format** (no `.hdr`) | the CD |
| 16 shards | 4 shards | the code is about a ninth of the size |

## Pipeline (recomp/)

| Stage    | Crate | Job |
|----------|-------|-----|
| identify | `rc-manifest` | Load `games/asterix/game.toml`, match files by SHA-256. |
| extract  | `rc-media` | Read the ISO (ISO 9660), find the InstallShield cabinet (root or `disk1/`), read its header from `data1.cab` when there is no `data1.hdr`, inflate each file, check sizes and the manifest's hashes. |
| load     | `rc-pe` | Parse the PE: sections, imports, relocations, resources. |
| discover | `rc-discover` | The code map: recursive descent from the entry point, the relocations as exact pointers, switch tables (also Watcom's `mov reg,[idx*4+table]; jmp reg`), gap filling (with `unaligned_functions`: after any `ret` or zero fill), the coverage report. |
| lift     | `rc-x86` → `rc-ir` | Decode with `iced-x86`; integer, string, x87 and MMX into IR; unmodelled instructions become named traps. |
| emit     | `rc-emit-rust` | One Rust function per guest function, spread over 4 shard crates, a sorted dispatch table. |
| convert  | `rc-convert`, `rc-emit-native`, `rc-emit-wasm`, `rc-web` | Without a compiler: ISO → extract → lift → native code (Cranelift) into a shell template, or WebAssembly for the browser (M8). |
| CLI      | `rc-cli` (`recomp`) | `identify`, `info`, `list`, `extract`, `download`, `discover`, `codediff`, `lift`, `convert`, `template`. |

## Runtime model (runtime/, crate `rc-runtime`)

TechnoMageRecomp's runtime, with the same guest-visible behaviour and the same `Cpu` layout, so the Cranelift
and WebAssembly back ends work unchanged.

- **Start-up**: the shell finds the install (`--game-dir`, `$RC_GAME_DIR`), hashes the executable, maps it,
  binds its imports to the HLE layer, sets up stack, TIB and PEB and calls the entry point. The guest sees the
  install as `C:\ASTERIX` (`vfs::set_game`).
- **Guest memory**: a 4 GiB reservation on 64-bit hosts (commit on demand), a 768 MiB region of linear memory in
  the browser (`GUEST_TOP`: heaps, stacks and information blocks stay below it). Guest address `a` is host `base + a`. The image's base `0x400000` is used as is
  (the image could be relocated, but nothing needs it). Accessors are `#[inline]` unaligned little-endian loads and
  stores; the `unsafe` is confined to the `mem` module.
- **CPU state**: `#[repr(C)] struct Cpu` (eight GPRs, one byte per flag plus `df`, x87 fast mode, `fs` base,
  `mem`, `helpers`), the sister projects' `rc_cpu`. Lifted functions keep registers and flags in locals and write
  them back at calls, returns and indirect transfers. `cpuid` reports a P6-class CPU without SSE.
- **Calls**: direct calls are Rust calls; indirect ones go through `dispatch(cpu, target)`: patches, then the sorted
  tables of the lifted binaries, then the reserved import addresses. An unknown target stops with its address.
- **HLE**: every import has the signature of lifted code (`fn(&mut Cpu)`), reads its arguments from the guest
  stack and pops them. Each import gets a reserved guest address. `LoadLibraryA`/`GetProcAddress` answer for HLE
  modules too.
- **COM**: DirectX interfaces are objects in guest memory whose vtables hold reserved addresses named after the
  methods (`IDirectDrawSurface::Blt`), so the game's own vtable calls work unchanged.
- **SEH**: frames dispatched and unwound over the guest stack (MSVC's `_except_handler3`; Watcom's runtime
  installs its own handler, to be checked in M4).
- **Threads**: guest threads are cooperative, exactly one runs at a time. Native: one OS thread per guest thread,
  handing a baton (`Mutex` + `Condvar`), the sister projects' pthread backend. Browser: each guest thread is a
  JSPI stack with a shadow stack of its own; `web/player.js` switches between them and restores Rust's
  `__stack_pointer` around every wait.
- **Host threading**: natively SDL3 owns the main thread and the event loop; the guest runs on its own thread and
  hands over frames (`rc_platform::submit_frame`) and takes input and audio requests. In the browser there is no
  SDL: the guest runs on the page's thread as a JSPI coroutine that gives way at every frame (`frame_js`), and
  the page shows frames on a canvas, feeds input and pulls audio (`web/play.js`).
- **Host services** (`host`): files, clocks, settings (`RC_*`), logging and sleeping, from `std` natively and from
  the player's imports (`rc_js`) in the browser; nothing else in the runtime or the HLE layer touches `std::fs`,
  `std::time` or `std::env`.
- **Clock**: real time, or a virtual clock for scripted runs (`RC_CLOCK=virtual`), `timeGetTime`,
  `QueryPerformanceCounter`, `rdtsc`.
- **Files**: a case-insensitive VFS with `\` → `/`. The CD's drive is virtual: `GetLogicalDrives`,
  `GetDriveTypeA` (`DRIVE_CDROM`) and `GetVolumeInformationA` (the disc's label) describe a drive whose root is the
  folder `recomp extract` copied the CD files to. Writes (settings, saves) go to the user directory.

## HLE layer (hle/, crate `rc-hle`)

| Module | Backed by | Notes |
|--------|-----------|-------|
| `kernel32` | runtime | Watcom's CRT start-up, heap, files, threads; TLS and events to add (M4) |
| `user32` | platform input | one window, the message queue from host input; menus and dialogs to add (M4) |
| `small` | runtime, platform | gdi32, ole32, winmm; advapi32 (registry), the joystick and MCI to add (M4, M6) |
| `ddraw` | guest memory | DirectDraw surfaces in guest memory, flips become frames; palettes to add (M5) |
| `dsound` | platform audio | streaming buffers mixed by `mixer` |

## Platform layer (platform/, crate `rc-platform`)

A thin Rust API between the HLE layer and the host; nothing above it names SDL types.

- The **frame sink** (`submit_frame`, `latest_frame`, `wait_frame`), **input** (`Input` to the HLE layer's sink),
  the **audio mixer** connection (`audio::mix`, 44.1 kHz stereo), render options (full screen, frame limit).
- **`sdl_app`** (feature `sdl`): the SDL3 window. The guest runs on its own thread; the main thread runs SDL's event
  loop, uploads each new frame into a streaming texture and draws it letterboxed with its proportions kept.
  What draws the window (`screen`) is chosen as it opens: SDL's GPU renderer where it runs with Vulkan or
  Metal (`gpu`; the pixel art scalers' shaders, `shaders/*.glsl` translated by `build.rs` with naga, custom
  render states there, a scaler's passes into render targets), else OpenGL 3.3 or ES 3.0 drawn by `screen`
  itself (the shaders' GLSL as it is, the passes into framebuffers), else SDL's usual renderer with the
  scalers on the CPU (`omniscale`, `superxbr`, `mmpx`; CRT-Lottes is a shader only, OmniScale there). Which passes a scaler draws at which sizes is `chain`'s,
  the same for every path and for the browser's WebGL2 (`web/scale.js`).
  Keyboard events become scan codes and virtual keys, the mouse is mapped through the letterboxing, gamepads
  become one joystick, the mixer feeds an SDL audio stream. F11 or Alt+Enter switch to full screen.
- Without a window (`--headless`, `RC_HEADLESS`) frames are kept for screenshots (`RC_SCREENSHOT`).

## Games (games/asterix/)

| File | Purpose |
|------|---------|
| `game.toml` | Manifest: the medium (URL, size, SHA-256), the binaries with role, treatment and hashes, discovery hints. |
| `src/lib.rs`, `src/main.rs` | The shell: arguments, the install, the hash check, boot, the window. |
| `lifted/` | The 4 shard crates the lifted Rust is built in (`shard-build.rs` includes their part of `generated/`). |
| `linux/` | The AppImage's desktop entry and AppStream metadata. |

## Generated code (generated/, git-ignored)

`generated/asterix/obelixw.exe-cd-multi/`: `codemap.json`, `shard_NN.rs`, `mod.rs`. It is derived from
copyrighted code, so it is **never committed**, never uploaded and never put into issues.
