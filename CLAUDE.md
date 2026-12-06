# AsterixObelixRecomp – orientation for a new working session

Static recompilation of Infogrames' *Astérix & Obélix* (Windows, the 2001 re-release; developed by East Point Software) into
**Rust**, on a Rust runtime with an **SDL3** platform layer (the `sdl3` crate). Seventh project on the toolchain of
`../TechnoMageRecomp` (and `../TropicoRecomp`, `../CulturesRecomp`, `../HoMM4Recomp`, `../SackedRecomp`,
`../WarioLand3Recomp`, github.com/GameRecomp). TechnoMageRecomp is the template for the recompiler crates, the
runtime, the HLE layer, the converter and the conventions; WarioLand3Recomp for the SDL3 platform. Start here,
then read `docs/PLAN.md` (milestones, decision log), `docs/RESEARCH.md` and `docs/TARGETS.md`.

## State (2026-12-06, version 1.0.0, not yet tagged)

M0–M4 done, M5–M8 far along (docs/PLAN.md); release docs written (README after WarioLand3Recomp's,
CHANGELOG.md). The game plays: the title, the menus, level 1 completed and level 2 by scripted input (arrows,
C run, V jump, B punch; the gamepad: South jump, East punch, West run, Start: Esc in a level, Enter elsewhere),
with the DirectSound effects and the MIDI music (`rustysynth`, a GeneralUser GS subset built in). Discovery
classifies 99.82 %. The converter makes every package from the ISO in seconds (Cranelift for x86-64/ARM64, our
own `rc_emit_native::arm32` for the Vita, our WebAssembly emitter for the page), each with `LICENSES.txt`.
Around the game: widescreen (levels, the intro's forest, the main menu), smooth motion, scalers (OmniScale,
Super-xBR, MMPX, CRT-Lottes, sharp-bilinear; `platform/src/chain.rs`), fast forward, rewind (`frame.rs`), rumble
(also for blows landed, `haptics.rs`; the phone's motor when played by touch, `device_haptic.rs`), touch
controls (`platform/src/touch.rs`), the language asked once (`language.rs`), the OPTIONS page with developer
switches and INFORMATION. Packages: Windows `.exe`, Linux AppImage, macOS app, Android APK (run on a phone),
iOS IPA (not yet tried on a device), Nintendo Switch `.nro` (`tools/build-switch`; rumble and touch through
libnx, `horizon_hid.rs`; emulator only), PlayStation Vita `.vpk` (`tools/build-vita`; emulator only). The Switch
and the Vita have only smooth and sharp. CI, pages and release workflows written (not yet run on GitHub).
Open: the game's settings dialog (a property sheet, answered as cancelled), a playthrough by hand, the consoles
and Apple devices tried by hand.

```sh
cargo run -p rc-cli --release -- extract orig/Asterix.iso     # orig/asterix/cd-multi/
cargo run -p rc-cli --release -- lift orig/asterix/cd-multi   # generated/asterix/ (4 shards), then:
cargo build --release -p asterix                              # ~3 min; SDL3 from source the first time
target/release/asterix --game-dir orig/asterix/cd-multi       # --check lists missing imports
tools/audit.sh                                                # what the pre-commit hook runs
```

VS Code: `CMakeLists.txt` + `.vscode/` wrap the same cargo commands (lift, build, run, debug with gdb;
docs/DEVELOPMENT.md "VS Code").

## Facts that matter

- Input (git-ignored, in `orig/`): `Asterix.iso`, the multilingual European CD, 61 483 008 bytes, SHA-256
  `33892b34…52aacb`, archived on archive.org (item `asterix_202012`); the converter downloads it. **The input is
  always the ISO**, natively and in the browser: no unshield, no 7z, no third-party tools.
- The setup is **InstallShield 5 in its old format** (version field `0x01000004`): no `data1.hdr`, the header at
  the start of `disk1/data1.cab`, compressed data as one raw DEFLATE stream with sync flushes (no chunk lengths).
  All 38 files (the game's data `OBELIX.EPF`, 3.2 MB; MIDI music; `obelixw.exe`) are in the cabinet.
- `obelixw.exe`: 581 499 bytes, **Watcom C/C++** (linker 2.18), base `0x400000`, **with `.reloc`**, sections
  `BEGTEXT` (152 KiB code), `DGROUP` (data, the switch tables), `.idata`, `.reloc`, `.rsrc`. Register calling
  convention; functions not aligned; `cs:` on import calls and on code-segment switch tables, `es:` and far
  pointers (`les`) in the runtime; segment registers saved and reloaded with their own values; switches as
  `mov reg,[idx*4+table]; jmp reg`. Code shared with the DOS version
  (`int 21h`, `int 31h`, BIOS) is in the binary but not run on Windows.
- Imports: kernel32, user32, gdi32, advapi32 (registry), winmm (joystick, MCI for MIDI music), comctl32
  (`PropertySheetA`, a settings dialog), `DirectDrawCreate` (2D), DirectSound by ordinal. No Direct3D.
- The CD check looks for `obelix.bmp` (65 080 bytes) at the root of a CD drive: the manifest's `cd_dirs` copies it
  to `cd/`, the runtime's virtual drive `D:`. The language comes from `win.ini`'s `[intl] sLanguage`
  (`--language`/`RC_LANGUAGE` or the system locale), then the game's own flag screen.

## Conventions (same as the sister projects)

- **Rust only** for our sources: no C/C++/assembly; SDL3 is the one C dependency, built by the `sdl3` crate
  (`build-from-source-static`, the shell's default). `tools/audit.sh` refuses C sources and game files.
- Shared recompiler code stays general; compiler- or game-specific behaviour is opt-in (manifest hints such as
  `unaligned_functions`, `flat_segments`) or lives in `games/asterix/`.
- Never commit, upload or paste game files, generated code, disassembly or decompiled code. Addresses and
  behaviour described in our own words are fine.
- Every source file starts with `SPDX-License-Identifier: MIT`; no absolute home paths.
- Docs, code and comments in English (the maintainer writes in German).
- Commits in logical steps; author **and** committer `TerminShock <357108427+TerminShock@users.noreply.github.com>`
  (as in the initial commit). Never the local git identity. Messages describe the change only: no AI tools, models
  or attribution trailers (`tools/hooks/commit-msg` enforces it).
- No personal data anywhere in the repository.
- Keep the docs current: tick `docs/PLAN.md`, findings to `docs/RESEARCH.md` (unknowns **(open)**), decisions to
  the decision log, new builds to `docs/TARGETS.md` and the manifest first.
