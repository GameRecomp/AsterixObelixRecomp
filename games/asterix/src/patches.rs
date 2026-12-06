// SPDX-License-Identifier: MIT
//! The game project's changes to Astérix & Obélix (the `[binary.patch]` hooks in `game.toml`).
//!
//! The pause menu (Esc in a level) gets an entry in the middle, OPTIONS, which opens a page of
//! the program's settings: the music's and the sound effects' volume, full screen, the picture
//! smooth, sharp or by OmniScale, the wide view (`wide`), the frame rate's limit and its display; and the game's own
//! difficulty. The page is drawn by the game's own routines in its font and works as its menus
//! do (up and down choose, left and right or a button change; a list longer than the screen
//! scrolls); the choices apply at once and are kept: the program's in `AsterixObelixRecomp.cfg`
//! (`settings`), the difficulty where the game keeps it, its registry. Its texts are in the
//! game's six languages, written in the font's own letters ([`font`]).
//!
//! Addresses are of the one supported executable; docs/RESEARCH.md ("The pause menu") describes
//! the routines and data.
//!
//! Used by the native shell and the browser player (`asterix-web` includes this file).

use crate::settings::{self, Settings, Widescreen};
use crate::wide;
use rc_platform::render::Scale;
use rc_runtime::cpu::{EAX, EDX, ESI};
use rc_runtime::dispatch::{call_guest, hook};
use rc_runtime::imports::ret_stdcall;
use rc_runtime::Cpu;
use std::sync::Mutex;

// --- The game's routines and data -------------------------------------------------------------

/// The pause menu: run when the Esc key's state is set, until an entry is chosen.
const PAUSE_MENU: u32 = 0x0040_eafb;
/// The key states, a byte per scan code (`ESC_KEY` is scan code 1's).
const ESC_KEY: u32 = 0x0042_ab97;
/// Reads the controls into `INPUT`.
const READ_INPUT: u32 = 0x0040_ee89;
/// The controls of this frame: left 1, right 2, up 4, down 8, the three buttons 0x70.
const INPUT: u32 = 0x0043_1f28;
const LEFT: u16 = 1;
const RIGHT: u16 = 2;
const UP: u16 = 4;
const DOWN: u16 = 8;
const BUTTONS: u16 = 0x70;
/// Draws the level's picture behind the menu.
const DRAW_SCENE: u32 = 0x0040_d136;
/// Draws the string at `esi` with its left end at `eax`, its top at `edx` (the 320×200 screen).
const DRAW_STRING: u32 = 0x0040_ec3a;
/// Shows the frame (and keeps the frame counter).
const PRESENT: u32 = 0x0040_906a;
/// The frame counter, and the offsets that make the chosen entry wobble (16 dwords).
const FRAMES: u32 = 0x0042_ab7e;
const WOBBLE: u32 = 0x0043_1c58;
/// The music paused (`eax` 0) when the menu opens and resumed after.
const MUSIC_PAUSE: u32 = 0x0040_8bfa;
const MUSIC_RESUME: u32 = 0x0040_8bdb;
/// The language: 0 French, 1 English, 2 German, 3 Spanish, 4 Portuguese, 5 Italian.
const LANGUAGE: u32 = 0x0043_51a3;
/// The pause menu's own texts by language: CONTINUE, and EXIT.
const CONTINUE_TEXTS: u32 = 0x0043_1c98;
const EXIT_TEXTS: u32 = 0x0043_1cb0;
/// What the original sets when the menu closes: the frame counter and a pause flag; on EXIT
/// also the level's end (the same stores as the original's).
const PAUSED: u32 = 0x0042_c221;
/// The difficulty: 0 easy, 1 medium (the executable's default), 2 hard. Read at the start from
/// the registry value `Difficulty` of `REGISTRY_KEY` (written by the game's settings dialog).
const DIFFICULTY: u32 = 0x0043_51a7;
const REGISTRY_KEY: &str = "HKEY_CURRENT_USER\\Software\\Infogrames\\Asterix & Obelix";
/// REG_DWORD.
const REG_DWORD: u32 = 4;
const EXIT_STORES: [(u32, u32); 4] = [
    (0x0043_30ac, 0xffff_ffff),
    (0x0043_3160, 0xffff_ffff),
    (0x0044_3a10, 9),
    (0x0044_3a14, 0),
];

