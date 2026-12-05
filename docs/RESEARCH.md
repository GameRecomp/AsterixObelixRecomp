# Research

Findings about the medium and the game, in our own words. Unknowns are marked **(open)**.

## The CD

- Cooked ISO 9660 with Joliet, volume `Asterix`, 29 869 sectors, mastered 1999-10-13.
- `autorun.inf` starts `Launcher.exe`, which reads `?-Launch.cfg` for the language picked (D, E, F, G, H, I, N,
  S, W). The config names the installer (`{CDPATH}disk1\setup.exe`), the game (`{ISPATH}obelixw.exe`), the
  registry keys `software\infogrames\asterix_&_obelix\…` (installation path, version, title) and DirectX 6.1.
- `disk1/` is an InstallShield 5 setup: `SETUP.EXE`, `setup.ins`, `_sys1.cab`, `_user1.cab`, `data1.cab`
  (3 690 614 bytes), `lang.dat` and one `_setup.dll` per language in `setupdir/`.

## The old InstallShield 5 cabinet

- `data1.cab` has no `data1.hdr` beside it; the version field is `0x01000004`, which decodes as major version 0
  (unshield handles it with `-O`).
- Layout: the common header (signature `ISc(`, version, the cabinet descriptor's offset `0x200` and size
  `0xa55`), then the cabinet descriptor; its file table lies at descriptor + `0xa2d` and is `0x8a8` bytes long, so
  the header region ends at `0x14d5`, just before the first file's data (`0x14fd`). Descriptors as in version 5
  (`0x3a` bytes; name, directory, flags, sizes, data offset); one directory, 38 files, all compressed (flag 4).
- The volume header's fields (first file 0, last file 37, no offsets of files spanning volumes) fit version 5's.
- Compressed data is **one raw DEFLATE stream** with sync flushes (`00 00 FF FF`) where newer cabinets start a
  length-prefixed chunk, and without a final block. Inflating it as one stream gives exactly the expanded size;
  `rc-media` checks the size (there are no MD5s in this format).

## obelixw.exe

- PE32 GUI, linked 1999-10-12 by the Watcom linker 2.18 (Watcom C/C++ 11; the runtime's copyright string names
  WATCOM 1988–1995). Entry `0x421e62`. Sections `BEGTEXT` (code, `0x401000`, 155 136 bytes), `DGROUP` (data),
  `.bss`, `.idata`, `.reloc` (8 198 fixups in code), `.rsrc`.
- Watcom's code generation as discovery meets it:
  - Switches: the target is loaded into a register first, `mov reg,[idx*4+table]` then `jmp reg`, with the table
    in `DGROUP`; also a byte offset, `and eax,0xc; mov eax,[eax+table]; jmp eax`; some runtime routines use
    `jmp cs:[eax*4+table]` with the table in the code.
  - Import calls carry a `cs:` override: `call dword ptr cs:[__imp_X]`; the runtime's string routines use `es:`.
  - The runtime handles segment registers as if they mattered: its heap does `push ds; mov ds,edx … pop ds`, a
    routine saves and restores `fs` and `gs` around a call, and `printf` keeps its arguments as far pointers
    (`les edx,[ecx-8]`). Every value loaded is the selector the register already holds.
  - Functions follow one another without alignment, some after zero fill; the code section starts with
    `cc eb fd 90 90 90 90` and zero fill up to the first function at `0x401010`.
  - Register calling convention (arguments in `eax`, `edx`, `ebx`, `ecx`): irrelevant to the lifter, which keeps
    the whole register state.
- The binary contains code shared with the DOS version (`int 0x10`, `0x16`, `0x21`, `0x31`; port I/O such as
  `in al,0x61` / `out 0x61,al` for the PC speaker): DPMI and BIOS calls. `WinMain` (`0x40119f`, called by the
  runtime through a pointer) statically reaches some of it. The strings name "VERSION DOS ET WINDOWS 95". Whether any of it is reachable on Windows: **(open)**.
- Imports (109 called): kernel32 (two import descriptors, `KERNEL32.dll` and `KERNEL32.DLL`), user32 (also
  twice), gdi32, advapi32 (`RegCreateKeyExA`, `RegOpenKeyA`, `RegQueryValueExA`, `RegSetValueExA`), winmm
  (`joyGetDevCapsA`, `joyGetPos`, `joySetCapture`, `joyReleaseCapture`, `mciSendStringA`,
  `mciGetErrorStringA`), comctl32 (`PropertySheetA`), ddraw (`DirectDrawCreate`), dsound (ordinal 1,
  `DirectSoundCreate`).
- Strings: "Please insert CD in your CD Rom player" in five languages, `C:\asterix.CD\OBELIX.CFG`,
  `obelix.epf`, `Software\Infogrames\Asterix & Obelix`, "Fatal: Cannot initialse Direct Draw".
- How the game picks its language (registry, `GetUserDefaultLCID`, the launcher?) **(open)**.
- The display mode (probably 640×480 with an 8-bit palette) **(open)**.

## Data

- `OBELIX.EPF` (3.2 MB): the game's data in one archive. Format **(open)**; not needed by the recompilation.
- Music: 23 standard MIDI files, played through MCI (`mciSendStringA`). Plan: a SoundFont synthesizer as in
  WarioLand3Recomp (`rustysynth`).
