# Plan

## Goals

1. **Astérix & Obélix runs natively** from its original executable: the Windows version of Infogrames' platform
   game (1999, developed by East Point Software), from the multilingual European CD archived on archive.org
   ([TARGETS.md](TARGETS.md)).
2. **Platforms: Windows, Linux, macOS, Android, iOS and the browser (WebAssembly)**, as TechnoMageRecomp.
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
| M2  | Find the code | 🔶 | Coverage report for `obelixw.exe`: 100 % classified, every leftover settled by analysis or a manifest hint. |
| M3  | Lift and build | 🔶 | Every reachable function lifts without trap; the Rust compiles warning-free and links into `asterix`. |
| M4  | Boots | ⬜ | Watcom's CRT start-up, registry, files and the CD check; the game opens its window and DirectDraw. |
| M5  | Picture and input | ⬜ | The title screen through DirectDraw (8-bit palette) in the SDL3 window; keyboard and joystick. |
| M6  | Sound and music | ⬜ | DirectSound effects; the MIDI music (MCI) played by a SoundFont synthesizer (`rustysynth`). |
| M7  | In game | ⬜ | Every level can be played through; settings and progress kept. |
| M8  | Converter and platforms | ⬜ | `recomp convert` and the browser page take (or download) the ISO and make Windows, Linux, macOS, Android, iOS and browser builds. |
| M9  | **Release v1.0** | ⬜ | Played through on Linux, Windows and in the browser; release notes. |

### M0 – Foundation

- [x] Shared crates from TechnoMageRecomp at `af942fb` (recompiler, runtime, HLE); TechnoMage's game crates, the
      Direct3D, Miles, DirectInput and Bevy/wgpu code left out
- [x] `rc-platform` on SDL3 (`sdl3` 0.23, `build-from-source-static` by default): window, streaming texture with
      the picture letterboxed, keyboard (scan codes and virtual keys), mouse, gamepads, audio stream; null backend
- [x] `games/asterix`: shell (`--game-dir`, `--check`, `--headless`), 4 shard crates, `game.toml`
- [x] `tools/audit.sh` and hooks for this game's file types; icon (`tools/icons/asterix.svg`, our own drawing)
- [x] Workspace tests, `cargo fmt`, clippy clean
- [ ] CI workflows (`.github/`) adapted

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
- [x] 99.5 % classified, 46 125 instructions, 4 indirect jumps unresolved, 0 warnings
- [ ] The remaining 0.5 % (760 bytes) settled
- [ ] The 4 unresolved jumps explained (one is a table of tables at `0x412944`)

### M3 – Lift and build

- [x] `recomp lift`: 1 557 functions, 46 387 instructions, 11.9 MB of Rust in 4 shards, in 2 s
- [x] `cargo build --release -p asterix` warning-free in under 3 minutes on 16 cores
- [x] Lifter: loading DS, ES or SS (`mov`), popping FS, GS or SS and far pointers (`les`, `lds`) under the flat
      model, guarded: the flat selector changes nothing, any other value traps
- [x] Watcom's C runtime start-up runs as lifted code up to `WinMain`
- [ ] Traps in reachable code: none (31 left, all in the DOS version's code: `int 10h/16h/21h/31h`, port I/O;
      plus one `int3`, one far call and one write to an immediate to check)

### M4 – Boots

- [ ] The 53 missing imports (`asterix --check`; the first called is `FindWindowA`, at the start of `WinMain`): advapi32 registry (backed by a file in the user directory),
      winmm joystick and MCI, user32 menus and dialogs, kernel32 TLS, events, `GetFileSize`, `GetTickCount`,
      `GetUserDefaultLCID`, comctl32 `PropertySheetA`, DirectSound ordinal 1
- [ ] The CD check passes (a virtual CD drive with the disc's label)
- [ ] The game creates its window and DirectDraw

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