// --- The texts -------------------------------------------------------------------------------

/// The font's letters: capitals, digits and punctuation as in ASCII; the accented capitals sit
/// on other codes (read from the font and from the game's own texts, docs/RESEARCH.md).
mod font {
    /// A text in the font's codes: `É` becomes `;`, `Ü` `&` and so on.
    pub fn encode(s: &str) -> Vec<u8> {
        s.chars()
            .map(|c| match c {
                'À' => b'"',
                'Ä' => b'#',
                'Â' => b'$',
                'Ö' => b'%',
                'Ü' => b'&',
                '¡' => b'(',
                'Á' => b')',
                'Í' => b'*',
                'È' => b'c',
                'Ñ' => b'/',
                'É' => b';',
                'Ó' => b'<',
                'Ç' => b'=',
                'Ú' => b'>',
                '¿' => b'@',
                'Ã' => b'a',
                'Ù' => b'd',
                c if c.is_ascii_uppercase()
                    || c.is_ascii_digit()
                    || matches!(c, ' ' | '-' | '.' | ':' | '?' | '!' | ',') =>
                {
                    c as u8
                }
                _ => b' ',
            })
            .collect()
    }
}

/// The page's texts, one per language in the game's order: French, English, German, Spanish,
/// Portuguese, Italian.
type Texts = [&'static str; 6];

const OPTIONS: Texts = [
    "OPTIONS", "OPTIONS", "OPTIONEN", "OPCIONES", "AJUSTES", "OPZIONI",
];
const MUSIC: Texts = ["MUSIQUE", "MUSIC", "MUSIK", "MÚSICA", "MÚSICA", "MUSICA"];
const EFFECTS: Texts = [
    "BRUITAGES",
    "SOUND EFFECTS",
    "GERÄUSCHE",
    "EFECTOS",
    "EFEITOS",
    "EFFETTI",
];
const FULL_SCREEN: Texts = [
    "PLEIN ÉCRAN",
    "FULL SCREEN",
    "VOLLBILD",
    "PANTALLA COMPLETA",
    "TELA CHEIA",
    "SCHERMO INTERO",
];
const PICTURE: Texts = ["IMAGE", "PICTURE", "BILD", "IMAGEN", "IMAGEM", "IMMAGINE"];
const SMOOTH: Texts = ["LISSE", "SMOOTH", "WEICH", "SUAVE", "SUAVE", "MORBIDA"];
const SHARP: Texts = ["NETTE", "SHARP", "SCHARF", "NÍTIDA", "NÍTIDA", "NITIDA"];
const FPS: Texts = [
    "IMAGES PAR SECONDE",
    "FRAMES A SECOND",
    "BILDER PRO SEKUNDE",
    "IMÁGENES POR SEGUNDO",
    "QUADROS POR SEGUNDO",
    "FOTOGRAMMI AL SECONDO",
];
const NO_LIMIT: Texts = [
    "ILLIMITÉ",
    "NO LIMIT",
    "UNBEGRENZT",
    "SIN LÍMITE",
    "SEM LIMITE",
    "ILLIMITATI",
];
const WIDESCREEN: Texts = [
    "ÉCRAN LARGE",
    "WIDESCREEN",
    "BREITBILD",
    "PANORÁMICA",
    "TELA LARGA",
    "SCHERMO LARGO",
];
const WINDOW: Texts = [
    "FENETRE", "WINDOW", "FENSTER", "VENTANA", "JANELA", "FINESTRA",
];
const SHOW_FPS: Texts = [
    "AFFICHER LES IPS",
    "SHOW FRAME RATE",
    "BILDRATE ZEIGEN",
    "MOSTRAR FPS",
    "MOSTRAR FPS",
    "MOSTRA FPS",
];
const DIFFICULTY_TEXT: Texts = [
    "DIFFICULTÉ",
    "DIFFICULTY",
    "SCHWIERIGKEIT",
    "DIFICULTAD",
    "DIFICULDADE",
    "DIFFICOLTÀ",
];
const EASY: Texts = ["FACILE", "EASY", "LEICHT", "FÁCIL", "FÁCIL", "FACILE"];
const MEDIUM: Texts = ["MOYEN", "MEDIUM", "MITTEL", "MEDIO", "MÉDIO", "MEDIO"];
const HARD: Texts = [
    "DIFFICILE",
    "HARD",
    "SCHWER",
    "DIFÍCIL",
    "DIFÍCIL",
    "DIFFICILE",
];
const ON: Texts = ["OUI", "ON", "AN", "SÍ", "SIM", "ATTIVO"];
const OFF: Texts = ["NON", "OFF", "AUS", "NO", "NÃO", "SPENTO"];
const BACK: Texts = ["RETOUR", "BACK", "ZURÜCK", "VOLVER", "VOLTAR", "INDIETRO"];

// --- Drawing ---------------------------------------------------------------------------------

/// Guest memory for the strings drawn (the drawer reads them there): one buffer per line.
struct Strings {
    base: u32,
}

const LINE_BYTES: u32 = 64;
const LINES: u32 = 16;

fn strings(c: &mut Cpu) -> u32 {
    static S: Mutex<Option<Strings>> = Mutex::new(None);
    let mut g = S.lock().expect("strings");
    g.get_or_insert_with(|| Strings {
        base: rc_runtime::vm::heap_alloc(c.mem(), LINE_BYTES * LINES, true),
    })
    .base
}

/// Draw `text` (font codes) with its left end at `x`, its top at `y`, in line buffer `line`.
fn draw(c: &mut Cpu, line: u32, x: u32, y: u32, text: &[u8]) {
    let p = strings(c) + LINE_BYTES * (line % LINES);
    let n = text.len().min(LINE_BYTES as usize - 1);
    let m = c.mem();
    m.write(p, &text[..n]);
    m.st8(p + n as u32, 0);
    draw_at(c, x, y, p);
}

/// Draw the string at guest address `p`.
fn draw_at(c: &mut Cpu, x: u32, y: u32, p: u32) {
    if c.mem().ld8(p) == 0 {
        return;
    }
    c.r[EAX] = x;
    c.r[EDX] = y;
    c.r[ESI] = p;
    call_guest(c, DRAW_STRING, &[]);
}

/// The chosen entry's wobble this frame, as the game's menus have it: a signed offset (the
/// table holds negative ones too).
fn wobble(c: &Cpu) -> i32 {
    let m = c.mem();
    let k = (m.ld32(FRAMES).wrapping_mul(2)) & 0x3c;
    m.ld32(WOBBLE + k) as i32
}

/// `x` moved by `offset`, as the game's own `add` does (two's complement, wrapping).
fn shifted(x: u32, offset: i32) -> u32 {
    x.wrapping_add_signed(offset)
}

/// About the width of a text in the font (its glyphs are 6 to 9 pixels wide), to centre it.
fn centred(text: &[u8]) -> u32 {
    160u32.saturating_sub(text.len() as u32 * 7 / 2)
}

fn language(c: &Cpu) -> usize {
    (c.mem().ld32(LANGUAGE) as usize).min(5)
}

/// The controls pressed this frame that were not held the frame before, and whether Esc was
/// pressed (its key state, cleared as the original menu does).
struct Controls {
    held: u16,
}

impl Controls {
    fn read(&mut self, c: &mut Cpu) -> (u16, bool) {
        call_guest(c, READ_INPUT, &[]);
        let m = c.mem();
        let now = m.ld16(INPUT);
        let pressed = now & !self.held;
        self.held = now;
        let esc = m.ld8(ESC_KEY) != 0;
        if esc {
            m.st8(ESC_KEY, 0);
        }
        (pressed, esc)
    }
}

// --- The pause menu --------------------------------------------------------------------------

/// The pause menu, as the original with OPTIONS between CONTINUE and EXIT; Esc continues too.
fn pause_menu(c: &mut Cpu) {
    let m = c.mem();
    if m.ld8(ESC_KEY) == 0 {
        return ret_stdcall(c, 0, 0);
    }
    m.st8(ESC_KEY, 0);
    c.r[EAX] = 0;
    call_guest(c, MUSIC_PAUSE, &[]);
    // The buttons held when the menu opens (Enter, a jump) do not choose anything.
    let mut controls = Controls { held: 0xffff };
    let mut chosen = 0u32;
    // In a wide view the menu is in its middle, drawn over the side pictures too.
    wide::set_menu(Some(draw_menu));
    let exit = loop {
        let (pressed, esc) = controls.read(c);
        if esc {
            break false;
        }
        if pressed & UP != 0 {
            chosen = chosen.saturating_sub(1);
        }
        if pressed & DOWN != 0 {
            chosen = (chosen + 1).min(2);
        }
        if pressed & BUTTONS != 0 {
            match chosen {
                0 => break false,
                1 => {
                    options_page(c);
                    controls.held = 0xffff;
                    continue;
                }
                _ => break true,
            }
        }
        *MENU.lock().expect("menu") = Menu::Pause { chosen };
        call_guest(c, DRAW_SCENE, &[]);
        let shift = wide::menu_shift(c.mem());
        draw_menu(c, shift);
        call_guest(c, PRESENT, &[]);
    };
    *MENU.lock().expect("menu") = Menu::None;
    wide::set_menu(None);
    let m = c.mem();
    m.st32(FRAMES, 0);
    m.st32(PAUSED, 0);
    if exit {
        for (a, v) in EXIT_STORES {
            m.st32(a, v);
        }
    } else {
        c.r[EAX] = 0;
        call_guest(c, MUSIC_RESUME, &[]);
    }
    ret_stdcall(c, 0, 0);
}

// --- The options page ------------------------------------------------------------------------

const VOLUME_STEP: f32 = 0.1;

/// The page's entries.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Entry {
    Music,
    Effects,
    FullScreen,
    Picture,
    Widescreen,
    Fps,
    ShowFps,
    Difficulty,
    Back,
}

