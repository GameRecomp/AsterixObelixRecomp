# Targets

The release this project supports, pinned by hash. The manifest (`games/asterix/game.toml`) is the machine source;
this page is the overview. The CD is archived on archive.org; the converter downloads it from the fixed URL below
or takes the user's own copy of the same image.

## Media

| Variant | Release | archive.org item | File | Size | SHA-256 |
|---------|---------|------------------|------|------|---------|
| `cd-multi` | Multilingual European CD, the 2001 re-release (the disc mastered 1999-10-13), volume `Asterix` | [`asterix_202012`](https://archive.org/details/asterix_202012) | `Asterix&OBELIX 2001/CD Image/Asterix.iso` (cooked ISO 9660, Joliet) | 61 483 008 | `33892b34407bb6607cf55d6f2b78c02526a870fa157799d266e25d3c9b52aacb` |

Download URL (fixed): `https://archive.org/download/asterix_202012/Asterix%26OBELIX%202001/CD%20Image/Asterix.iso`
(MD5 `568ff2d81b34f1e8e990fe05f6cc3d9e`, as archive.org lists it).

The CD holds the launcher (`Launcher.exe` with a `?-Launch.cfg` per language: D, E, F, G, H, I, N, S, W), help
files, DirectX 6.1 and the setup in `disk1/` (InstallShield 5, old cabinet format, `data1.cab`).

## Binaries

| File | Size | SHA-256 | Treatment |
|------|------|---------|-----------|
| `obelixw.exe` | 581 499 | `110429b1a7b32b24f90edd1398fb683b6caceb61da0d9603da6037d92c07ad48` | lift |
| `LOADPATS.EXE` | 49 194 | `bb9a4f0f3beb2c2294175d3bbecbcff3846fb72d880b7956245d79ff3172b899` | ignore (DOS) |

The game's data: `OBELIX.EPF` (3 242 164 bytes, SHA-256
`5c7872d3aa6c9abade14f6cada4a0f9f06c44521a919fa542be15a350587c90a`), the music as `*.MID`, and for the DOS sound
drivers `DRUM.BNK`, `MELODIC.BNK`, `HMIDRV.386`, `HMIMDRV.386`, `PATCHES.INI`.

## Systems

What the converter makes from the CD (`platforms.json` switches them on the page; docs/DEVELOPMENT.md,
"Packages"):

| System | Package | Code |
|--------|---------|------|
| `windows`, `windows-arm64` | one `.exe` | `x86_64-windows`, `arm64-windows` |
| `linux`, `linux-arm64` | AppImage | `x86_64-sysv`, `arm64-linux` |
| `macos` | app (zip) | `arm64-apple`, `x86_64-sysv` |
| `android` | APK | `arm64-linux`, `x86_64-sysv` |
| `ios` | IPA (unsigned) | `arm64-apple`, in the program |
| `switch` | homebrew `.nro` | `arm64-linux`, in the program; the game's files in its RomFS |
| `vita` | homebrew `.vpk` | `arm32-vita` (our own 32-bit ARM code generator), in the program, signed as VitaSDK does; the game's files beside it |
| `web` | stored in the browser | WebAssembly |

The code targets are rc-emit-native's: Cranelift's for x86-64 and ARM64, our own for 32-bit ARM (`arm32-vita`;
`arm32-linux` is the same code for 32-bit ARM Linux, with that runtime's 768 MiB of guest memory, used by the
tests under `qemu-arm`). The Vita's `.vpk` can also be built from source with the lifted code
(`tools/build-vita`, docs/DEVELOPMENT.md).
