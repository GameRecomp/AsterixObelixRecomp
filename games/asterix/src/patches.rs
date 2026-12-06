// SPDX-License-Identifier: MIT
//! The game project's changes to Astérix & Obélix (the `[binary.patch]` hooks in `game.toml`).
//!
//! The pause menu (Esc in a level) gets an entry in the middle, OPTIONS, which opens a page of
//! the program's settings: the music's and the sound effects' volume, full screen, the picture
//! smooth, sharp, by OmniScale, Super-xBR, MMPX or CRT-Lottes, the wide view (`wide`), the frame rate's limit and its display,
//! fast forward, rewind, the rumble, the on-screen controls and the developer's tools (`developer`: with them on, the
//! level to go to, the lives and the game's debug switches); the game's own difficulty; and INFORMATION, a
//! page of what this program is (its version, commit, build time, system and code). The page is drawn by the game's own routines in its font and works as its menus
//! do (up and down choose, left and right or a button change; a list longer than the screen
//! scrolls); the choices apply at once and are kept: the program's in `AsterixObelixRecomp.cfg`
//! (`settings`), the difficulty where the game keeps it, its registry. Its texts are in the
//! game's six languages, written in the font's own letters ([`font`]).
//!
//! Addresses are of the one supported executable; docs/RESEARCH.md ("The pause menu") describes
//! the routines and data.
//!
//! Used by the native shell and the browser player (`asterix-web` includes this file).