/// The entries in their order; BACK, the last, stays below the list.
const ENTRIES: [Entry; 9] = [
    Entry::Music,
    Entry::Effects,
    Entry::FullScreen,
    Entry::Picture,
    Entry::Widescreen,
    Entry::Fps,
    Entry::ShowFps,
    Entry::Difficulty,
    Entry::Back,
];

/// The entries above BACK shown at once: more scroll (the 200-line screen has room for these
/// between the title and BACK).
const VISIBLE: usize = 7;

/// What the page changes: the program's settings and the game's difficulty.
#[derive(Clone, Debug, PartialEq)]
struct Values {
    settings: Settings,
    difficulty: u32,
}

/// Change entry `e` one step in direction `dir` (-1, 1; a button: 1).
fn change(v: &mut Values, e: Entry, dir: i32) {
    let s = &mut v.settings;
    let step = |v: f32| {
        ((v + dir as f32 * VOLUME_STEP) * 10.0)
            .round()
            .clamp(0.0, 10.0)
            / 10.0
    };
    match e {
        Entry::Music => s.music_volume = step(s.music_volume),
        Entry::Effects => s.effects_volume = step(s.effects_volume),
        Entry::FullScreen => s.fullscreen = !s.fullscreen,
        Entry::Picture => {
            // Smooth, sharp, OmniScale, round in either direction.
            let all = [Scale::Smooth, Scale::Sharp, Scale::OmniScale];
            let i = all.iter().position(|&x| x == s.scale).unwrap_or(0) as i32;
            s.scale = all[(i + dir).rem_euclid(3) as usize];
        }
        Entry::Fps => {
            let n = rc_platform::render::FRAME_LIMITS.len() as i32;
            s.frame_limit = (i32::from(s.frame_limit) + dir).rem_euclid(n) as u8;
        }
        Entry::Widescreen => {
            let all = Widescreen::ALL;
            let i = all.iter().position(|&x| x == s.widescreen).unwrap_or(0) as i32;
            s.widescreen = all[(i + dir).rem_euclid(all.len() as i32) as usize];
        }
        Entry::ShowFps => s.show_fps = !s.show_fps,
        Entry::Difficulty => v.difficulty = (v.difficulty.min(2) as i32 + dir).rem_euclid(3) as u32,
        Entry::Back => {}
    }
}

