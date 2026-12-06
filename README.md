# AsterixObelixRecomp

<p align="center"><img src="tools/icons/asterix.svg" width="128" height="128" alt=""></p>

**Play *Astérix & Obélix* (Infogrames, 2001) natively on Windows, Linux, macOS, Android and the Nintendo Switch
(homebrew), or right in your browser.** The game is abandonware and archived on [archive.org](https://archive.org/details/asterix_202012); the
converter downloads its multilingual CD from there (or takes your own copy) and builds the game from it, on your
machine.

**→ [Open the converter in your browser](https://gamerecomp.github.io/AsterixObelixRecomp/)**: it builds the game
for your system, or lets you play it right there.

The game's code is translated ahead of time ("static recompilation") into Rust and runs on a small replacement
for the parts of Windows and DirectX it uses, with SDL3 for the window, input and sound: no emulator, no Wine.

It is the seventh project on the toolchain of [TechnoMageRecomp](https://github.com/GameRecomp/TechnoMageRecomp)
and its sister projects at [GameRecomp](https://github.com/GameRecomp).

> Unofficial fan project. Not affiliated with Infogrames, Atari, East Point Software or the rights holders of
> Astérix. This repository contains **no game code and no game data**.

## Supported release

| Game | Medium |
|------|--------|
| Astérix & Obélix (Windows) | the multilingual European CD of the 2001 re-release (`Asterix.iso`), pinned by its checksum ([docs/TARGETS.md](docs/TARGETS.md)) |

## State

**Playable, in development.** The game starts, its menus, levels, sound effects and music work, and levels are
played through (by scripted input so far); a playthrough by hand and the window, the sound and a gamepad tried
by hand are open. Windows, Linux, macOS and Android packages and the browser are made by the converter (the
Android app built and checked, not yet run on a device); iOS is prepared (its shell compiles) but not yet
built or tried; the Nintendo Switch package is built and plays the first level, but has not yet run on a
console. The PlayStation Vita package (homebrew `.vpk`), with the game's code from our own 32-bit ARM code
generator, is made by the converter and plays the first level, but has not yet run on a console. See
[docs/PLAN.md](docs/PLAN.md).

## Keys

| Key | In the game |
|-----|-------------|
| Arrows | move |
| C, V, B | run, jump, punch |
| Enter | choose (menus) |
| Esc | the pause menu (CONTINUE, OPTIONS, EXIT) |
| Tab (held) | fast forward |
| Backspace (held) | rewind (with the setting on) |
| F1 | the game's own debug menu in a level (with the developer setting on) |
| F11, Alt+Enter | full screen |

A gamepad: the stick or the directional buttons move, South jumps, East punches, West runs, Start opens the
pause menu in a level and is Enter elsewhere (it skips the intro's screens, starts from the main menu); the right trigger fast forwards, the left trigger rewinds. On a touch screen the controls appear on the picture.

**On a Nintendo Switch** that runs homebrew: convert the game for `switch` (the page's "Nintendo Switch", or
`recomp convert --system switch`), copy `Asterix-switch.nro` to `/switch/` on the SD card and start it from
the homebrew menu (best opened over a game, holding R, which gives it the console's full memory). The game's
code and files are inside the `.nro`; settings and saves go to `/switch/AsterixObelixRecomp/`. The stick or
the d-pad moves, A jumps, B punches, X runs, + opens the pause menu in a level (and skips the intro's screens
elsewhere), ZR held fast forwards, ZL rewinds; the Joy-Cons and a Pro Controller rumble, and in handheld mode
the touch screen has the on-screen controls; the picture is sharp or smooth (none of the pixel art scalers on the Switch).

**On a PlayStation Vita** that runs homebrew (HENkaku or Enso): copy the `.vpk` to the memory card and install
it with VitaShell; the game's code and files are inside it. Settings and saves go to
`ux0:data/AsterixObelixRecomp/`. The d-pad or the stick moves, Cross jumps, Circle punches (and chooses in
menus), Square runs, Start opens the pause menu; the picture is sharp, every pixel a square (none of the
pixel art scalers on the Vita).

## Improvements over the original

The game logic is the original's; around it the program adds options of its own:

- **OPTIONS in the pause menu** (Esc in a level), in the game's font and language: the music's and the sound
  effects' volume, full screen, the picture by **OmniScale** (the default: the pixel art redrawn at exactly
  the window's size, its edges smooth: a shader on the GPU, Vulkan, Metal, OpenGL or WebGL2, and the same
  algorithm on the CPU where there is none), by **Super-xBR** (Hyllian's: the pixel art doubled, twice for a
  large window, its edges smooth, then enlarged smoothly; on the GPU as OmniScale, on the CPU doubled once),
  by **MMPX** (McGuire's and Gagiu's: the pixel art doubled in its own colours, its lines and shapes kept,
  twice for a large window, then enlarged smoothly; GPU and CPU alike), as a **CRT** monitor (Timothy
  Lottes' shader: scanlines, a shadow mask, a slightly curved screen; only where the shaders run, else
  OmniScale),
  smooth, or sharp (the Switch's and the Vita's default: every pixel an even square at any size, enlarged by
  whole pixels and then smoothly, sharp-bilinear), the frame rate's limit, the frame rate shown in the top
  right corner, and the game's difficulty (easy, medium, hard; otherwise only in its Windows settings
  dialog). They are kept in `AsterixObelixRecomp.cfg` in the user directory, the difficulty in the game's
  registry.
- **Widescreen**: in a level the view 16:9, 21:9 or as wide as the window, the level going on beside the original
  picture (which stays as it was; near a level's ends, where the view cannot reach as far on one side, the
  status bar and the background keep to the view's middle); menus keep their proportions. As wide as the window by default (off on the
  OPTIONS page for the original's 320 × 200).
- **Smooth motion**: scrolling and figures drawn between the game's logic steps, at the display's refresh
  (vsync), where the original advanced them unevenly. On by default.
- **Any window size**, the picture scaled with its proportions kept; F11 or Alt+Enter for full screen.
- **Gamepads** as the game's joystick (South jumps, East punches, West runs), with **rumble** when the player
  is hit or loses a life, and lightly when a punch lands or an enemy is beaten; played by touch, the phone
  vibrates instead.
- **Touch controls** on the picture (a pad, jump, punch, run, OK, the menu; rewind and fast forward): shown
  once the screen is touched (`touch = auto`), or always, or never.
- **Fast forward** (four times as fast) while Tab or the right trigger is held, and **rewind** (off by
  default) while Backspace or the left trigger is held: back frame by frame through some minutes of the
  level.
- **The developer's tools** (off by default): on the OPTIONS page, in the game's six languages, the level to
  go to, the lives and the switches of the game's own debug menu (invincibility, moving with Tab, collision
  boxes, enemy types, the bonus level each time), which the original hides behind a code at its logos and F1. An INFORMATION page tells the program's
  version, commit, build time, system and code.
- **The music** played by a SoundFont's instruments (as Windows' General MIDI synthesizer played it).
- **Packages**: Windows as one program, Linux as an AppImage (with its desktop entry and AppStream
  metadata in the game's six languages), macOS as an app with its icon, Android as an app (the whole screen,
  touch controls, gamepads, the back button for the pause menu), iOS as an app (unsigned, for sideloading),
  the Nintendo Switch as a homebrew program (`.nro`), the PlayStation Vita as a homebrew package (`.vpk`,
  the game's code from our own 32-bit ARM code generator); and the browser.

## For developers

How it works: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md). How to build it: [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).
Rules for contributions: [CONTRIBUTING.md](CONTRIBUTING.md).

## License

[MIT](LICENSE) applies to the code in this repository. OmniScale is ported from SameBoy (Expat licence,
[LICENSES/OmniScale.txt](LICENSES/OmniScale.txt)), Super-xBR from Hyllian's shaders in libretro's
slang-shaders (MIT licence, [LICENSES/Super-xBR.txt](LICENSES/Super-xBR.txt)), MMPX from its paper's supplement
(MIT licence, [LICENSES/MMPX.txt](LICENSES/MMPX.txt)), CRT-Lottes from libretro's slang-shaders (public domain,
[LICENSES/CRT-Lottes.txt](LICENSES/CRT-Lottes.txt)); the music's SoundFont is cut from GeneralUser GS
([LICENSES/GeneralUser-GS.txt](LICENSES/GeneralUser-GS.txt)); the Switch program holds devkitPro's system libraries
and SDL3's Switch backend ([LICENSES/Switch.txt](LICENSES/Switch.txt)), the Vita program VitaSDK's libraries and SDL3
([LICENSES/Vita.txt](LICENSES/Vita.txt)); each package carries them in `LICENSES.txt`
beside the game's files (the converter writes it), the Switch's and the Vita's their system libraries' too. The game is the
property of its rights holders.
