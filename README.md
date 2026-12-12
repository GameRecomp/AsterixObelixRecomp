# AsterixObelixRecomp

<p align="center"><img src="tools/icons/asterix.svg" width="128" height="128" alt=""></p>

<p align="center"><b><i>Astérix &amp; Obélix</i> (Infogrames, 2001), rebuilt as a native program:<br>
widescreen, smooth, sharp at any size, its music played by real instruments.</b></p>

<p align="center"><b>→ <a href="https://gamerecomp.github.io/AsterixObelixRecomp/">Open the converter in your browser</a> ←</b><br>
It downloads the game's CD from <a href="https://archive.org/details/asterix_202012">archive.org</a> (abandonware) or
takes your own copy, and builds the game for Windows, macOS, Linux, Android, iOS, the Nintendo Switch or the
PlayStation Vita (homebrew), or plays it right there.</p>

> Unofficial fan project, not affiliated with or endorsed by Infogrames, Atari, East Point Software or the
> rights holders of Astérix. This repository contains **no game code and no game data**.

## What it is

AsterixObelixRecomp is not an emulator, and no Wine. The game's own code (the Windows version of 2001) is
translated ahead of time ("static recompilation") into native code and runs on a small replacement for the
parts of Windows and DirectX it uses, written in Rust, with SDL3 for the window, input and sound. The game
plays as the original; around it comes what the original could not do:

- **Widescreen**: in a level the view as wide as your window (or 16:9, 21:9), the level going on beside the
  original 320 × 200 picture; the intro's forest and the main menu too. Menus keep their proportions.
- **Smooth**: scrolling and figures drawn between the game's steps, at your display's refresh.
- **Sharp at any size**: the pixel art redrawn at your screen's resolution by **OmniScale** (the default),
  **Super-xBR** or **MMPX**, as a **CRT** monitor, or as even square pixels.
- **Music by instruments**: the game's MIDI music played by a SoundFont's instruments (one comes built in), as
  Windows' synthesizer played it.