/// The value shown beside entry `e`.
fn value(v: &Values, e: Entry, lang: usize) -> String {
    let s = &v.settings;
    let volume = |v: f32| format!("{}", (v * 100.0).round() as u32);
    let on_off = |b: bool| (if b { ON } else { OFF })[lang].to_string();
    match e {
        Entry::Music => volume(s.music_volume),
        Entry::Effects => volume(s.effects_volume),
        Entry::FullScreen => on_off(s.fullscreen),
        Entry::Picture => match s.scale {
            Scale::Smooth => SMOOTH[lang].to_string(),
            Scale::Sharp => SHARP[lang].to_string(),
            Scale::OmniScale => "OMNISCALE".to_string(),
        },
        Entry::Fps => match rc_platform::render::FRAME_LIMITS[usize::from(s.frame_limit)] {
            0 => NO_LIMIT[lang].to_string(),
            f => f.to_string(),
        },
        Entry::Widescreen => match s.widescreen {
            Widescreen::Off => OFF[lang].to_string(),
            Widescreen::Window => WINDOW[lang].to_string(),
            w => w.name().to_string(),
        },
        Entry::ShowFps => on_off(s.show_fps),
        Entry::Difficulty => [EASY, MEDIUM, HARD][v.difficulty.min(2) as usize][lang].to_string(),
        Entry::Back => String::new(),
    }
}