use crate::developer;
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
/// The scalers' names, the same in every language.
const SUPER_XBR: &str = "SUPER-XBR";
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
const SMOOTH_MOTION: Texts = [
    "MOUVEMENT FLUIDE",
    "SMOOTH MOTION",
    "FLÜSSIGE BEWEGUNG",
    "MOVIMIENTO SUAVE",
    "MOVIMENTO SUAVE",
    "MOVIMENTO FLUIDO",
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
const FAST_FORWARD: Texts = [
    "AVANCE RAPIDE",
    "FAST FORWARD",
    "SCHNELLLAUF",
    "AVANCE RÁPIDO",
    "AVANÇO RÁPIDO",
    "AVANTI VELOCE",
];
const REWIND: Texts = [
    "RETOUR ARRIÈRE",
    "REWIND",
    "ZURÜCKSPULEN",
    "REBOBINAR",
    "RETROCEDER",
    "RIAVVOLGI",
];
const RUMBLE: Texts = [
    "VIBRATIONS",
    "RUMBLE",
    "VIBRATION",
    "VIBRACIÓN",
    "VIBRAÇÃO",
    "VIBRAZIONE",
];
const TOUCH: Texts = [
    "COMMANDES TACTILES",
    "TOUCH CONTROLS",
    "TOUCH-STEUERUNG",
    "CONTROLES TÁCTILES",
    "CONTROLES DE TOQUE",
    "COMANDI TOUCH",
];
const AUTO: Texts = ["AUTO", "AUTO", "AUTO", "AUTO", "AUTO", "AUTO"];
const DEVELOPER: Texts = [
    "DÉVELOPPEUR",
    "DEVELOPER",
    "ENTWICKLER",
    "DESARROLLADOR",
    "DESENVOLVEDOR",
    "SVILUPPATORE",
];
const LEVEL: Texts = ["NIVEAU", "LEVEL", "LEVEL", "NIVEL", "FASE", "LIVELLO"];
const LIVES: Texts = ["VIES", "LIVES", "LEBEN", "VIDAS", "VIDAS", "VITE"];
const IMMORTAL: Texts = [
    "INVINCIBLE",
    "INVINCIBLE",
    "UNVERWUNDBAR",
    "INVENCIBLE",
    "INVENCÍVEL",
    "INVINCIBILE",
];
const INFORMATION: Texts = [
    "INFORMATIONS",
    "INFORMATION",
    "INFORMATIONEN",
    "INFORMACIÓN",
    "INFORMAÇÃO",
    "INFORMAZIONI",
];
const VERSION: Texts = [
    "VERSION", "VERSION", "VERSION", "VERSIÓN", "VERSÃO", "VERSIONE",
];
const COMMIT: Texts = ["COMMIT", "COMMIT", "COMMIT", "COMMIT", "COMMIT", "COMMIT"];
const BUILT: Texts = [
    "COMPILÉ",
    "BUILT",
    "ERSTELLT",
    "COMPILADO",
    "COMPILADO",
    "COMPILATO",
];
const SYSTEM: Texts = [
    "SYSTÈME", "SYSTEM", "SYSTEM", "SISTEMA", "SISTEMA", "SISTEMA",
];
const CODE: Texts = ["CODE", "CODE", "CODE", "CÓDIGO", "CÓDIGO", "CODICE"];
const GAME: Texts = ["JEU", "GAME", "SPIEL", "JUEGO", "JOGO", "GIOCO"];
const LANGUAGE_TEXT: Texts = [
    "LANGUE", "LANGUAGE", "SPRACHE", "IDIOMA", "IDIOMA", "LINGUA",
];
/// Each language's name in itself, in the game's order (the font has no Ê).
const LANGUAGE_NAMES: Texts = [
    "FRANÇAIS",
    "ENGLISH",
    "DEUTSCH",
    "ESPAÑOL",
    "PORTUGUES",
    "ITALIANO",
];
/// The game's debug switches after immortality: move with Tab, show collision, show enemy
/// types, automatic bonus level.
const SWITCH_TEXTS: [Texts; 4] = [
    [
        "BOUGER AVEC TAB",
        "MOVE WITH TAB",
        "MIT TAB BEWEGEN",
        "MOVER CON TAB",
        "MOVER COM TAB",
        "MUOVI CON TAB",
    ],
    [
        "VOIR LES COLLISIONS",
        "SHOW COLLISION",
        "KOLLISION ZEIGEN",
        "VER COLISIONES",
        "VER COLISÃO",
        "MOSTRA COLLISIONI",
    ],
    [
        "TYPES DES ENNEMIS",
        "SHOW ENEMY TYPES",
        "GEGNERTYPEN ZEIGEN",
        "VER TIPOS ENEMIGOS",
        "VER TIPOS INIMIGOS",
        "MOSTRA TIPI NEMICI",
    ],
    [
        "NIVEAU BONUS AUTO",
        "AUTO BONUS LEVEL",
        "AUTO-BONUSLEVEL",
        "NIVEL BONUS AUTO",
        "FASE BONUS AUTO",
        "LIVELLO BONUS AUTO",
    ],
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

/// `text` in the font's codes.
pub(crate) fn encode(text: &str) -> Vec<u8> {
    font::encode(text)
}

/// Draw `text` (font codes) at (`x`, `y`) of the view, in the last line buffer (the frame
/// rate's label).
pub(crate) fn draw_text(c: &mut Cpu, x: u32, y: u32, text: &[u8]) {
    draw(c, LINES - 1, x, y, text);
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
    // In a wide view the menu is in its middle, drawn over the side pictures too; the level
    // behind it as it stands (no smooth motion).
    wide::set_menu(Some(draw_menu));
    crate::smooth::set_menu(true);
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
                    if options_page(c) {
                        break false;
                    }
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
    crate::smooth::set_menu(false);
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
    /// The game's language (kept, `language`).
    Language,
    Music,
    Effects,
    FullScreen,
    Picture,
    Widescreen,
    Smooth,
    Fps,
    ShowFps,
    FastForward,
    Rewind,
    Rumble,
    Touch,
    Difficulty,
    Developer,
    /// The developer's: the level to go to (a button goes there), the lives, immortality.
    Level,
    Lives,
    Immortal,
    /// The game's other debug switches ([`SWITCH_TEXTS`], `developer::SWITCHES`).
    Switch(usize),
    Information,
    Back,
}

/// The entries in their order (the developer's when on); BACK, the last, stays below the list.
fn entries(developer: bool) -> Vec<Entry> {
    use Entry::*;
    let mut v = vec![Language, Music, Effects];
    // Android, iOS and the Switch: always the whole screen.
    if !cfg!(any(
        target_os = "android",
        target_os = "ios",
        target_os = "horizon"
    )) {
        v.push(FullScreen);
    }
    v.extend([
        Picture,
        Widescreen,
        Smooth,
        Fps,
        ShowFps,
        FastForward,
        Rewind,
        Rumble,
        Touch,
        Difficulty,
        Developer,
    ]);
    if developer {
        v.extend([Level, Lives, Immortal]);
        v.extend((0..developer::SWITCHES.len()).map(Switch));
    }
    v.extend([Information, Back]);
    v
}

/// The entries above BACK shown at once: more scroll (the 200-line screen has room for these
/// between the title and BACK).
const VISIBLE: usize = 7;

/// What the page changes: the program's settings, the game's difficulty and the developer's
/// values.
#[derive(Clone, Debug, PartialEq)]
struct Values {
    settings: Settings,
    /// The game's language (0 to 5, the game's order).
    language: u32,
    difficulty: u32,
    /// The level to go to (0 to 20), the lives, immortality.
    level: u32,
    lives: u32,
    immortal: bool,
    /// The other debug switches (`developer::SWITCHES`).
    switches: [bool; 4],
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
    let round = |x: u32, n: u32| (x as i32 + dir).rem_euclid(n as i32) as u32;
    match e {
        Entry::Music => s.music_volume = step(s.music_volume),
        Entry::Effects => s.effects_volume = step(s.effects_volume),
        Entry::FullScreen => s.fullscreen = !s.fullscreen,
        Entry::Picture => {
            // Smooth, sharp, OmniScale, Super-xBR, MMPX, CRT, round in either direction (the
            // Vita, the Switch: smooth and sharp; CRT only where its shader runs).
            let all: Vec<Scale> = rc_platform::render::OFFERED
                .iter()
                .copied()
                .filter(|&x| rc_platform::render::available(x))
                .collect();
            let i = all.iter().position(|&x| x == s.scale).unwrap_or(0) as u32;
            s.scale = all[round(i, all.len() as u32) as usize];
        }
        Entry::Fps => {
            // Vsync, 30, 60, 90, 120, no limit, round in either direction.
            let all = [rc_platform::render::VSYNC, 1, 2, 3, 4, 0];
            let i = all.iter().position(|&x| x == s.frame_limit).unwrap_or(0) as u32;
            s.frame_limit = all[round(i, all.len() as u32) as usize];
        }
        Entry::Smooth => s.interpolate = !s.interpolate,
        Entry::Widescreen => {
            let all = Widescreen::ALL;
            let i = all.iter().position(|&x| x == s.widescreen).unwrap_or(0) as u32;
            s.widescreen = all[round(i, all.len() as u32) as usize];
        }
        Entry::ShowFps => s.show_fps = !s.show_fps,
        Entry::FastForward => s.fast_forward = !s.fast_forward,
        Entry::Rewind => s.rewind = !s.rewind,
        Entry::Rumble => s.rumble = !s.rumble,
        Entry::Touch => {
            use rc_platform::touch::Mode;
            let all = [Mode::Auto, Mode::On, Mode::Off];
            let i = all.iter().position(|&x| x == s.touch).unwrap_or(0) as u32;
            s.touch = all[round(i, 3) as usize];
        }
        Entry::Developer => s.developer = !s.developer,
        Entry::Difficulty => v.difficulty = round(v.difficulty.min(2), 3),
        Entry::Level => v.level = round(v.level, developer::LEVELS),
        // 0 to 99, as the status bar shows them.
        Entry::Lives => v.lives = round(v.lives.min(99), 100),
        Entry::Immortal => v.immortal = !v.immortal,
        Entry::Language => v.language = round(v.language, 6),
        Entry::Switch(i) => v.switches[i] = !v.switches[i],
        Entry::Information | Entry::Back => {}
    }
}

/// The value shown beside entry `e` (the level's name is the game's, drawn from its texts).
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
            Scale::SuperXbr => SUPER_XBR.to_string(),
            Scale::Mmpx => "MMPX".to_string(),
            Scale::Crt => "CRT".to_string(),
        },
        Entry::Fps => match rc_platform::render::FRAME_LIMITS.get(usize::from(s.frame_limit)) {
            None => "VSYNC".to_string(),
            Some(0) => NO_LIMIT[lang].to_string(),
            Some(f) => f.to_string(),
        },
        Entry::Smooth => on_off(s.interpolate),
        Entry::Widescreen => match s.widescreen {
            Widescreen::Off => OFF[lang].to_string(),
            Widescreen::Window => WINDOW[lang].to_string(),
            w => w.name().to_string(),
        },
        Entry::ShowFps => on_off(s.show_fps),
        Entry::FastForward => on_off(s.fast_forward),
        Entry::Rewind => on_off(s.rewind),
        Entry::Rumble => on_off(s.rumble),
        Entry::Touch => match s.touch {
            rc_platform::touch::Mode::Auto => AUTO[lang].to_string(),
            rc_platform::touch::Mode::On => ON[lang].to_string(),
            rc_platform::touch::Mode::Off => OFF[lang].to_string(),
        },
        Entry::Developer => on_off(s.developer),
        Entry::Difficulty => [EASY, MEDIUM, HARD][v.difficulty.min(2) as usize][lang].to_string(),
        Entry::Lives => format!("{:02}", v.lives.min(99)),
        Entry::Immortal => on_off(v.immortal),
        Entry::Language => LANGUAGE_NAMES[v.language.min(5) as usize].to_string(),
        Entry::Switch(i) => on_off(v.switches[i]),
        Entry::Level | Entry::Information | Entry::Back => String::new(),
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
        Entry::Smooth => SMOOTH_MOTION[lang],
        Entry::ShowFps => SHOW_FPS[lang],
        Entry::FastForward => FAST_FORWARD[lang],
        Entry::Rewind => REWIND[lang],
        Entry::Rumble => RUMBLE[lang],
        Entry::Touch => TOUCH[lang],
        Entry::Difficulty => DIFFICULTY_TEXT[lang],
        Entry::Developer => DEVELOPER[lang],
        Entry::Level => LEVEL[lang],
        Entry::Lives => LIVES[lang],
        Entry::Immortal => IMMORTAL[lang],
        Entry::Language => LANGUAGE_TEXT[lang],
        Entry::Switch(i) => SWITCH_TEXTS[i][lang],
        Entry::Information => INFORMATION[lang],
        Entry::Back => BACK[lang],
    }
}

