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

## For developers

How it works: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md). How to build it: [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).
Rules for contributions: [CONTRIBUTING.md](CONTRIBUTING.md).

## License

[MIT](LICENSE) applies to the code in this repository. The game is the property of its rights holders.
