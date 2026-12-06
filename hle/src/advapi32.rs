// SPDX-License-Identifier: MIT
//! advapi32: the registry, as far as the game uses it (`RegCreateKeyExA`, `RegOpenKeyA`,
//! `RegQueryValueExA`, `RegSetValueExA`, `RegCloseKey`). The game keeps its settings there
//! (controls, sound, difficulty, joystick buttons).
//!
//! Keys and values live in memory and in `registry.txt` in the user directory, read at the first
//! access and written after every change. One key per section (`[HKEY_CURRENT_USER\Software\…]`),
//! one value per line (`"name"=type:hex bytes`). Only what the game writes is there: a key opened
//! before it was created is not found, as on a fresh Windows.

#![allow(non_snake_case)]

use rc_runtime::cpu::Cpu;
use rc_runtime::host;
use rc_runtime::imports::{self, ret_stdcall};
use std::collections::BTreeMap;
use std::sync::Mutex;

const ERROR_SUCCESS: u32 = 0;
const ERROR_FILE_NOT_FOUND: u32 = 2;
const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_MORE_DATA: u32 = 234;

/// The predefined keys' handles and names.
const ROOTS: [(u32, &str); 5] = [
    (0x8000_0000, "HKEY_CLASSES_ROOT"),
    (0x8000_0001, "HKEY_CURRENT_USER"),
    (0x8000_0002, "HKEY_LOCAL_MACHINE"),
    (0x8000_0003, "HKEY_USERS"),
    (0x8000_0005, "HKEY_CURRENT_CONFIG"),
];

/// Handles of opened keys: `KEY_BASE + 4 * n`.
const KEY_BASE: u32 = 0x0005_0000;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Value {
    /// The name as the game wrote it (looked up case-insensitively).
    name: String,
    kind: u32,
    data: Vec<u8>,
}

#[derive(Default)]
struct Registry {
    loaded: bool,
    /// Key path (upper case) → its name as written and its values (by upper-case name).
    keys: BTreeMap<String, (String, BTreeMap<String, Value>)>,
    /// Opened keys: handle → key path (upper case).
    open: BTreeMap<u32, String>,
    next: u32,
}

static REG: Mutex<Option<Registry>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut Registry) -> R) -> R {
    let mut g = REG.lock().expect("registry");
    let r = g.get_or_insert_with(Registry::default);
    if !r.loaded {
        r.loaded = true;
        if let Some(text) = file().and_then(|p| host::read_to_string(&p)) {
            parse(r, &text);
        }
    }
    f(r)
}

fn file() -> Option<std::path::PathBuf> {
    rc_runtime::vfs::get()
        .user_dir
        .map(|d| d.join("registry.txt"))
}

fn save(r: &Registry) {
    let Some(p) = file() else {
        return;
    };
    let text = render(r);
    let how = host::Open {
        write: true,
        create: true,
        truncate: true,
        ..host::Open::default()
    };
    let ok = host::File::open(&p, how).and_then(|mut f| f.write_all(text.as_bytes()));
    if let Err(e) = ok {
        rc_runtime::log!("[advapi32] {}: {e}", p.display());
    }
}

fn render(r: &Registry) -> String {
    let mut out = String::from("; The game's registry (AsterixObelixRecomp)\n");
    for (name, values) in r.keys.values() {
        out.push_str(&format!("\n[{name}]\n"));
        for v in values.values() {
            let hex: String = v.data.iter().map(|b| format!("{b:02x}")).collect();
            out.push_str(&format!("\"{}\"={}:{hex}\n", v.name, v.kind));
        }
    }
    out
}

fn parse(r: &mut Registry, text: &str) {
    let mut key: Option<String> = None;
    for line in text.lines().map(str::trim) {
        if let Some(k) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            r.keys
                .entry(k.to_ascii_uppercase())
                .or_insert_with(|| (k.to_string(), BTreeMap::new()));
            key = Some(k.to_ascii_uppercase());
        } else if let (Some(k), Some(rest)) = (&key, line.strip_prefix('"')) {
            let Some((name, rest)) = rest.split_once("\"=") else {
                continue;
            };
            let Some((kind, hex)) = rest.split_once(':') else {
                continue;
            };
            let data: Option<Vec<u8>> = (0..hex.len() / 2)
                .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok())
                .collect();
            if let (Ok(kind), Some(data)) = (kind.parse(), data) {
                if let Some((_, values)) = r.keys.get_mut(k) {
                    values.insert(
                        name.to_ascii_uppercase(),
                        Value {
                            name: name.to_string(),
                            kind,
                            data,
                        },
                    );
                }
            }
        }
    }
}

