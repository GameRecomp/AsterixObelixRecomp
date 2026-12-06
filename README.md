# AsterixObelixRecomp

<p align="center"><img src="tools/icons/asterix.svg" width="128" height="128" alt=""></p>

**Play *Astérix & Obélix* (Infogrames, 1999) natively on today's systems**, rebuilt from your own copy of the
CD. The game's code is translated ahead of time ("static recompilation") into Rust and runs on a small
replacement for the parts of Windows and DirectX it uses, with SDL3 for the window, input and sound: no
emulator, no Wine.

It is the seventh project on the toolchain of [TechnoMageRecomp](https://github.com/GameRecomp/TechnoMageRecomp)
and its sister projects at [GameRecomp](https://github.com/GameRecomp).

> Unofficial fan project. Not affiliated with Infogrames, Atari, East Point Software or the rights holders of
> Astérix. This repository contains **no game code and no game data**.

## Supported release

| Game | Medium |
|------|--------|
| Astérix & Obélix (Windows) | the multilingual European CD (`Asterix.iso`, 1999), pinned by its checksum ([docs/TARGETS.md](docs/TARGETS.md)) |

## State

**In development, not playable yet.** The CD image is read by the project's own code, the game's code is found
and recompiled to Rust, and the program builds; the next step is the replacement of the remaining Windows
functions so the game starts. See [docs/PLAN.md](docs/PLAN.md).

## Improvements over the original

The game logic is the original's; around it the program adds options of its own:

- **OPTIONS in the pause menu** (Esc in a level), in the game's font and language: the music's and the sound
  effects' volume, full screen, the picture smooth, sharp or by **OmniScale** (the pixel art redrawn at
  exactly the window's size, its edges smooth: a shader on the GPU, Vulkan, Metal, OpenGL or WebGL2, and the
  same algorithm on the CPU where there is none), the frame rate's limit, the frame rate shown in the top
  right corner, and the game's difficulty (easy, medium, hard; otherwise only in its Windows settings
  dialog). They are kept in `AsterixObelixRecomp.cfg` in the user directory, the difficulty in the game's
  registry.
- **Widescreen**: in a level the view 16:9, 21:9 or as wide as the window, the level going on beside the original
  picture (which stays as it was, the status bar in it); menus keep their proportions. Off by default.
- **Any window size**, the picture scaled with its proportions kept; F11 or Alt+Enter for full screen.
- **Gamepads** as the game's joystick (South jumps, East punches, West runs).
- **The music** played by a SoundFont's instruments (as Windows' General MIDI synthesizer played it).

## For developers

How it works: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md). How to build it: [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).
Rules for contributions: [CONTRIBUTING.md](CONTRIBUTING.md).

## License

[MIT](LICENSE) applies to the code in this repository. OmniScale is ported from SameBoy (Expat licence,
[LICENSES/OmniScale.txt](LICENSES/OmniScale.txt)); the music's SoundFont is cut from GeneralUser GS
([LICENSES/GeneralUser-GS.txt](LICENSES/GeneralUser-GS.txt)). The game is the property of its rights holders.
