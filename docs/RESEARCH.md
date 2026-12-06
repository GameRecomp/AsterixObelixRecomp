# Research

Findings about the medium and the game, in our own words. Unknowns are marked **(open)**.

## The CD

- Cooked ISO 9660 with Joliet, volume `Asterix`, 29 869 sectors, mastered 1999-10-13.
- The 2001 re-release (archived as "Asterix&OBELIX 2001"), the release this project supports and dates the
  game by; its disc and program are the ones mastered and linked in October 1999.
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
  runtime through a pointer) statically reaches some of it. The strings name "VERSION DOS ET WINDOWS 95". On
  Windows the PC speaker's ports are reached once: the beeps when the debug menu's code is typed (below), which
  `games/asterix/src/developer.rs` replaces. Whether anything else is reachable on Windows: **(open)**.
- A switch indexed by negative numbers: an animation script's commands -1 to -3 (`0x420d4e`: `inc eax;
  mov eax,[eax*4+0x44368c]; jmp eax`) read the table three entries below its displacement (from `0x443684`:
  `0x420c93`, `0x420ce8`, `0x420d5b`, then `0x420d6a` twice). Analysis bounds it from the displacement
  upwards; without the manifest's `jump_tables` hint the first command a level's end ran (its score screen's
  animation, from `0x41fde3`) stopped the game.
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
- **Timing**: the game's clock (`0x40357d`, read once a frame while the frame is shown) counts 14 ms ticks
  (`0x42ab7e`, from 0 when a level starts; the milliseconds past the last at `0x4290d9`). The level's loop
  (`0x40e5f4`) runs its logic to `ticks × 3 / 2` steps (reached so far at `0x42c221`; at most 4 a frame): a step
  is 9 1/3 ms, about 107 a second, and the ticks bring one step or two in turn. After the steps it lists the
  players' sprites (`0x413e50`) and the objects' (`0x418548`) into the display lists (`0x42dffc`, `0x42f3fc`,
  `0x4307fc`, counts at `0x42dff0`–`0x42dff8`, 20-byte entries: x, y, sprite, set, depth; cleared at each step)
  and draws the scene; without a step due it shows the last picture again. Palette cycling and tile animation
  step with each drawing (so with the frame rate). The players are at `0x4330ac` and `0x433160` (as objects:
  x at +6, y at +0xc; the first field their state, -1 when not playing).
- **Smooth motion** (`games/asterix/src/smooth.rs`): each step's camera and places are kept (a patch point
  before each step), and the places and the camera blended for the game's time at its last clock reading less
  two steps are put in before the sprites are listed, the true ones back after the scene is drawn. Over a real
  time walk at 60 frames a second the drawn camera moves 1–3 pixels a frame (spread 0.58) where the game's
  moves 1–5 (spread 1.14); the game's course is the same with it on or off (a scripted run's frames after
  playing equal pixel for pixel), the browser's frames equal the native ones.
- **Sound**: `DirectSoundCreate` (ordinal 1), `SetCooperativeLevel(DSSCL_NORMAL)`, 15 secondary buffers.
  Sounds told apart by their samples (`rc_hle::dsound::mark`: their length and an FNV-1a checksum;
  `RC_TRACE=sounds` lists them as played): in the first level 1297 samples `c5dc03d2` is every punch's swing,
  1643 `37a8c9ba` a punch that lands (the star on the enemy), 2368 `90659f37` the player hit, 4096
  `f7f0ede0` an enemy beaten (its coins fly), 1792 `46e4cfac` the flag screen's choice. The rumble follows
  the blows landed by them (`haptics.rs`); whether other levels use the same samples is **(open)**.
- **Music**: MCI strings `open sequencer!"<dir>\<piece>.mid" alias <n> wait`, `play <n> from 0 notify`,
  `stop <n>`, `close <n>`; the first piece is `intro1.mid`, from the install's folder.

## Data

- `OBELIX.EPF` (3.2 MB): the game's data in one archive. Format **(open)**; not needed by the recompilation.
- Music: 23 standard MIDI files, played through MCI (`mciSendStringA`). Plan: a SoundFont synthesizer as in
  WarioLand3Recomp (`rustysynth`).

## The picture and the camera

- **The frame**: the game draws into an 8-bit buffer of its own (address at `0x42ab14`, pitch `0x42ab18`, height
  `0x42ab1c`; in a level 336 pixels wide, the 320 × 200 view at (8, 8), `0x42ab04`/`0x42ab08`: an 8-pixel border
  for clipping). `0x402bc5` (called by the frame's routine `0x40906a` through `0x402b55`) locks the 320 × 200
  offscreen surface, converts the view through the palette (`0x421ef4`, a converter for each pixel format; the
  palette at `0x448c30`, 16 bytes an entry, 6-bit red, green and blue in its first three words; `0x4459ec`, four
  bytes an entry, is another palette, read on another path of the routine) and blits it to the primary surface.
- **A level's picture** (`0x40d136`, the pause menu calls it too): palette cycling (`0x40e1a3`) and tile animation
  (`0x40e236`), both stepping their timers each time it runs; the buffer cleared; two background planes
  (`0x40d354`: rows of 8 pixels, each scrolled by `camera x × a factor >> 8` in a ring of 64 cells, a wave table
  nudged each time); the tile layers and objects (`0x40d979`, `0x40de77`, `0x40d932`, `0x40d8a6`, `0x40de28`,
  `0x40dded`, a level's extras `0x40d2bc`), all at the camera; the status bar last (`0x40d4e7`), then two
  overlays drawn at the camera when their flags are set (`0x40d836`, `0x40d7d2`).
- **The camera**: x at `0x431c04`, y at `0x431c08`, eased each step (`0x40d079`) towards a target
  (`0x431bfc`/`0x431c00`) that follows the player and is held within the level: x in
  `[0, 8 × [0x42c7b8] − 320]`, y in `[0, 8 × [0x42c7c0] − 200]` (the level's size in 8-pixel cells).
- **The wide view** (`games/asterix/src/wide.rs`) draws the scene again with the camera moved by the view's extra
  width and restores the data segment (`0x427000`–`0x44b200`) and the buffer after; the frames' middles equal the
  original's pixel for pixel over a scripted run (walking, a jump, a punch), natively and in the browser.
  A background plane's rows scroll with their own factors, so in a side drawing they are laid out for the
  frame's camera and moved by the side's offset (`0x40d354`'s table: a cell of a 64-cell ring and the row's
  place less the sub-cell offset).
- **The wide view near a level's start or end**: the view cannot reach as far on one side, so the original picture
  lies off its middle and moves across it while the camera moves (the world in the view keeping still). The
  background planes of every drawing, the original picture's too, are then laid out for the camera of a picture in
  the middle and moved from there, and the status bar is moved to the middle (where it draws found by drawing it
  over black and over white, the game's data and buffer put back; what it covered taken from the picture before
  it): neither moves on its own any longer. Away from the ends the frame is the original's as before **(open:
  not yet checked in a run)**.
- **Objects**: 64 slots of 0x94 bytes at `0x435d08` (type at +0, −1 free; x at +6, y at +0xc; the level's entry
  at +0x60), made by `0x418186` (x, y, type). The spawner (`0x4178f0`) scans, each step, two strips chosen by the
  low two bits of `0x431c48` (counted up each drawn frame: the strips in turn): left x −150…−64, right 384…470, above and below
  y −150…−64 and 264…350 (x −150…470), and makes the level's objects (a list at `0x42c794`, 22 bytes each,
  marked 0x8000 once made) found there, with linked partners. Objects are removed 300 pixels left of the camera
  (`0x4184ac`: kept within −300…+620). Measured over a scripted run: objects are made 64–150 pixels out of sight,
  removed 300 behind, and move beside the picture as in it.
- **The wide view and objects**: the spawner's strips go out to the wide view's edges (each side's reach, steps
  narrower than a strip as a level starts), so objects are made as far beyond the wide view as beyond the
  original picture: none is made in sight at 354, 474 or 620 pixels (probed). A side reaches at most 150 pixels:
  further, its strip would lie where objects are removed. With the strips moved the game makes objects a little
  earlier than the original does; `RC_WIDE_SPAWN=original` keeps its own spawning (the middle then equals the
  original frame for frame).
- **Scripted runs in the browser** drift from native ones after a few thousand frames under some input (with
  or without the wide view: equal at frame 3000, apart at 3400 in a run of running, jumping and punching)
  **(open)**.

## The level's loop, the debug menu and the passwords

- **A level's loop** (`0x40e5f4` on, from the game's start `0x40e380`): the logic steps the step counter
  (`0x42ab7e`, 14 ms each) has moved since the last frame (at most four a frame, the rest dropped), then the
  scene (`0x40d136`), the debug menu (`0x40f8fa`) and the frame shown (`0x40906a`, returning to `0x40e801`), then
  the pause menu (`0x40eafb`). The level ends when the countdown at `0x431c50` reaches 0, by how
  `0x443a10` says (0 completed, 2 as the debug menu goes elsewhere, 8 a life lost to the timer, 9 game over);
  then the next level, `0x42c77c` (`0x42c770` the one played, `0x42c778` the one before), is loaded.
  `games/asterix/src/frame.rs` keeps rewind's states at the frame's showing from there: always the same calls.
- **The players**: records of 0xb4 bytes at `0x4330ac` and `0x433160` (`-1` when not playing): lives at +0x54,
  energy at +0x58 (the status bar's segments are 8 each), the score at +0x5c. The level's timer at `0x431c24`
  takes a life when it runs out.
- **The levels**: 21, 0 to 20 (the village, the crossing, the countryside, London, the rugby, the Swiss
  frontier, the lake, the mountains, the bank, Piraeus, the countryside, Olympia, the games, the desert, the
  Nile, the desert camp, the palace, the pirate ship, the Pyrenees, the Roman camp, the bullfight); the bonus
  levels from 0x1d (a table at `0x432008` by level). Their names by language: a table of 21 pointers per
  language at `0x4322d0`, in the font's letters.
- **The debug menu** (`0x40f8fa`, shared with the DOS version): with its switch at `0x4320fe` on, F1 held in a
  level (the key state of scan code 0x3b, `0x42abd1`) shows LEVEL (the level to go to: it sets `0x42c770` and
  `0x42c77c`, `0x443a10` = 2 and `0x431c50` = 1), IMMORTALITY (`0x432102`, the status bar's face then
  flashes), MOVE WITH TAB (`0x432106`), SHOW COLLISION (`0x43210a`), SHOW ENEMY TYPES (`0x43210e`) and AUTO
  BONUS LEVEL (`0x432112`), over a copy of the picture, until RETURN. The switches are read where they act
  (the collision boxes and enemy types after the scene, `0x40d29f`; Tab's moving, `0x41213c`), not by the menu:
  the program leaves the menu out (F1 does nothing) and puts them on its OPTIONS page.
- **The language**: the flag screen (`0x416d83`) starts at English (`0x4351a3` = 1) and moves through the six
  flags (two columns: French, English, German; Spanish, Brazilian Portuguese, Italian) until a button or a
  time-out (1500 ticks); the game reads `0x4351a3` wherever it shows a text, so a change takes effect at once.
  The program shows the screen at the first start only, keeping the choice (`language.rs`).
- **The cheat codes** (`0x40fc0e`, called each frame of the two logos, `0x416a53` and `0x416adb`): a key held
  alone (taken from the key states) goes on with the code typed so far (`0x43212c`) in the scan codes at
  `0x432130`: K E V D O S, then `0xff`: the debug menu's switch on, and the PC speaker's ports beep three
  times (`in`/`out 0x61`, `0x42`: stopped the recompiled game); after it R U L E S O K, then `0xfe`: a hidden
  screen of its own (`0x411778`). A wrong key starts again.
- **The passwords**: four faces, each one of six (`PassFace.Spr`). The password screen (`0x416233`, from the
  title's PASSWORD) keeps them at `0x43454e`, `0x43455e`, `0x43456e`, `0x43457e` (records of 16 bytes); after
  it `0x415f64` compares them with a table per language (`[0x443aa8 + 4 × language]`, from its second entry:
  25 pointers to the four faces and a name) and puts the matching entry's stage (2 to 26) in `0x42c780`, which
  the game's start (`0x40e380`) takes as the level to begin with. After a level `0x420fb1` shows the next
  level's password from the same table.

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
## The Nintendo Switch (homebrew)

Found while porting (2026-12-06; docs/PLAN.md M8 and decision log; std on Horizon, newlib's layouts and the
libc patch as WarioLand3Recomp's RESEARCH.md describes them):

- **The workspace's libc**: the `sdl3` crate depends on the libc crate, which (unpatched) stops for aarch64
  Horizon; std's patched copy serves the workspace too (`--config patch.crates-io.libc.path=…`, with
  `resolver.lockfile-path` keeping that lock out of the repository). `sha2`'s `cpufeatures` needs no libc
  there.
- **Guest memory**: Horizon has no lazily committed memory; a 4 GiB block cannot be had, so the region is 128
  MiB, which the game never leaves in a long scripted run (the regions end at 0x2460000, the information
  blocks below the top). The converter's ARM64 code runs from the program's section as it is.
- **std's `fs::copy` on the SD card**: it sets the copy's permissions (`fchmod`), which newlib/libnx refuse;
  the copy is then left empty and the call fails. The game opens `OBELIX.EPF` for reading and writing, so
  the runtime copies it into the user directory first: an empty copy made the game read garbage offsets and
  fault in its first frames. `rc_runtime::host::copy` falls back to the bytes.
- **sdl3-switch's pad**: the Switch's A is SDL's south button (A jumps, as South does elsewhere), B east
  (punch), X west (run); the game takes no button for its pause menu, so + also sends Esc in a level (as
  Start does on every system). The backend has no rumble and no touch: both come from libnx's HID service
  (`platform/src/horizon_hid.rs`: `hidInitializeVibrationDevices`/`hidSendVibrationValues` for the
  Joy-Cons, attached or held, and a Pro Controller; `hidGetTouchScreenStates` for the touch screen's fingers,
  1280 × 720, in handheld mode).
- **Drawing**: Mesa's OpenGL ES 3.2 over nouveau; `screen.rs` asks for ES 3.0 there, so OmniScale's shader
  runs on the GPU when it is chosen (SDL's GPU renderer has no Switch driver; `sharp` is the default there).
- **(open)** The real console: the frame rate with OmniScale's shader at 1280 × 720 or 1920 × 1080 (docked),
  memory in applet mode (the program's use not measured), the sound's latency.

## The PlayStation Vita (homebrew)

Found while porting (2026-12-06; docs/PLAN.md M8 and decision log):

- **No Cranelift code for 32-bit ARM**: the converter's native code is Cranelift's (x86-64, ARM64), and
  Cranelift has no ARMv7 back end; the WebAssembly code would need an interpreter. The program built from
  source has the lifted Rust, which `rustc` compiles for `armv7-sony-vita-newlibeabihf` (Thumb-2, NEON) as for
  any other target: 1566 functions, a program of about 15 MB of code with std and SDL3. The converter's
  packages have code from our own generator (below).
- **std on the Vita**: Rust's own tier-3 target builds std with `-Zbuild-std` from a nightly, unpatched; the
  libc crate knows the Vita, so the workspace's crates need nothing. memmap2 has no `mmap` there and is left
  out (the converter's loader is not needed). `setlocale`'s `LC_CTYPE` is missing from the libc crate's
  Vita module (the X11 title's workaround is left out there).
- **Guest memory**: a 32-bit host, so the region is checked as in the browser; newlib's heap is one block
  of `_newlib_heap_size_user` taken at the start (192 MiB here, with the extended memory mode), and the guest's
  96 MiB are allocated from it at once. The game's regions end at 0x2460000 in the first level (about 4.4 MiB
  above 32 MiB); a desktop run's whole process stays below 40 MB resident.
- **stderr**: VitaSDK's newlib has no `dup2` and hands out descriptors from 3 up; `log.txt` takes stderr by
  pointing descriptor 2's entry of its table (`__vita_fdmap`) at the file's.
- **Threads**: the game polls `GetTickCount` and `PeekMessageA` in loops that never wait; the Vita's
  scheduler keeps a core with the highest-priority thread until it waits, so the guest's thread runs below
  the window's and SDL's (`sceKernelChangeThreadPriority`). The guest's stack is 8 MiB (64 elsewhere).
- **SDL3's Vita backend**: the GXM renderer (SDL's GPU renderer and OpenGL are not there); its present
  queues the frame on the display (`sceGxmDisplayQueueAddEntry`). The Vita's buttons are SDL's gamepad:
  Cross south (jump), Circle east (punch, which also chooses in the game's menus), Square west (run); the
  game takes no button for its pause menu, so Start sends Esc (on every system).
- **Icon**: the Vita takes only 8-bit palette PNGs for `sce_sys/icon0.png` (`recomp icon --system vita`).
- **(open)** The real console: the frame rate (the lifted code's checked memory accesses, the frame's
  conversion, the music's synthesizer on a 444 MHz Cortex-A9), the touch screen (SDL's Vita touch to the
  on-screen controls), the sound's latency.

## 32-bit ARM code from the converter (the Vita's packages)

Found while writing `rc_emit_native::arm32` (2026-12-06; docs/PLAN.md M8, decision log):

- **Registers**: ARMv7 has 13 general registers and the link register. The eight guest registers live in the
  callee-saved r4–r11 for a whole function, so helper calls keep them; `c` (r12) and the memory base (r3),
  which the C calling convention lets a callee clobber, are pushed around each helper call. That leaves r0–r2
  and lr for expressions; the IR's expressions after the clean-ups need more than that rarely (a statement is
  then emitted again with its largest part computed first into a frame slot). The arithmetic flags stay in the
  CPU state: what the IR leaves after its clean-ups is mostly a flag or two before a return or a call.
- **Calls**: lifted functions call each other's bodies with `bl` and the registers in place (each function
  also has a C entry for the runtime, 28 bytes, which loads and stores them with `ldm`/`stm`); a tail jump is
  a `b`. While an exception unwinds, a frame needs its ebp from before the call (`unwind_claim`): each call
  keeps it in the frame.
- **Guest memory** on the Vita is 96 MiB at an address only known at run time: every access adds the base
  register and checks the address with one `cmp` against the limit (an immediate) and a branch to a stub that
  reports the function and the address. Unaligned word and halfword accesses are the processor's own (x86 code
  makes them).
- **No divide instruction** on the Cortex-A9 (ARMv7-A makes it optional): divisions and remainders call a
  runtime helper (`helper::DIV`), as MMX and x87 operations do.
- **The IR's clean-ups** (`rc_ir::opt`) do what Cranelift and rustc do on their own: of `cmp eax, 5; jl x` the
  lifter makes a subtraction, six flags and a branch on SF ≠ OF; merged and simplified it is `cmp r4, #5;
  blt`. The game's code is 1.3 MB of ARM code (Cranelift's x86-64 code 1.7 MB). Under `qemu-arm` the game
  runs the scripted way into the first level in 60 s on it, in 94 s on the lifted Rust compiled by rustc
  (QEMU's time follows the instructions, not a Cortex-A9's speed).
- **The program's code section**: as on the Switch, a 4 MiB static in `.text.rcode` lands in the text segment
  of the Vita's ELF (`vita-elf-create` keeps it; no relocations in it), so the code runs in place and nothing
  is made executable at run time.
- **Signing**: a fake-signed program (`eboot.bin`, a SELF as `vita-make-fself` makes it) is the ELF whole
  after a header of 0x1000 bytes (the application information, the ELF and program headers, segment entries
  pointing into the ELF, control information with the SHA-256 of the ELF); the module's NID in its module
  information is the first four bytes of SHA-256 of SHA-256 of the ELF. The converter makes it again after
  filling the code section, byte for byte as the pinned VitaSDK's `vita-make-fself -s` does.
- **(open)** On a console: HENkaku's loading of the converter's program (the same format as VitaSDK's), the
  code's speed against the program built from source.
