# Changelog

## Unreleased

- The converter page and the browser player in the CD's six languages (English, French, German, Spanish,
  Italian, Portuguese), the browser's, English where it is none of them (`?lang=` chooses one).
- Downloading the CD from archive.org is accepted first, in a red banner on the converter page, on every visit;
  your own copy can be chosen without it.

## 1.0.0 (2026-12-06)

The first release: *Astérix & Obélix* (Infogrames, 2001; the Windows version) as a native program for
Windows, macOS, Linux, Android, iOS, the Nintendo Switch and the PlayStation Vita, and in the browser, built
from the multilingual European CD (`Asterix.iso`), which the converter downloads from archive.org or takes
from your own copy.

### The game

- The game's code (Watcom C/C++, x86) recompiled ahead of time: to Rust for a build from source, and by the
  converter to native code with Cranelift (x86-64, ARM64), with our own 32-bit ARM code generator (the Vita)
  and to WebAssembly (the browser); on a Rust replacement for the parts of Windows, DirectDraw, DirectSound and
  winmm it uses, with SDL3 for the window, input and sound.
- The CD read as it is: ISO 9660 and the InstallShield 5 cabinet of its setup, without third-party tools.
- Packages: Windows (one `.exe`, x86-64 and ARM64), macOS (an app, Apple silicon and Intel), Linux (AppImage,
  x86-64 and ARM64, with AppStream metadata in six languages), Android (APK), iOS (IPA, to sideload), the
  Nintendo Switch (homebrew `.nro`) and the PlayStation Vita (homebrew `.vpk`); the converter as a program
  (`recomp convert`) and as a page that also plays the game in the browser. Every package carries
  `LICENSES.txt`.

### Around it, every one a setting

- Widescreen: in a level as wide as the window, 16:9 or 21:9, the level going on beside the original picture;
  the intro's forest and the main menu too; the screens' borders filled with their colour.
- Smooth motion: scrolling and figures drawn between the game's steps, at the display's refresh (vsync).
- The picture by OmniScale (the default), Super-xBR, MMPX, a CRT monitor (CRT-Lottes), smooth, or sharp (even
  square pixels at any size); on the GPU (Vulkan, Metal, OpenGL, WebGL2) and the CPU.
- The MIDI music played by GeneralUser GS's instruments (RustySynth), its volume and the effects' apart.
- An OPTIONS page in the game's pause menu, in its font and six languages; the language asked once with the
  game's flags and kept; an INFORMATION page.
- Fast forward and rewind (the keys, the gamepad's triggers, the touch controls).
- Gamepads (Start: the pause menu in a level, Enter elsewhere), with rumble when a punch lands, an enemy is
  beaten, the player is hit or loses a life; touch controls, shown once the screen is touched; played by
  touch, the phone vibrates. On the Switch the Joy-Cons rumble and the touch screen works.
- The frame rate in the game's font; a frame rate limit.
- For developers: the game's debug switches on the OPTIONS page (a level to go to, lives, invincibility,
  collision boxes, enemy types, moving with Tab, the bonus level).