- **Comfort**: an OPTIONS page in the game's pause menu, in its font and its six languages; fast forward and
  rewind; gamepads with rumble; touch controls (and the phone's vibration); the language asked once and kept.

Every one of these is a setting. Switched off, you get the original's picture and timing.

## Getting started

**You need** the multilingual European CD of the 2001 re-release, `Asterix.iso` (61 483 008 bytes, SHA-256
`33892b34…52aacb`). The converter downloads it from archive.org, or takes your own copy; it is checked by its
checksum and never leaves your machine.

**In the browser** (easiest): open the [converter page](https://gamerecomp.github.io/AsterixObelixRecomp/), click the
CD (or choose your own `Asterix.iso`), then

- **play in the browser**: the game is converted and kept in your browser, the download too, ready for the
  next time (it needs WebAssembly stack switching, JSPI: a current Firefox, Chrome or Edge); or
- **build for your system**: Windows (`.exe`, x86-64 or ARM64), macOS (an app, Apple silicon and Intel),
  Linux (AppImage, x86-64 or ARM64), Android (APK), iOS (IPA, to sideload), the Nintendo Switch (homebrew
  `.nro`) or the PlayStation Vita (homebrew `.vpk`, **experimental**).

**On your machine**: download the converter for your system from the
[releases](https://github.com/GameRecomp/AsterixObelixRecomp/releases), unpack it and run

```sh
recomp convert --system linux Asterix.iso
recomp convert --system linux --download asterix --language multi    # or fetch the CD from archive.org first
```

(or `windows`, `windows-arm64`, `macos`, `linux-arm64`, `android`, `ios`, `switch`, `vita`). A Linux AppImage
starts as it is, or with `--appimage-extract-and-run` where FUSE is missing. Before it downloads, `recomp` shows
the notice on the game's copyright, to accept with `yes`.

**On a Nintendo Switch** that runs homebrew: copy `Asterix-switch.nro` to `/switch/` on the SD card and start
it from the homebrew menu (best opened over a game, holding R, which gives it the console's full memory). The
game's code and files are inside the `.nro`.

**On a PlayStation Vita** (experimental: its code comes from our own 32-bit ARM code generator, and it has
not yet run on a console) that runs homebrew (HENkaku or Enso): copy `Asterix-vita.vpk` to the memory card and
install it with VitaShell; the game's code and files are inside it.

**On macOS** the app is not notarized: the first time, open it with right-click → Open (or run
`xattr -cr Asterix.app` once). **On iOS** the IPA is unsigned: install it with a sideloading tool such as
AltStore or Sideloadly, which signs it for your device.

At the first start the game asks for its language with six flags; the choice is kept (and can be changed on the
OPTIONS page).

## Controls

| | Keyboard | Gamepad | Touch screen |
|---|---|---|---|
| Move | arrow keys | d-pad or left stick | on-screen pad |
| Jump / punch / run | V / B / C | south / east / west button | on-screen buttons |
| Choose in menus | Enter | Start (outside a level) | OK |
| Pause menu (CONTINUE, OPTIONS, EXIT) | Esc | Start (in a level) | menu button; Android: back |
| Fast forward | Tab (held) | right trigger (held) | button (held) |
| Rewind (when on) | Backspace (held) | left trigger (held) | button (held) |
| Full screen | F11 or Alt+Enter | | always on phones and consoles |

**Nintendo Switch**: the d-pad or the stick moves, A jumps, B punches, X runs, + is Start, ZR fast forwards, ZL
rewinds; the Joy-Cons and a Pro Controller rumble, and in handheld mode the touch screen has the on-screen
controls. **PlayStation Vita**: Cross jumps, Circle punches (and chooses in menus), Square runs, Start opens the
pause menu.

## Settings

**Esc** (or Start) in a level opens the pause menu; its **OPTIONS** page changes the settings at once and keeps
them. Everything is also in `AsterixObelixRecomp.cfg`, written with explanations on the first start, in your
user directory:

| System | User directory |
|---|---|
| Windows | `%APPDATA%\asterixobelixrecomp\` |
| macOS | `~/Library/Application Support/asterixobelixrecomp/` |
| Linux | `~/.local/share/asterixobelixrecomp/` |
| Android, iOS | the app's own storage |
| Nintendo Switch | `sdmc:/switch/AsterixObelixRecomp/` on the SD card (also `log.txt`) |
| PlayStation Vita | `ux0:data/AsterixObelixRecomp/` (also `log.txt`) |
| Browser | the browser's storage for the page |

| Setting (OPTIONS) | What it does | Default |
|---|---|---|
| `language` (LANGUAGE) | `en`, `fr`, `de`, `es`, `it`, `pt`; `ask`: the flags at the next start | chosen at the first start |
| `scale` (PICTURE) | `omniscale`, `superxbr`, `mmpx`, `crt`, `smooth`, `sharp` (even square pixels); the Switch and the Vita: `smooth`, `sharp` | `omniscale` (Switch, Vita: `sharp`) |
| `widescreen` (WIDESCREEN) | `window`: as wide as the window; `16:9`, `21:9`; `off`: the original's 320 × 200 | `window` |
| `interpolate` (SMOOTH MOTION) | scrolling and figures drawn between the game's steps | on |
| `fps` (FRAMES A SECOND) | `vsync` (the display's refresh), `30`, `60`, `90`, `120`, `0` (no limit) | `vsync` |
| `show_fps` (SHOW FRAME RATE) | the frame rate in the top right corner, in the game's font | off |
| `music_volume`, `effects_volume` (MUSIC, SOUND EFFECTS) | 0 to 100 | `100` |
| `fullscreen` (FULL SCREEN) | start in full screen | off |
| `fast_forward` (FAST FORWARD) | four times as fast while held | on |
| `rewind` (REWIND) | back frame by frame while held, through some minutes of the level | off |
| `rumble` (RUMBLE) | when a punch lands, an enemy is beaten, the player is hit or loses a life: the gamepad's motors, or the phone's when played by touch | on |
| `touch` (TOUCH CONTROLS) | `auto` (once the screen is touched; hidden again by the mouse, a key or a gamepad), `on`, `off` | `auto` |
| `developer` (DEVELOPER) | the developer's entries on the OPTIONS page: the level to go to, the lives, invincibility and the game's own debug switches (moving with Tab, collision boxes, enemy types, the bonus level each time) | off |
| (DIFFICULTY) | easy, medium, hard: the game's own, kept in its registry (`registry.txt`) | medium |

The OPTIONS page's INFORMATION tells the program's version, commit, build time and system.

## Progress

The game keeps no save: after each level it shows a **password** of four faces, which the title menu's
PASSWORD takes to start from that level. The program keeps nothing but its settings and the game's registry
(`registry.txt`, the difficulty and the game's own options) in the user directory.

## Known limitations

- Checked in long scripted runs and played by hand in parts; not yet played from start to end on every
  system. The Windows package and browsers other than Firefox have had the least testing.
- Played on an Android phone and a Nintendo Switch; the PlayStation Vita only in an emulator so far
  (experimental); macOS and iOS not on devices (the macOS app is not notarized, the iOS app needs a
  sideloading tool).
- Android: after the app was in the background the picture can stay black; restarting the app brings it back.
- The game's own settings dialog (a Windows property sheet) is answered as cancelled: its options are on the
  OPTIONS page or in the game's menus.
- The shaders have been compared on Vulkan, OpenGL and WebGL2, not yet on Metal or on many real GPUs.

Found a problem? [Open an issue](https://github.com/GameRecomp/AsterixObelixRecomp/issues). Please never attach the
game's files or recordings of it.

## For developers

How it works and how to build and test it: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) and
[docs/DEVELOPMENT.md](docs/DEVELOPMENT.md). The plan and decisions: [docs/PLAN.md](docs/PLAN.md); what was found
about the game: [docs/RESEARCH.md](docs/RESEARCH.md); the supported release: [docs/TARGETS.md](docs/TARGETS.md).
Rules for contributions: [CONTRIBUTING.md](CONTRIBUTING.md). It is the seventh project on the toolchain of
[TechnoMageRecomp](https://github.com/GameRecomp/TechnoMageRecomp) and its sister projects at
[GameRecomp](https://github.com/GameRecomp), and like them written entirely in Rust: the converter makes native
code with Cranelift (x86-64, ARM64), its own 32-bit ARM code generator (the Vita) and its own WebAssembly
emitter (the browser).

## Credits and licences

[MIT](LICENSE) applies to the code in this repository. *Astérix & Obélix* is the property of its rights
holders.

- **OmniScale**, ported from [SameBoy](https://github.com/LIJI32/SameBoy): Copyright (c) 2015-2026 Lior
  Halphon, Expat (MIT) licence ([LICENSES/OmniScale.txt](LICENSES/OmniScale.txt)).
- **Super-xBR** by Hyllian, from libretro's slang-shaders: Copyright (c) 2015 Hyllian, MIT
  ([LICENSES/Super-xBR.txt](LICENSES/Super-xBR.txt)).
- **MMPX** by Morgan McGuire and Mara Gagiu, from its paper's supplement: Copyright 2020, MIT
  ([LICENSES/MMPX.txt](LICENSES/MMPX.txt)).
- **CRT-Lottes** by Timothy Lottes, from libretro's slang-shaders: public domain
  ([LICENSES/CRT-Lottes.txt](LICENSES/CRT-Lottes.txt)).
- **[GeneralUser GS](https://www.schristiancollins.com)** v2.0.3 by S. Christian Collins, the instruments: its
  licence allows using and changing it in software ([LICENSES/GeneralUser-GS.txt](LICENSES/GeneralUser-GS.txt));
  cut down to the instruments the game's music plays, played by [RustySynth](https://github.com/sinshu/rustysynth).
- The Switch program holds devkitPro's system libraries and SDL3's Switch backend
  ([LICENSES/Switch.txt](LICENSES/Switch.txt)), the Vita program VitaSDK's libraries and SDL3
  ([LICENSES/Vita.txt](LICENSES/Vita.txt)).
- **SDL3** and the Rust crates the program is made of, RustySynth among them
  ([LICENSES/rustysynth.txt](LICENSES/rustysynth.txt), whose crate carries none): every package carries
  `LICENSES.txt` beside the game's files with all these licences (the converter writes it; it collects the
  crates' licences when it is built).