fn label(e: Entry, lang: usize) -> &'static str {
    match e {
        Entry::Music => MUSIC[lang],
        Entry::Effects => EFFECTS[lang],
        Entry::FullScreen => FULL_SCREEN[lang],
        Entry::Picture => PICTURE[lang],
        Entry::Widescreen => WIDESCREEN[lang],
        Entry::Fps => FPS[lang],
        Entry::ShowFps => SHOW_FPS[lang],
        Entry::Difficulty => DIFFICULTY_TEXT[lang],
        Entry::Back => BACK[lang],
    }
}

/// The first entry of the list shown, `first` before, with `chosen` chosen: the list moves only
/// as far as needed to show it (BACK, below the list, moves it not).
fn scrolled(first: usize, chosen: usize) -> usize {
    let list = ENTRIES.len() - 1;
    if chosen >= list {
        first
    } else if chosen < first {
        chosen
    } else if chosen >= first + VISIBLE {
        chosen + 1 - VISIBLE
    } else {
        first
    }
    .min(list.saturating_sub(VISIBLE))
}

/// The options page, until BACK or Esc; the settings applied and kept as they change.
fn options_page(c: &mut Cpu) {
    let mut v = Values {
        settings: settings::current(),
        difficulty: c.mem().ld32(DIFFICULTY),
    };
    let mut controls = Controls { held: 0xffff };
    let mut chosen = 0usize;
    let mut first = 0usize;
    loop {
        let (pressed, esc) = controls.read(c);
        if esc {
            break;
        }
        let e = ENTRIES[chosen];
        if pressed & UP != 0 {
            chosen = chosen.saturating_sub(1);
        }
        if pressed & DOWN != 0 {
            chosen = (chosen + 1).min(ENTRIES.len() - 1);
        }
        first = scrolled(first, chosen);
        let dir = if pressed & LEFT != 0 {
            -1
        } else if pressed & (RIGHT | BUTTONS) != 0 {
            1
        } else {
            0
        };
        if dir != 0 {
            if e == Entry::Back {
                if pressed & BUTTONS != 0 {
                    break;
                }
            } else if e == Entry::Difficulty {
                change(&mut v, e, dir);
                // Where the game keeps it: in effect at once, read again at its next start.
                c.mem().st32(DIFFICULTY, v.difficulty);
                rc_hle::advapi32::set_value(
                    REGISTRY_KEY,
                    "Difficulty",
                    REG_DWORD,
                    &v.difficulty.to_le_bytes(),
                );
            } else {
                change(&mut v, e, dir);
                settings::apply(&v.settings);
                settings::save(&v.settings);
            }
        }
        *MENU.lock().expect("menu") = Menu::Options {
            values: v.clone(),
            chosen,
            first,
        };
        call_guest(c, DRAW_SCENE, &[]);
        let shift = wide::menu_shift(c.mem());
        draw_menu(c, shift);
        call_guest(c, PRESENT, &[]);
    }
}