/// The full path of `sub` below the key `h` (upper-case form, as written), if `h` is a key.
fn path_of(r: &Registry, h: u32, sub: &str) -> Option<(String, String)> {
    let base = match ROOTS.iter().find(|x| x.0 == h) {
        Some((_, name)) => name.to_string(),
        None => r.keys.get(r.open.get(&h)?)?.0.clone(),
    };
    let sub = sub.trim_matches('\\');
    let full = if sub.is_empty() {
        base
    } else {
        format!("{base}\\{sub}")
    };
    Some((full.to_ascii_uppercase(), full))
}

fn open_handle(r: &mut Registry, key: String) -> u32 {
    let h = KEY_BASE + 4 * r.next;
    r.next += 1;
    r.open.insert(h, key);
    h
}

fn str_arg(c: &Cpu, n: u32) -> String {
    let p = c.arg(n);
    if p == 0 {
        String::new()
    } else {
        crate::codepage::decode(&c.mem().cstr(p, 1024))
    }
}

/// `RegCreateKeyExA(key, sub, reserved, class, options, sam, security, result, disposition)`.
fn RegCreateKeyExA(c: &mut Cpu) {
    let m = c.mem();
    let (h, sub, out, disp) = (c.arg(0), str_arg(c, 1), c.arg(7), c.arg(8));
    let r = with(|r| {
        let (key, name) = path_of(r, h, &sub)?;
        let existed = r.keys.contains_key(&key);
        if !existed {
            r.keys.insert(key.clone(), (name, BTreeMap::new()));
            save(r);
        }
        Some((open_handle(r, key), existed))
    });
    match r {
        Some((hk, existed)) => {
            m.st32(out, hk);
            if disp != 0 {
                m.st32(disp, if existed { 2 } else { 1 });
            }
            ret_stdcall(c, ERROR_SUCCESS, 9);
        }
        None => ret_stdcall(c, ERROR_INVALID_HANDLE, 9),
    }
}

/// `RegOpenKeyA(key, sub, result)`.
fn RegOpenKeyA(c: &mut Cpu) {
    let m = c.mem();
    let (h, sub, out) = (c.arg(0), str_arg(c, 1), c.arg(2));
    let r = with(|r| {
        let (key, _) = path_of(r, h, &sub).ok_or(ERROR_INVALID_HANDLE)?;
        let is_root = sub.trim_matches('\\').is_empty() && ROOTS.iter().any(|x| x.0 == h);
        if !is_root && !r.keys.contains_key(&key) {
            return Err(ERROR_FILE_NOT_FOUND);
        }
        Ok(open_handle(r, key))
    });
    match r {
        Ok(hk) => {
            m.st32(out, hk);
            ret_stdcall(c, ERROR_SUCCESS, 3);
        }
        Err(e) => ret_stdcall(c, e, 3),
    }
}

fn RegCloseKey(c: &mut Cpu) {
    let h = c.arg(0);
    let ok = with(|r| r.open.remove(&h).is_some()) || ROOTS.iter().any(|x| x.0 == h);
    ret_stdcall(
        c,
        if ok {
            ERROR_SUCCESS
        } else {
            ERROR_INVALID_HANDLE
        },
        1,
    );
}

/// `RegQueryValueExA(key, name, reserved, type, data, size)`.
fn RegQueryValueExA(c: &mut Cpu) {
    let m = c.mem();
    let (h, name, ty, data, size) = (c.arg(0), str_arg(c, 1), c.arg(3), c.arg(4), c.arg(5));
    let v = with(|r| {
        let (key, _) = path_of(r, h, "").ok_or(ERROR_INVALID_HANDLE)?;
        r.keys
            .get(&key)
            .and_then(|(_, values)| values.get(&name.to_ascii_uppercase()))
            .cloned()
            .ok_or(ERROR_FILE_NOT_FOUND)
    });
    let v = match v {
        Ok(v) => v,
        Err(e) => return ret_stdcall(c, e, 6),
    };
    if ty != 0 {
        m.st32(ty, v.kind);
    }
    let n = v.data.len() as u32;
    let mut r = ERROR_SUCCESS;
    if size != 0 {
        let cap = m.ld32(size);
        if data != 0 {
            if cap < n {
                r = ERROR_MORE_DATA;
            } else {
                m.write(data, &v.data);
            }
        }
        m.st32(size, n);
    }
    ret_stdcall(c, r, 6);
}