/// The first entry of the list shown, `first` before, with `chosen` chosen among `count`
/// entries: the list moves only as far as needed to show it (BACK, below the list, moves it
/// not).
fn scrolled(first: usize, chosen: usize, count: usize) -> usize {
    let list = count - 1;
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

/// The options page, until BACK or Esc; the settings applied and kept as they change. True when
/// the menus are to close for the game to go on (a level to go to was chosen).
fn options_page(c: &mut Cpu) -> bool {
    let m = c.mem();
    let mut v = Values {
        settings: settings::current(),
        language: m.ld32(LANGUAGE).min(5),
        difficulty: m.ld32(DIFFICULTY),
        level: m.ld32(developer::LEVEL).min(developer::LEVELS - 1),
        lives: developer::lives(m),
        immortal: m.ld32(developer::IMMORTAL) != 0,
        switches: developer::SWITCHES.map(|a| m.ld32(a) != 0),
    };
    let mut controls = Controls { held: 0xffff };
    let mut chosen = 0usize;
    let mut first = 0usize;
    loop {
        let list = entries(v.settings.developer);
        let (pressed, esc) = controls.read(c);
        if esc {
            break false;
        }
        chosen = chosen.min(list.len() - 1);
        let e = list[chosen];
        if pressed & UP != 0 {
            chosen = chosen.saturating_sub(1);
        }
        if pressed & DOWN != 0 {
            chosen = (chosen + 1).min(list.len() - 1);
        }
        first = scrolled(first, chosen, list.len());
        let dir = if pressed & LEFT != 0 {
            -1
        } else if pressed & (RIGHT | BUTTONS) != 0 {
            1
        } else {
            0
        };
        let button = pressed & BUTTONS != 0;
        if dir != 0 {
            let m = c.mem();
            match e {
                Entry::Back if button => break false,
                Entry::Information if button => {
                    info_page(c);
                    controls.held = 0xffff;
                }
                Entry::Level if button => {
                    developer::go_to(m, v.level);
                    break true;
                }
                Entry::Back | Entry::Information => {}
                Entry::Level => change(&mut v, e, dir),
                Entry::Lives => {
                    change(&mut v, e, dir);
                    developer::set_lives(m, v.lives);
                }
                Entry::Language => {
                    change(&mut v, e, dir);
                    crate::language::set(m, v.language);
                }
                Entry::Immortal => {
                    change(&mut v, e, dir);
                    m.st32(developer::IMMORTAL, u32::from(v.immortal));
                }
                Entry::Switch(i) => {
                    change(&mut v, e, dir);
                    m.st32(developer::SWITCHES[i], u32::from(v.switches[i]));
                }
                Entry::Difficulty => {
                    change(&mut v, e, dir);
                    // Where the game keeps it: in effect at once, read again at its next start.
                    m.st32(DIFFICULTY, v.difficulty);
                    rc_hle::advapi32::set_value(
                        REGISTRY_KEY,
                        "Difficulty",
                        REG_DWORD,
                        &v.difficulty.to_le_bytes(),
                    );
                }
                _ => {
                    change(&mut v, e, dir);
                    settings::apply(&v.settings);
                    settings::save(&v.settings);
                }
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

// --- The information page -----------------------------------------------------------------------

/// What runs the game's code: Rust compiled with the program, the converter's native code
/// (Cranelift) or WebAssembly; the shell says which.
static CODE_KIND: Mutex<&'static str> = Mutex::new("RUST");

pub fn set_code_kind(kind: &'static str) {
    *CODE_KIND.lock().expect("code") = kind;
}

/// The information page's lines (label, value), in the font's letters.
fn info_lines(lang: usize) -> Vec<(&'static str, String)> {
    let arch = std::env::consts::ARCH.replace('_', "-");
    vec![
        (VERSION[lang], env!("CARGO_PKG_VERSION").to_string()),
        (COMMIT[lang], env!("RC_COMMIT").to_ascii_uppercase()),
        (BUILT[lang], env!("RC_BUILD_TIME").to_string()),
        (
            SYSTEM[lang],
            format!("{} {arch}", std::env::consts::OS).to_ascii_uppercase(),
        ),
        (CODE[lang], CODE_KIND.lock().expect("code").to_string()),
        (GAME[lang], "OBELIXW.EXE  CD-MULTI".to_string()),
    ]
}

/// The information page, until a button or Esc.
fn info_page(c: &mut Cpu) {
    let mut controls = Controls { held: 0xffff };
    loop {
        let (pressed, esc) = controls.read(c);
        if esc || pressed & BUTTONS != 0 {
            break;
        }
        let previous = std::mem::replace(&mut *MENU.lock().expect("menu"), Menu::Info);
        call_guest(c, DRAW_SCENE, &[]);
        let shift = wide::menu_shift(c.mem());
        draw_menu(c, shift);
        call_guest(c, PRESENT, &[]);
        *MENU.lock().expect("menu") = previous;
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
    Info,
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
        Menu::Info => Menu::Info,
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
            let all = entries(values.settings.developer);
            let list = all.len() - 1;
            let shown = (first..list.min(first + VISIBLE)).chain([list]);
            for (row, i) in shown.enumerate() {
                let e = all[i];
                let y = 0x40 + 12 * row as u32 + if e == Entry::Back { 8 } else { 0 };
                let x = if e == Entry::Back { 0x88 } else { 0x20 };
                draw(
                    c,
                    1 + 2 * row as u32,
                    at(x, i == chosen),
                    y,
                    &font::encode(label(e, lang)),
                );
                if e == Entry::Level {
                    // The game's own name of the level, in its language (longer: further left).
                    let name = developer::level_name(c.mem(), lang as u32, values.level);
                    draw_at(c, at(0x78, false), y, name);
                    continue;
                }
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
        Menu::Info => {
            let title = font::encode(INFORMATION[lang]);
            draw(c, 0, at(centred(&title), false), 0x2a, &title);
            for (row, (l, v)) in info_lines(lang).into_iter().enumerate() {
                let y = 0x40 + 12 * row as u32;
                draw(c, 1 + 2 * row as u32, at(0x20, false), y, &font::encode(l));
                draw(c, 2 + 2 * row as u32, at(0x68, false), y, &font::encode(&v));
            }
            let back = font::encode(BACK[lang]);
            draw(c, 14, at(0x88, true), 0x40 + 12 * VISIBLE as u32 + 8, &back);
        }
    }
}

pub fn register() {
    hook(PAUSE_MENU, pause_menu);
    // The game has no gamepad button for its pause menu (Esc): a gamepad's Start is Esc in a
    // level, Enter elsewhere (`frame`), on every system (the Switch and the Vita have no
    // keyboard at all).
    rc_platform::pad::set_start_key(0x1c, 0x0d);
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
            SMOOTH_MOTION,
            WIDESCREEN,
            WINDOW,
            DIFFICULTY_TEXT,
            EASY,
            MEDIUM,
            HARD,
            FAST_FORWARD,
            REWIND,
            RUMBLE,
            TOUCH,
            AUTO,
            DEVELOPER,
            LEVEL,
            LIVES,
            IMMORTAL,
            LANGUAGE_TEXT,
            LANGUAGE_NAMES,
            SWITCH_TEXTS[0],
            SWITCH_TEXTS[1],
            SWITCH_TEXTS[2],
            SWITCH_TEXTS[3],
            [SUPER_XBR; 6],
            INFORMATION,
            VERSION,
            COMMIT,
            BUILT,
            SYSTEM,
            CODE,
            GAME,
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
            language: 1,
            difficulty: 1,
            level: 0,
            lives: 3,
            immortal: false,
            switches: [false; 4],
        };
        change(&mut v, Entry::Music, -1);
        assert_eq!(v.settings.music_volume, 0.9);
        for _ in 0..20 {
            change(&mut v, Entry::Music, 1);
        }
        assert_eq!(v.settings.music_volume, 1.0);
        // Vsync by default; back: no limit, then 120; forward again: vsync, 30.
        assert_eq!(value(&v, Entry::Fps, 1), "VSYNC");
        change(&mut v, Entry::Fps, -1);
        assert_eq!(value(&v, Entry::Fps, 1), "NO LIMIT");
        change(&mut v, Entry::Fps, -1);
        assert_eq!(value(&v, Entry::Fps, 1), "120");
        change(&mut v, Entry::Fps, 1);
        change(&mut v, Entry::Fps, 1);
        change(&mut v, Entry::Fps, 1);
        assert_eq!(value(&v, Entry::Fps, 1), "30");
        assert_eq!(value(&v, Entry::Smooth, 1), "ON");
        change(&mut v, Entry::Smooth, 1);
        assert_eq!(value(&v, Entry::Smooth, 1), "OFF");
        change(&mut v, Entry::FullScreen, 1);
        assert_eq!(value(&v, Entry::FullScreen, 1), "ON");
        v.settings.scale = Scale::Smooth;
        change(&mut v, Entry::Picture, -1);
        assert_eq!(value(&v, Entry::Picture, 0), "CRT");
        change(&mut v, Entry::Picture, -1);
        assert_eq!(value(&v, Entry::Picture, 0), "MMPX");
        change(&mut v, Entry::Picture, -1);
        assert_eq!(value(&v, Entry::Picture, 0), "SUPER-XBR");
        change(&mut v, Entry::Picture, -1);
        assert_eq!(value(&v, Entry::Picture, 0), "OMNISCALE");
        change(&mut v, Entry::Picture, 1);
        change(&mut v, Entry::Picture, 1);
        change(&mut v, Entry::Picture, 1);
        change(&mut v, Entry::Picture, 1);
        assert_eq!(value(&v, Entry::Picture, 1), "SMOOTH");
        assert_eq!(value(&v, Entry::Widescreen, 1), "WINDOW");
        v.settings.widescreen = Widescreen::Off;
        change(&mut v, Entry::Widescreen, -1);
        assert_eq!(value(&v, Entry::Widescreen, 1), "WINDOW");
        change(&mut v, Entry::Widescreen, 1);
        change(&mut v, Entry::Widescreen, 1);
        assert_eq!(value(&v, Entry::Widescreen, 1), "16:9");
        change(&mut v, Entry::ShowFps, 1);
        assert_eq!(value(&v, Entry::ShowFps, 1), "ON");
        assert_eq!(value(&v, Entry::Difficulty, 1), "MEDIUM");
        change(&mut v, Entry::Difficulty, 1);
        assert_eq!(value(&v, Entry::Difficulty, 1), "HARD");
        change(&mut v, Entry::Difficulty, 1);
        assert_eq!(
            (v.difficulty, value(&v, Entry::Difficulty, 1)),
            (0, "EASY".into())
        );
        change(&mut v, Entry::Difficulty, -1);
        assert_eq!(v.difficulty, 2);
        change(&mut v, Entry::Level, -1);
        assert_eq!(v.level, 20);
        change(&mut v, Entry::Level, 1);
        assert_eq!(v.level, 0);
        change(&mut v, Entry::Lives, 1);
        assert_eq!(value(&v, Entry::Lives, 1), "04");
        change(&mut v, Entry::Rewind, 1);
        assert_eq!(value(&v, Entry::Rewind, 1), "ON");
        assert_eq!(value(&v, Entry::FastForward, 1), "ON");
        assert_eq!(value(&v, Entry::Touch, 1), "AUTO");
        change(&mut v, Entry::Touch, -1);
        assert_eq!(value(&v, Entry::Touch, 1), "OFF");
    }

    #[test]
    fn the_developers_entries_come_with_the_setting() {
        let plain = entries(false);
        let dev = entries(true);
        assert!(!plain.contains(&Entry::Level));
        // The level, the lives, immortality and the four other switches.
        assert_eq!(dev.len(), plain.len() + 3 + 4);
        assert!(dev.contains(&Entry::Switch(3)) && !plain.contains(&Entry::Switch(0)));
        assert_eq!(*dev.last().unwrap(), Entry::Back);
        assert_eq!(dev[dev.len() - 2], Entry::Information);
    }

    #[test]
    fn the_information_page_is_in_the_font() {
        for lang in 0..6 {
            for (l, v) in info_lines(lang) {
                for t in [l.to_string(), v] {
                    let e = font::encode(&t);
                    for (a, b) in t.chars().zip(&e) {
                        assert!(a == ' ' || *b != b' ', "{t:?}: {a:?} not in the font");
                    }
                    assert!(e.len() <= 26, "{t:?} is too long");
                }
            }
        }
    }

    #[test]
    fn the_list_scrolls_as_far_as_needed() {
        for developer in [false, true] {
            let count = entries(developer).len();
            let list = count - 1;
            let top = list.saturating_sub(VISIBLE);
            // Down to the list's end: the chosen entry always shown.
            let mut first = 0;
            for chosen in 0..list {
                first = scrolled(first, chosen, count);
                assert!(first <= chosen && chosen < first + VISIBLE);
            }
            assert_eq!(first, top);
            // BACK keeps the list where it is; up again scrolls back.
            assert_eq!(scrolled(first, list, count), first);
            assert_eq!(scrolled(first, 0, count), 0);
        }
    }
}