// --- Drawing the menus ------------------------------------------------------------------------

/// The menu shown, for drawing it again over a wide view's side pictures.
enum Menu {
    None,
    Pause {
        chosen: u32,
    },
    Options {
        values: Values,
        chosen: usize,
        first: usize,
    },
}

static MENU: Mutex<Menu> = Mutex::new(Menu::None);

/// The menu shown, its texts moved `shift` pixels right (the wide view's middle; the glyphs
/// are clipped at the picture's edges, so a side picture draws its part).
fn draw_menu(c: &mut Cpu, shift: i32) {
    let menu = match &*MENU.lock().expect("menu") {
        Menu::None => return,
        Menu::Pause { chosen } => Menu::Pause { chosen: *chosen },
        Menu::Options {
            values,
            chosen,
            first,
        } => Menu::Options {
            values: values.clone(),
            chosen: *chosen,
            first: *first,
        },
    };
    let lang = language(c);
    let w = wobble(c);
    let at = |x: u32, chosen: bool| shifted(x, shift + if chosen { w } else { 0 });
    match menu {
        Menu::None => {}
        Menu::Pause { chosen } => {
            let m = c.mem();
            let cont = m.ld32(CONTINUE_TEXTS + 4 * lang as u32);
            let leave = m.ld32(EXIT_TEXTS + 4 * lang as u32);
            // The original's places (its texts are padded to be centred there), OPTIONS
            // between.
            draw_at(c, at(0x80, chosen == 0), 0x5f, cont);
            let opt = font::encode(OPTIONS[lang]);
            draw(c, 0, at(centred(&opt), chosen == 1), 0x69, &opt);
            draw_at(c, at(0x90, chosen == 2), 0x73, leave);
        }
        Menu::Options {
            values,
            chosen,
            first,
        } => {
            let title = font::encode(OPTIONS[lang]);
            draw(c, 0, at(centred(&title), false), 0x2a, &title);
            let list = ENTRIES.len() - 1;
            let shown = (first..list.min(first + VISIBLE)).chain([list]);
            for (row, i) in shown.enumerate() {
                let e = ENTRIES[i];
                let y = 0x40 + 12 * row as u32 + if e == Entry::Back { 8 } else { 0 };
                let x = if e == Entry::Back { 0x88 } else { 0x20 };
                draw(
                    c,
                    1 + 2 * row as u32,
                    at(x, i == chosen),
                    y,
                    &font::encode(label(e, lang)),
                );
                draw(
                    c,
                    2 + 2 * row as u32,
                    at(0xd8, false),
                    y,
                    &font::encode(&value(&values, e, lang)),
                );
            }
            // More entries above or below: dots at the list's edge.
            let more = font::encode("...");
            if first > 0 {
                draw(c, 14, at(centred(&more), false), 0x37, &more);
            }
            if first + VISIBLE < list {
                draw(
                    c,
                    15,
                    at(centred(&more), false),
                    0x40 + 12 * VISIBLE as u32 - 4,
                    &more,
                );
            }
        }
    }
}