/// `RegSetValueExA(key, name, reserved, type, data, size)`.
fn RegSetValueExA(c: &mut Cpu) {
    let m = c.mem();
    let (h, name, kind, data, size) = (c.arg(0), str_arg(c, 1), c.arg(3), c.arg(4), c.arg(5));
    let mut bytes = vec![0u8; size.min(1 << 20) as usize];
    m.read(data, &mut bytes);
    let r = with(|r| {
        let (key, _) = path_of(r, h, "").ok_or(ERROR_INVALID_HANDLE)?;
        let (_, values) = r.keys.get_mut(&key).ok_or(ERROR_FILE_NOT_FOUND)?;
        let v = Value {
            name: name.clone(),
            kind,
            data: bytes,
        };
        if values.get(&name.to_ascii_uppercase()) != Some(&v) {
            values.insert(name.to_ascii_uppercase(), v);
            save(r);
        }
        Ok(())
    });
    ret_stdcall(c, r.err().unwrap_or(ERROR_SUCCESS), 6);
}

/// Set value `name` of key `key` (its full path, `HKEY_CURRENT_USER\\…`), the key made if it is
/// not there, and keep it in the file: a setting the program changes for the game (the pause
/// menu's difficulty), read by the game at its next start as if it had written it.
pub fn set_value(key: &str, name: &str, kind: u32, data: &[u8]) {
    with(|r| {
        let (_, values) = r
            .keys
            .entry(key.to_ascii_uppercase())
            .or_insert_with(|| (key.to_string(), BTreeMap::new()));
        let v = Value {
            name: name.to_string(),
            kind,
            data: data.to_vec(),
        };
        if values.get(&name.to_ascii_uppercase()) != Some(&v) {
            values.insert(name.to_ascii_uppercase(), v);
            save(r);
        }
    });
}

/// Value `name` of key `key` (as [`set_value`]), if it is there.
pub fn value(key: &str, name: &str) -> Option<Vec<u8>> {
    with(|r| {
        let (_, values) = r.keys.get(&key.to_ascii_uppercase())?;
        Some(values.get(&name.to_ascii_uppercase())?.data.clone())
    })
}

pub fn register() {
    imports::register(
        "advapi32.dll",
        &[
            (
                "RegCreateKeyExA",
                RegCreateKeyExA as rc_runtime::dispatch::GuestFn,
            ),
            ("RegOpenKeyA", RegOpenKeyA),
            ("RegCloseKey", RegCloseKey),
            ("RegQueryValueExA", RegQueryValueExA),
            ("RegSetValueExA", RegSetValueExA),
        ],
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_round_trips() {
        let mut r = Registry::default();
        let mut values = BTreeMap::new();
        values.insert(
            "SOUND".to_string(),
            Value {
                name: "Sound".into(),
                kind: 4,
                data: vec![1, 0, 0, 0],
            },
        );
        r.keys.insert(
            "HKEY_CURRENT_USER\\SOFTWARE\\X".into(),
            ("HKEY_CURRENT_USER\\Software\\X".into(), values),
        );
        let text = render(&r);
        assert!(text.contains("[HKEY_CURRENT_USER\\Software\\X]\n\"Sound\"=4:01000000\n"));
        let mut back = Registry::default();
        parse(&mut back, &text);
        assert_eq!(back.keys, r.keys);
    }

    #[test]
    fn a_value_set_by_the_program_is_read_back() {
        let key = "HKEY_CURRENT_USER\\Software\\Test & Set";
        assert_eq!(value(key, "Difficulty"), None);
        set_value(key, "Difficulty", 4, &[2, 0, 0, 0]);
        assert_eq!(
            value(&key.to_lowercase(), "DIFFICULTY"),
            Some(vec![2, 0, 0, 0])
        );
    }

    #[test]
    fn paths_are_found_case_insensitively() {
        let mut r = Registry::default();
        let (key, name) = path_of(&r, 0x8000_0001, "Software\\Infogrames\\").unwrap();
        assert_eq!(key, "HKEY_CURRENT_USER\\SOFTWARE\\INFOGRAMES");
        assert_eq!(name, "HKEY_CURRENT_USER\\Software\\Infogrames");
        r.keys.insert(key.clone(), (name, BTreeMap::new()));
        let h = open_handle(&mut r, key.clone());
        assert_eq!(
            path_of(&r, h, "Asterix").unwrap().0,
            format!("{key}\\ASTERIX")
        );
        assert!(path_of(&r, 0x1234, "").is_none());
    }
}
