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
- Code discovery's leftovers (M2): 0.18 % of `BEGTEXT` (282 bytes in 30 runs) stays unclassified, all of it
  unreferenced (no relocated pointer, no branch from known code): Watcom's string routines that jump into the
  middle of an instruction (`66 a9 89 cf`, `test ax,imm` whose immediate is `mov edi,ecx` for the jump), DOS
  fragments (VGA palette writes with `rep outsb`), and the code section's start marker (`int3; jmp $`, which
  the runtime only takes the address of). The four indirect jumps discovery does not resolve (a table indexed
  by a global without a bound check, a table load with an `and` before the jump, and two tables of tables)
  reach 157 targets, each a relocated pointer and so an entry of the lifted code.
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
## How the game starts (seen in the recompiled game)

- `WinMain` (`0x40119f`) is called by the runtime through a pointer. It asks `FindWindowA` for another
  instance, reads the frame, caption and menu sizes (`GetSystemMetrics`) and the desktop's colours
  (`GetDeviceCaps`: `1 << (PLANES * BITSPIXEL)`, which a 32-bit desktop wraps to 1), registers its class and
  creates a 320×200 window with a menu (two pop-ups), a status bar with five 16×16 icons, and resizes it to the
  picture (640×400) plus the frame, caption, menu and status bar.
- **The CD check**: `GetLogicalDriveStringsA`, then for every drive of type `DRIVE_CDROM` it opens `obelix.bmp`
  at the drive's root and compares the file's size with 65 080 (the CD's `Obelix.bmp`). Without one it shows
  "Please insert CD" (in the language below) and ends.
- **The language**: `GetProfileStringA("intl", "sLanguage")` (`win.ini`), the first two letters compared with
  `en`, `fr`, `de`, `es`, `it`, `pt` …; English when it matches none. `GetUserDefaultLCID & 0x3ff` is read too.
  The game then shows a language screen of six flags (French, English, German, Spanish, Brazilian Portuguese,
  Italian) with Dogmatix as the pointer.
- **The registry**: `HKEY_CURRENT_USER\Software\Infogrames\Asterix & Obelix`, values `plr1left`, `plr1right`,
  `plr1up`, `plr1down`, `plr1run`, `plr1jump`, `plr1punch` (and `plr2…`), `Sound`, `Difficulty`, `WhosWho`,
  `JB11`–`JB14`, `JB21`–`JB24` (the joystick buttons of the two players). Opened with `RegOpenKeyA` (not found
  on a first start), created with `RegCreateKeyExA`.
- **The controls**: player 1's keys are scan codes at `0x43443e` (each with a bit mask): the arrow keys, C to
  run, V to jump, B to punch (checked in the game: V jumps, B punches). They are written to the registry only
  from the settings. The joystick (joystick 1, asked with `joyGetDevCapsA` every frame) moves with its
  stick; button 1 jumps, button 2 punches, button 3 runs.
- **The settings** (`PropertySheetA`, from the window's menu): pages Display ("Select screen size"), Players,
  Sound (sound effects, music), Configure Keys, Configure Buttons ("This game only supports joysticks with four
  or more buttons"). A dialog resource (`DialogBoxParamA`, from the menu too) is probably the About box.
- **DirectDraw**: `DirectDrawCreate`, `SetCooperativeLevel(DDSCL_NORMAL)`, a primary surface with a clipper on
  the window, an offscreen surface in the primary's pixel format; each frame `Lock`, the picture written,
  `Unlock`, `Blt` to the primary at the window's client rectangle. No display mode is set, no `Flip`.
- **Timing**: the main loop takes `GetTickCount` twice per frame and runs its logic in steps of 14 ms (the
  elapsed time divided by 14), about 71 steps a second; it draws as fast as it can.
- **Sound**: `DirectSoundCreate` (ordinal 1), `SetCooperativeLevel(DSSCL_NORMAL)`, 15 secondary buffers.
- **Music**: MCI strings `open sequencer!"<dir>\<piece>.mid" alias <n> wait`, `play <n> from 0 notify`,
  `stop <n>`, `close <n>`; the first piece is `intro1.mid`, from the install's folder.

## Data

- `OBELIX.EPF` (3.2 MB): the game's data in one archive. Format **(open)**; not needed by the recompilation.
- Music: 23 standard MIDI files, played through MCI (`mciSendStringA`). Plan: a SoundFont synthesizer as in
  WarioLand3Recomp (`rustysynth`).

## The pause menu and the font

- **The pause menu** (`0x40eafb`) runs when the Esc key's state (`0x42ab97`, the key-state byte of scan code 1
  in the table at `0x42ab96`) is set during a level: it pauses the music (`0x408bfa`), then each frame reads
  the controls (`0x40ee89` into the word at `0x431f28`), draws the level behind (`0x40d136`), its two entries
  in the game's language and the frame (`0x40906a`). The entries are padded texts by language
  (`0x431c98`: CONTINUE, `0x431cb0`: EXIT; French, English, German, Spanish, Portuguese, Italian, the order of
  the language index at `0x4351a3`), drawn by `0x40ec3a` (`eax` x, `edx` y, `esi` the text; 320×200
  coordinates) at (128, 100) and (144, 110); the chosen one wobbles by an offset from the table at
  `0x431c58` by the frame counter (`0x42ab7e`). A button (0x70) ends it: CONTINUE resumes the music
  (`0x408bdb`), EXIT sets the level's end (`0x4330ac`, `0x433160`, `0x443a10`, `0x443a14`).
- **The difficulty**: the dword at `0x4351a7`, 0 easy, 1 medium (the executable's initial value), 2 hard. Read
  at the start from the registry value `Difficulty` (`RegQueryValueExA` into `0x44583c`, copied only when the
  query succeeds, as every value of the key is: a missing value keeps its default). Read while playing (a
  speed of 0x22000, 0x23000, 0x25000 by difficulty; `difficulty + 3` stored per object), so a change takes
  effect without a restart.
- **The controls' bits**: left 1, right 2, up 4, down 8, run 0x10, jump 0x20, punch 0x40 (Enter and Space set
  0x40 too); player 1's keys are (scan code, bit) pairs at `0x43443e`, the joystick's bits are OR-ed in.
- **The font**: proportional (each glyph sets the advance at `0x42be50`), capitals, digits and some
  punctuation as in ASCII; the accented capitals on other codes: `"` À, `#` Ä, `$` Â, `%` Ö, `&` Ü, `(` ¡,
  `)` Á, `*` Í, `/` Ñ, `;` É, `<` Ó, `=` Ç, `>` Ú, `@` ¿, `a` Ã, `b` Ç, `c` È, `d` Ù (from the glyphs drawn and
  the game's own texts: "OB;LIX", "M>SICA", "NaO", "PId"); no Õ. Codes from `[` on hold pieces of the
  interface (an arrow, PAUSE, the energy bar, the heads).