pub fn register() {
    hook(PAUSE_MENU, pause_menu);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_are_in_the_font() {
        assert_eq!(font::encode("PLEIN ÉCRAN"), b"PLEIN ;CRAN");
        assert_eq!(font::encode("ZURÜCK"), b"ZUR&CK");
        assert_eq!(font::encode("NÃO"), b"NaO");
        assert_eq!(font::encode("IMÁGENES"), b"IM)GENES");
        // Every text of the page: no letter the font lacks (it would be a blank).
        for t in [
            OPTIONS,
            MUSIC,
            EFFECTS,
            FULL_SCREEN,
            PICTURE,
            SMOOTH,
            SHARP,
            FPS,
            NO_LIMIT,
            ON,
            OFF,
            BACK,
            SHOW_FPS,
            WIDESCREEN,
            WINDOW,
            DIFFICULTY_TEXT,
            EASY,
            MEDIUM,
            HARD,
        ] {
            for s in t {
                let e = font::encode(s);
                for (a, b) in s.chars().zip(&e) {
                    assert!(a == ' ' || *b != b' ', "{s:?}: {a:?} not in the font");
                }
                // The line fits the 320-pixel screen beside its value.
                assert!(e.len() <= 22, "{s:?} is too long");
            }
        }
    }

    #[test]
    fn the_wobble_moves_both_ways() {
        assert_eq!(shifted(0x80, 3), 0x83);
        assert_eq!(shifted(0x80, -2), 0x7e);
        assert_eq!(shifted(0x80, 0xffff_fffe_u32 as i32), 0x7e);
    }

    #[test]
    fn values_step_and_wrap() {
        let mut v = Values {
            settings: Settings::default(),
            difficulty: 1,
        };
        change(&mut v, Entry::Music, -1);
        assert_eq!(v.settings.music_volume, 0.9);
        for _ in 0..20 {
            change(&mut v, Entry::Music, 1);
        }
        assert_eq!(v.settings.music_volume, 1.0);
        change(&mut v, Entry::Fps, -1);
        assert_eq!(v.settings.frame_limit, 1);
        v.settings.frame_limit = 0;
        change(&mut v, Entry::Fps, -1);
        assert_eq!(
            usize::from(v.settings.frame_limit),
            rc_platform::render::FRAME_LIMITS.len() - 1
        );
        assert_eq!(value(&v, Entry::Fps, 1), "120");
        change(&mut v, Entry::FullScreen, 1);
        assert_eq!(value(&v, Entry::FullScreen, 2), "AN");
        change(&mut v, Entry::Picture, -1);
        assert_eq!(value(&v, Entry::Picture, 0), "OMNISCALE");
        change(&mut v, Entry::Picture, 1);
        assert_eq!(value(&v, Entry::Picture, 1), "SMOOTH");
        change(&mut v, Entry::Widescreen, -1);
        assert_eq!(value(&v, Entry::Widescreen, 2), "FENSTER");
        change(&mut v, Entry::Widescreen, 1);
        change(&mut v, Entry::Widescreen, 1);
        assert_eq!(value(&v, Entry::Widescreen, 1), "16:9");
        change(&mut v, Entry::ShowFps, 1);
        assert_eq!(value(&v, Entry::ShowFps, 1), "ON");
        assert_eq!(value(&v, Entry::Difficulty, 2), "MITTEL");
        change(&mut v, Entry::Difficulty, 1);
        assert_eq!(value(&v, Entry::Difficulty, 1), "HARD");
        change(&mut v, Entry::Difficulty, 1);
        assert_eq!(
            (v.difficulty, value(&v, Entry::Difficulty, 0)),
            (0, "FACILE".into())
        );
        change(&mut v, Entry::Difficulty, -1);
        assert_eq!(v.difficulty, 2);
    }

    #[test]
    fn the_list_scrolls_as_far_as_needed() {
        let list = ENTRIES.len() - 1;
        let top = list.saturating_sub(VISIBLE);
        // Down to the list's end: the chosen entry always shown.
        let mut first = 0;
        for chosen in 0..list {
            first = scrolled(first, chosen);
            assert!(first <= chosen && chosen < first + VISIBLE);
        }
        assert_eq!(first, top);
        // BACK keeps the list where it is; up again scrolls back.
        assert_eq!(scrolled(first, list), first);
        assert_eq!(scrolled(first, 0), 0);
    }
}
