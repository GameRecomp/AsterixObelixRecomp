// SPDX-License-Identifier: MIT
//! user32: the one game window, its message queue, the cursor (taken over from TechnoMageRecomp;
//! menus and dialogs follow with M4). Input reaches the queue from the platform layer
//! (`post_input`).

#![allow(non_snake_case)]

use rc_runtime::cpu::Cpu;
use rc_runtime::dispatch::call_guest;
use rc_runtime::imports::{self, ret_stdcall};
use std::collections::VecDeque;
use std::sync::Mutex;

pub const WM_CREATE: u32 = 0x0001;
pub const WM_DESTROY: u32 = 0x0002;
pub const WM_SIZE: u32 = 0x0005;
pub const WM_ACTIVATE: u32 = 0x0006;
pub const WM_SETFOCUS: u32 = 0x0007;
pub const WM_PAINT: u32 = 0x000f;
pub const WM_CLOSE: u32 = 0x0010;
pub const WM_QUIT: u32 = 0x0012;
pub const WM_ACTIVATEAPP: u32 = 0x001c;
pub const WM_SETCURSOR: u32 = 0x0020;
pub const WM_KEYDOWN: u32 = 0x0100;
pub const WM_KEYUP: u32 = 0x0101;
pub const WM_CHAR: u32 = 0x0102;
pub const WM_MOUSEMOVE: u32 = 0x0200;
pub const WM_LBUTTONDOWN: u32 = 0x0201;
pub const WM_LBUTTONUP: u32 = 0x0202;
pub const WM_RBUTTONDOWN: u32 = 0x0204;
pub const WM_RBUTTONUP: u32 = 0x0205;

const HWND: u32 = 0x0001_0010;
const HDC: u32 = 0x0002_0010;

#[derive(Debug, Clone, Copy)]
pub struct Msg {
    pub hwnd: u32,
    pub msg: u32,
    pub wparam: u32,
    pub lparam: u32,
}

struct State {
    /// Registered classes: (name, window procedure).
    classes: Vec<(String, u32)>,
    wndproc: u32,
    window: bool,
    width: u32,
    height: u32,
    queue: VecDeque<Msg>,
    cursor: (i32, i32),
    cursor_shown: i32,
    capture: bool,
    /// Child windows (a status bar): their class names; handle `CHILD_BASE + 4 * index`.
    children: Vec<String>,
    /// Menus: their items (id, text, checked); handle `MENU_BASE + 4 * index`.
    menus: Vec<Vec<(u32, String, bool)>>,
    /// The game window's menu (a handle), 0 for none.
    menu: u32,
}

static STATE: Mutex<State> = Mutex::new(State {
    classes: Vec::new(),
    wndproc: 0,
    window: false,
    width: 640,
    height: 480,
    queue: VecDeque::new(),
    cursor: (320, 240),
    cursor_shown: 0,
    capture: false,
    children: Vec::new(),
    menus: Vec::new(),
    menu: 0,
});

const CHILD_BASE: u32 = 0x0001_1000;
const MENU_BASE: u32 = 0x0003_0000;

fn st() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().expect("user32")
}

/// Input from the platform: queued for the game's message loop.
pub fn post_input(m: Msg) {
    let mut s = st();
    if m.msg == WM_MOUSEMOVE {
        s.cursor = (
            (m.lparam & 0xffff) as i16 as i32,
            (m.lparam >> 16) as i16 as i32,
        );
    }
    s.queue.push_back(m);
}

/// The pointer's position in the game's frame.
pub fn cursor() -> (i32, i32) {
    st().cursor
}

/// The game window's procedure, 0 before `CreateWindowExA`.
pub fn wndproc() -> u32 {
    st().wndproc
}

/// The size the game asked its window to be.
pub fn window_size() -> (u32, u32) {
    let s = st();
    (s.width, s.height)
}

fn send(c: &mut Cpu, msg: u32, wparam: u32, lparam: u32) -> u32 {
    let proc_ = st().wndproc;
    if proc_ == 0 {
        return 0;
    }
    call_guest(c, proc_, &[HWND, msg, wparam, lparam])
}

fn class_name(c: &Cpu, p: u32) -> String {
    if p < 0x10000 {
        format!("#{p}")
    } else {
        String::from_utf8_lossy(&c.mem().cstr(p, 256)).into_owned()
    }
}

fn RegisterClassA(c: &mut Cpu) {
    let m = c.mem();
    let wc = c.arg(0);
    let proc_ = m.ld32(wc + 4);
    let name = class_name(c, m.ld32(wc + 36));
    st().classes.push((name, proc_));
    ret_stdcall(c, 0xc001, 1);
}

fn RegisterClassExA(c: &mut Cpu) {
    let m = c.mem();
    let wc = c.arg(0);
    let proc_ = m.ld32(wc + 8);
    let name = class_name(c, m.ld32(wc + 40));
    st().classes.push((name, proc_));
    ret_stdcall(c, 0xc002, 1);
}

fn UnregisterClassA(c: &mut Cpu) {
    ret_stdcall(c, 1, 2);
}

fn CreateWindowExA(c: &mut Cpu) {
    let name = class_name(c, c.arg(1));
    let (style, w, h, parent) = (c.arg(3), c.arg(6), c.arg(7), c.arg(8));
    if rc_runtime::host::env("RC_TRACE").is_some_and(|v| v.contains("windows")) {
        rc_runtime::log!(
            "[user32] CreateWindowEx {name:?} style {style:#x} at {},{} size {w}x{h} parent {parent:#x}",
            c.arg(4) as i32,
            c.arg(5) as i32
        );
    }
    const WS_CHILD: u32 = 0x4000_0000;
    if style & WS_CHILD != 0 || parent != 0 {
        // A child (the status bar): a handle of its own, nothing drawn.
        let h = {
            let mut s = st();
            s.children.push(name);
            CHILD_BASE + 4 * (s.children.len() as u32 - 1)
        };
        return ret_stdcall(c, h, 12);
    }
    {
        let mut s = st();
        let proc_ = s
            .classes
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(&name))
            .map(|x| x.1)
            .unwrap_or(0);
        s.wndproc = proc_;
        s.window = true;
        if w > 0 && w < 0x8000 && h > 0 && h < 0x8000 {
            s.width = w;
            s.height = h;
        }
    }
    send(c, WM_CREATE, 0, 0);
    ret_stdcall(c, HWND, 12);
}

fn DestroyWindow(c: &mut Cpu) {
    send(c, WM_DESTROY, 0, 0);
    st().window = false;
    ret_stdcall(c, 1, 1);
}

fn DefWindowProcA(c: &mut Cpu) {
    let msg = c.arg(1);
    let r = match msg {
        WM_CLOSE => {
            send(c, WM_DESTROY, 0, 0);
            0
        }
        WM_SETCURSOR => 1,
        _ => 0,
    };
    ret_stdcall(c, r, 4);
}

fn PeekMessageA(c: &mut Cpu) {
    let m = c.mem();
    let (out, remove) = (c.arg(0), c.arg(4));
    crate::yield_point(c);
    let msg = {
        let mut s = st();
        if remove & 1 != 0 {
            s.queue.pop_front()
        } else {
            s.queue.front().copied()
        }
    };
    let r = match msg {
        Some(x) => {
            let (cx, cy) = st().cursor;
            let t = rc_runtime::clock::ticks_ms() as u32;
            for (i, v) in [x.hwnd, x.msg, x.wparam, x.lparam, t, cx as u32, cy as u32]
                .iter()
                .enumerate()
            {
                m.st32(out + 4 * i as u32, *v);
            }
            1
        }
        None => 0,
    };
    ret_stdcall(c, r, 5);
}

fn TranslateMessage(c: &mut Cpu) {
    ret_stdcall(c, 0, 1);
}

fn DispatchMessageA(c: &mut Cpu) {
    let m = c.mem();
    let p = c.arg(0);
    let (msg, wparam, lparam) = (m.ld32(p + 4), m.ld32(p + 8), m.ld32(p + 12));
    let r = send(c, msg, wparam, lparam);
    ret_stdcall(c, r, 1);
}

fn SendMessageA(c: &mut Cpu) {
    let (msg, wparam, lparam) = (c.arg(1), c.arg(2), c.arg(3));
    let r = send(c, msg, wparam, lparam);
    ret_stdcall(c, r, 4);
}

fn PostMessageA(c: &mut Cpu) {
    let (hwnd, msg, wparam, lparam) = (c.arg(0), c.arg(1), c.arg(2), c.arg(3));
    st().queue.push_back(Msg {
        hwnd,
        msg,
        wparam,
        lparam,
    });
    ret_stdcall(c, 1, 4);
}

fn PostQuitMessage(c: &mut Cpu) {
    let code = c.arg(0);
    st().queue.push_back(Msg {
        hwnd: 0,
        msg: WM_QUIT,
        wparam: code,
        lparam: 0,
    });
    ret_stdcall(c, 0, 1);
}

fn MessageBoxA(c: &mut Cpu) {
    let m = c.mem();
    let text = crate::codepage::decode(&m.cstr(c.arg(1), 4096));
    let caption = crate::codepage::decode(&m.cstr(c.arg(2), 256));
    rc_runtime::log!("[user32] MessageBox \"{caption}\": {text}");
    ret_stdcall(c, 1, 4); // IDOK
}

fn GetSystemMetrics(c: &mut Cpu) {
    let r = match c.arg(0) {
        0 => 1024, // SM_CXSCREEN
        1 => 768,  // SM_CYSCREEN
        _ => 0,
    };
    ret_stdcall(c, r, 1);
}

fn AdjustWindowRect(c: &mut Cpu) {
    ret_stdcall(c, 1, 3);
}

fn SetWindowPos(c: &mut Cpu) {
    let (w, h, flags) = (c.arg(4), c.arg(5), c.arg(6));
    if flags & 1 == 0 && w > 0 && h > 0 && w < 0x8000 && h < 0x8000 {
        let mut s = st();
        s.width = w;
        s.height = h;
    }
    ret_stdcall(c, 1, 7);
}

fn UpdateWindow(c: &mut Cpu) {
    ret_stdcall(c, 1, 1);
}

fn SetFocus(c: &mut Cpu) {
    ret_stdcall(c, HWND, 1);
}

fn GetActiveWindow(c: &mut Cpu) {
    let w = if st().window { HWND } else { 0 };
    ret_stdcall(c, w, 0);
}

fn SetCapture(c: &mut Cpu) {
    st().capture = true;
    ret_stdcall(c, 0, 1);
}

fn ReleaseCapture(c: &mut Cpu) {
    st().capture = false;
    ret_stdcall(c, 1, 0);
}

fn ShowCursor(c: &mut Cpu) {
    let show = c.arg(0) != 0;
    let n = {
        let mut s = st();
        s.cursor_shown += if show { 1 } else { -1 };
        s.cursor_shown
    };
    ret_stdcall(c, n as u32, 1);
}

fn SetCursor(c: &mut Cpu) {
    ret_stdcall(c, 0x0003_0010, 1);
}

fn LoadCursorA(c: &mut Cpu) {
    ret_stdcall(c, 0x0003_0010, 2);
}

fn LoadIconA(c: &mut Cpu) {
    ret_stdcall(c, 0x0003_0020, 2);
}

fn GetCursorPos(c: &mut Cpu) {
    let p = c.arg(0);
    let (x, y) = st().cursor;
    let m = c.mem();
    m.st32(p, x as u32);
    m.st32(p + 4, y as u32);
    ret_stdcall(c, 1, 1);
}

fn SetCursorPos(c: &mut Cpu) {
    let (x, y) = (c.arg(0) as i32, c.arg(1) as i32);
    st().cursor = (x, y);
    ret_stdcall(c, 1, 2);
}

fn ClientToScreen(c: &mut Cpu) {
    ret_stdcall(c, 1, 2);
}

/// Virtual-key ↔ scan code for the keys a game asks about (US layout).
fn MapVirtualKeyA(c: &mut Cpu) {
    const SCAN: &[(u32, u32)] = &[
        (0x1b, 0x01),
        (0x08, 0x0e),
        (0x09, 0x0f),
        (0x0d, 0x1c),
        (0x11, 0x1d),
        (0x10, 0x2a),
        (0x12, 0x38),
        (0x20, 0x39),
        (0x25, 0x4b),
        (0x26, 0x48),
        (0x27, 0x4d),
        (0x28, 0x50),
        (0x70, 0x3b),
        (0x71, 0x3c),
        (0x72, 0x3d),
        (0x73, 0x3e),
        (0x74, 0x3f),
        (0x75, 0x40),
        (0x76, 0x41),
        (0x77, 0x42),
        (0x78, 0x43),
        (0x79, 0x44),
        (0x7a, 0x57),
        (0x7b, 0x58),
        (0x31, 0x02),
        (0x32, 0x03),
        (0x33, 0x04),
        (0x34, 0x05),
        (0x35, 0x06),
        (0x36, 0x07),
        (0x37, 0x08),
        (0x38, 0x09),
        (0x39, 0x0a),
        (0x30, 0x0b),
        (0x51, 0x10),
        (0x57, 0x11),
        (0x45, 0x12),
        (0x52, 0x13),
        (0x54, 0x14),
        (0x59, 0x15),
        (0x55, 0x16),
        (0x49, 0x17),
        (0x4f, 0x18),
        (0x50, 0x19),
        (0x41, 0x1e),
        (0x53, 0x1f),
        (0x44, 0x20),
        (0x46, 0x21),
        (0x47, 0x22),
        (0x48, 0x23),
        (0x4a, 0x24),
        (0x4b, 0x25),
        (0x4c, 0x26),
        (0x5a, 0x2c),
        (0x58, 0x2d),
        (0x43, 0x2e),
        (0x56, 0x2f),
        (0x42, 0x30),
        (0x4e, 0x31),
        (0x4d, 0x32),
    ];
    let (code, kind) = (c.arg(0), c.arg(1));
    let r = match kind {
        0 => SCAN.iter().find(|e| e.0 == code).map_or(0, |e| e.1),
        1 | 3 => SCAN.iter().find(|e| e.1 == code).map_or(0, |e| e.0),
        2 => match code {
            0x30..=0x39 | 0x41..=0x5a => code,
            0x20 => 0x20,
            _ => 0,
        },
        _ => 0,
    };
    ret_stdcall(c, r, 2);
}

fn GetDC(c: &mut Cpu) {
    ret_stdcall(c, HDC, 1);
}

fn ReleaseDC(c: &mut Cpu) {
    ret_stdcall(c, 1, 2);
}

fn BeginPaint(c: &mut Cpu) {
    let m = c.mem();
    let ps = c.arg(1);
    for i in 0..64 {
        m.st8(ps + i, 0);
    }
    m.st32(ps, HDC);
    ret_stdcall(c, HDC, 2);
}

fn EndPaint(c: &mut Cpu) {
    ret_stdcall(c, 1, 2);
}

fn IsWindowVisible(c: &mut Cpu) {
    let v = u32::from(st().window);
    ret_stdcall(c, v, 1);
}

/// The rectangle of window `hwnd`: the game window's size; a child (the status bar, which is not
/// drawn) as a line of no height at the window's bottom edge, so the window's client area is
/// the game's picture alone.
fn put_rect(c: &Cpu, hwnd: u32, p: u32) {
    let (w, h) = window_size();
    let (top, bottom) = if hwnd == HWND { (0, h) } else { (h, h) };
    let m = c.mem();
    m.st32(p, 0);
    m.st32(p + 4, top);
    m.st32(p + 8, w);
    m.st32(p + 12, bottom);
}

fn GetClientRect(c: &mut Cpu) {
    put_rect(c, c.arg(0), c.arg(1));
    ret_stdcall(c, 1, 2);
}

fn GetWindowRect(c: &mut Cpu) {
    put_rect(c, c.arg(0), c.arg(1));
    ret_stdcall(c, 1, 2);
}

fn GetClassLongA(c: &mut Cpu) {
    ret_stdcall(c, 0, 2);
}

fn GetWindowLongA(c: &mut Cpu) {
    if c.arg(0) != HWND {
        return ret_stdcall(c, 0, 2);
    }
    let r = match c.arg(1) as i32 {
        -4 => st().wndproc,               // GWL_WNDPROC
        -16 => 0x1000_0000 | 0x8000_0000, // GWL_STYLE: WS_VISIBLE | WS_POPUP
        _ => 0,
    };
    ret_stdcall(c, r, 2);
}

fn ChangeDisplaySettingsA(c: &mut Cpu) {
    ret_stdcall(c, 0, 2); // DISP_CHANGE_SUCCESSFUL
}

fn GetWindowThreadProcessId(c: &mut Cpu) {
    let p = c.arg(1);
    if p != 0 {
        c.mem().st32(p, 1);
    }
    ret_stdcall(c, 1, 2);
}

fn GetWindow(c: &mut Cpu) {
    ret_stdcall(c, 0, 2);
}

fn GetTopWindow(c: &mut Cpu) {
    let w = if st().window { HWND } else { 0 };
    ret_stdcall(c, w, 1);
}

fn ScreenToClient(c: &mut Cpu) {
    ret_stdcall(c, 1, 2);
}

fn SetWindowLongA(c: &mut Cpu) {
    let (hwnd, index, value) = (c.arg(0), c.arg(1) as i32, c.arg(2));
    let old = if hwnd == HWND && index == -4 {
        // GWL_WNDPROC: the game subclasses its window.
        std::mem::replace(&mut st().wndproc, value)
    } else {
        0
    };
    ret_stdcall(c, old, 3);
}

fn CallWindowProcA(c: &mut Cpu) {
    let (proc_, hwnd, msg, wparam, lparam) = (c.arg(0), c.arg(1), c.arg(2), c.arg(3), c.arg(4));
    let r = if proc_ != 0 {
        call_guest(c, proc_, &[hwnd, msg, wparam, lparam])
    } else {
        0
    };
    ret_stdcall(c, r, 5);
}

fn FindWindowA(c: &mut Cpu) {
    // No other instance of the game runs.
    ret_stdcall(c, 0, 2);
}

fn ShowWindow(c: &mut Cpu) {
    let was = st().window;
    ret_stdcall(c, u32::from(was), 2);
}

fn MoveWindow(c: &mut Cpu) {
    let (hwnd, w, h) = (c.arg(0), c.arg(3), c.arg(4));
    if rc_runtime::host::env("RC_TRACE").is_some_and(|v| v.contains("windows")) {
        rc_runtime::log!(
            "[user32] MoveWindow {hwnd:#x} to {},{} size {w}x{h}",
            c.arg(1) as i32,
            c.arg(2) as i32
        );
    }
    if hwnd == HWND && w > 0 && h > 0 && w < 0x8000 && h < 0x8000 {
        let mut s = st();
        s.width = w;
        s.height = h;
    }
    ret_stdcall(c, 1, 6);
}

fn EnableWindow(c: &mut Cpu) {
    ret_stdcall(c, 0, 2);
}

fn WaitMessage(c: &mut Cpu) {
    // Give way until input or a message arrives (the other threads run meanwhile).
    for _ in 0..100 {
        if !st().queue.is_empty() {
            break;
        }
        crate::yield_point(c);
        rc_runtime::threads::sleep_ms(1);
    }
    ret_stdcall(c, 1, 0);
}

fn SystemParametersInfoA(c: &mut Cpu) {
    let (action, param) = (c.arg(0), c.arg(2));
    const SPI_GETWORKAREA: u32 = 0x30;
    if action == SPI_GETWORKAREA && param != 0 {
        let m = c.mem();
        for (i, v) in [0, 0, 1024, 768].into_iter().enumerate() {
            m.st32(param + 4 * i as u32, v);
        }
    } else if param != 0 && action & 0xff00 == 0 {
        // A query of a flag or a count: 0.
        c.mem().st32(param, 0);
    }
    ret_stdcall(c, 1, 4);
}

fn OffsetRect(c: &mut Cpu) {
    let m = c.mem();
    let (r, dx, dy) = (c.arg(0), c.arg(1), c.arg(2));
    for (i, d) in [dx, dy, dx, dy].into_iter().enumerate() {
        let a = r + 4 * i as u32;
        m.st32(a, m.ld32(a).wrapping_add(d));
    }
    ret_stdcall(c, 1, 3);
}

fn LoadBitmapA(c: &mut Cpu) {
    // Bitmaps for the dialogs, which are not shown: a dummy handle.
    ret_stdcall(c, 0x0004_0010, 2);
}

// --- the window's menu --------------------------------------------------------------------------
//
// The game builds a menu for its window (settings, about, quit). There is no window frame to
// show it in: the items are kept, so the shell can offer them, and the game's calls succeed.

fn menu_index(h: u32) -> Option<usize> {
    h.checked_sub(MENU_BASE)
        .filter(|d| d % 4 == 0)
        .map(|d| (d / 4) as usize)
}

fn CreateMenu(c: &mut Cpu) {
    let h = {
        let mut s = st();
        s.menus.push(Vec::new());
        MENU_BASE + 4 * (s.menus.len() as u32 - 1)
    };
    ret_stdcall(c, h, 0);
}

fn AppendMenuA(c: &mut Cpu) {
    let (menu, flags, id, item) = (c.arg(0), c.arg(1), c.arg(2), c.arg(3));
    const MF_POPUP: u32 = 0x10;
    const MF_OWNERDRAW_OR_BITMAP: u32 = 0x104;
    let text = if flags & MF_OWNERDRAW_OR_BITMAP == 0 && item != 0 {
        crate::codepage::decode(&c.mem().cstr(item, 256))
    } else {
        String::new()
    };
    let id = if flags & MF_POPUP != 0 { 0 } else { id };
    let ok = {
        let mut s = st();
        match menu_index(menu).and_then(|i| s.menus.get_mut(i)) {
            Some(items) => {
                items.push((id, text, flags & 8 != 0));
                true
            }
            None => false,
        }
    };
    ret_stdcall(c, u32::from(ok), 4);
}

fn CheckMenuItem(c: &mut Cpu) {
    let (menu, item, flags) = (c.arg(0), c.arg(1), c.arg(2));
    const MF_BYPOSITION: u32 = 0x400;
    const MF_CHECKED: u32 = 8;
    let prev = {
        let mut s = st();
        let items = menu_index(menu).and_then(|i| s.menus.get_mut(i));
        let found = items.and_then(|items| {
            if flags & MF_BYPOSITION != 0 {
                items.get_mut(item as usize)
            } else {
                items.iter_mut().find(|x| x.0 == item)
            }
        });
        match found {
            Some(x) => {
                let was = x.2;
                x.2 = flags & MF_CHECKED != 0;
                if was {
                    MF_CHECKED
                } else {
                    0
                }
            }
            None => 0xffff_ffff,
        }
    };
    ret_stdcall(c, prev, 3);
}

fn SetMenu(c: &mut Cpu) {
    let (hwnd, menu) = (c.arg(0), c.arg(1));
    if hwnd == HWND {
        st().menu = menu;
    }
    ret_stdcall(c, 1, 2);
}

fn GetMenu(c: &mut Cpu) {
    let m = if c.arg(0) == HWND { st().menu } else { 0 };
    ret_stdcall(c, m, 1);
}

fn DrawMenuBar(c: &mut Cpu) {
    ret_stdcall(c, 1, 1);
}

/// The game window's menu items as (command id, text, checked), for the shell.
pub fn menu_items() -> Vec<(u32, String, bool)> {
    let s = st();
    menu_index(s.menu)
        .and_then(|i| s.menus.get(i))
        .cloned()
        .unwrap_or_default()
}

// --- dialogs ------------------------------------------------------------------------------------
//
// The game's dialog (from its menu) is not shown: it ends at once as if closed with OK. Its
// settings are the shell's to offer (docs/PLAN.md, M5).

fn DialogBoxParamA(c: &mut Cpu) {
    let m = c.mem();
    let template = c.arg(1);
    let name = if template < 0x10000 {
        format!("#{template}")
    } else {
        crate::codepage::decode(&m.cstr(template, 64))
    };
    rc_runtime::log!("[user32] DialogBoxParam {name}: not shown, closed with OK");
    ret_stdcall(c, 1, 5); // IDOK
}

fn EndDialog(c: &mut Cpu) {
    ret_stdcall(c, 1, 2);
}

fn GetDlgItem(c: &mut Cpu) {
    let (dlg, id) = (c.arg(0), c.arg(1));
    ret_stdcall(c, (dlg & 0xffff_0000) | (id & 0xffff), 2);
}

fn SetDlgItemTextA(c: &mut Cpu) {
    ret_stdcall(c, 1, 3);
}

fn SendDlgItemMessageA(c: &mut Cpu) {
    ret_stdcall(c, 0, 5);
}

// --- wsprintfA ----------------------------------------------------------------------------------

/// `wsprintfA(buffer, format, ...)`, cdecl: Windows' own small printf (`%s %c %d %i %u %x %X
/// %lu …`, flags `-` and `0`, a width, no floating point), at most 1024 bytes.
fn wsprintfA(c: &mut Cpu) {
    let m = c.mem();
    let (buf, fmt) = (c.arg(0), c.arg(1));
    let mut next = 2;
    let fmt = m.cstr(fmt, 1024);
    let out = format_ws(&fmt, |s| {
        if s {
            let p = c.arg(next);
            next += 1;
            Arg::Str(if p == 0 {
                b"(null)".to_vec()
            } else {
                m.cstr(p, 1024)
            })
        } else {
            let v = c.arg(next);
            next += 1;
            Arg::Int(v)
        }
    });
    let n = out.len().min(1023);
    m.write(buf, &out[..n]);
    m.st8(buf + n as u32, 0);
    imports::ret_cdecl(c, n as u32);
}

enum Arg {
    Int(u32),
    Str(Vec<u8>),
}

/// The formatting of `wsprintfA`: `arg(true)` takes a string argument, `arg(false)` a number.
fn format_ws(fmt: &[u8], mut arg: impl FnMut(bool) -> Arg) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < fmt.len() {
        let b = fmt[i];
        i += 1;
        if b != b'%' {
            out.push(b);
            continue;
        }
        let (mut left, mut zero) = (false, false);
        while i < fmt.len() && matches!(fmt[i], b'-' | b'0' | b'#' | b'+' | b' ') {
            match fmt[i] {
                b'-' => left = true,
                b'0' => zero = true,
                _ => {}
            }
            i += 1;
        }
        let mut width = 0usize;
        while i < fmt.len() && fmt[i].is_ascii_digit() {
            width = width * 10 + usize::from(fmt[i] - b'0');
            i += 1;
        }
        let mut prec = None;
        if i < fmt.len() && fmt[i] == b'.' {
            i += 1;
            let mut p = 0usize;
            while i < fmt.len() && fmt[i].is_ascii_digit() {
                p = p * 10 + usize::from(fmt[i] - b'0');
                i += 1;
            }
            prec = Some(p);
        }
        while i < fmt.len() && matches!(fmt[i], b'l' | b'h') {
            i += 1;
        }
        let Some(&conv) = fmt.get(i) else { break };
        i += 1;
        let int = |a: Arg| match a {
            Arg::Int(v) => v,
            Arg::Str(_) => 0,
        };
        let body: Vec<u8> = match conv {
            b'%' => b"%".to_vec(),
            b's' => match arg(true) {
                Arg::Str(mut s) => {
                    if let Some(p) = prec {
                        s.truncate(p);
                    }
                    s
                }
                Arg::Int(_) => Vec::new(),
            },
            b'c' => vec![int(arg(false)) as u8],
            b'd' | b'i' => (int(arg(false)) as i32).to_string().into_bytes(),
            b'u' => int(arg(false)).to_string().into_bytes(),
            b'x' => format!("{:x}", int(arg(false))).into_bytes(),
            b'X' => format!("{:X}", int(arg(false))).into_bytes(),
            other => vec![b'%', other],
        };
        let pad = width.saturating_sub(body.len());
        if left {
            out.extend_from_slice(&body);
            out.extend(std::iter::repeat_n(b' ', pad));
        } else if zero && conv != b's' && conv != b'c' {
            let (sign, digits) = match body.first() {
                Some(b'-') => (&body[..1], &body[1..]),
                _ => (&body[..0], &body[..]),
            };
            out.extend_from_slice(sign);
            out.extend(std::iter::repeat_n(b'0', pad));
            out.extend_from_slice(digits);
        } else {
            out.extend(std::iter::repeat_n(b' ', pad));
            out.extend_from_slice(&body);
        }
    }
    out
}

macro_rules! table {
    ($($f:ident),* $(,)?) => {
        &[$((stringify!($f), $f as rc_runtime::dispatch::GuestFn)),*]
    };
}

pub fn register() {
    imports::register(
        "user32.dll",
        table![
            SetCapture,
            ShowCursor,
            PostQuitMessage,
            ReleaseCapture,
            DestroyWindow,
            SendMessageA,
            MessageBoxA,
            GetCursorPos,
            SetCursorPos,
            SetCursor,
            LoadCursorA,
            UpdateWindow,
            SetFocus,
            CreateWindowExA,
            RegisterClassA,
            LoadIconA,
            UnregisterClassA,
            ReleaseDC,
            GetDC,
            PostMessageA,
            SetWindowPos,
            AdjustWindowRect,
            GetSystemMetrics,
            DefWindowProcA,
            EndPaint,
            BeginPaint,
            DispatchMessageA,
            TranslateMessage,
            PeekMessageA,
            ClientToScreen,
            MapVirtualKeyA,
            GetActiveWindow,
            IsWindowVisible,
            GetClientRect,
            GetWindowRect,
            GetClassLongA,
            GetWindowLongA,
            ChangeDisplaySettingsA,
            GetWindowThreadProcessId,
            GetWindow,
            GetTopWindow,
            ScreenToClient,
            RegisterClassExA,
            SetWindowLongA,
            CallWindowProcA,
            FindWindowA,
            ShowWindow,
            MoveWindow,
            EnableWindow,
            WaitMessage,
            SystemParametersInfoA,
            OffsetRect,
            LoadBitmapA,
            CreateMenu,
            AppendMenuA,
            CheckMenuItem,
            SetMenu,
            GetMenu,
            DrawMenuBar,
            DialogBoxParamA,
            EndDialog,
            GetDlgItem,
            SetDlgItemTextA,
            SendDlgItemMessageA,
            wsprintfA,
        ],
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fmt(f: &str, args: Vec<Arg>) -> String {
        let mut it = args.into_iter();
        String::from_utf8(format_ws(f.as_bytes(), |_| it.next().expect("an argument"))).unwrap()
    }

    #[test]
    fn wsprintf_formats() {
        assert_eq!(
            fmt("%d-%u", vec![Arg::Int(-5i32 as u32), Arg::Int(7)]),
            "-5-7"
        );
        assert_eq!(
            fmt(
                "[%5d|%-4s|%03x]",
                vec![Arg::Int(42), Arg::Str(b"ab".to_vec()), Arg::Int(10)]
            ),
            "[   42|ab  |00a]"
        );
        assert_eq!(
            fmt("%c%s%%", vec![Arg::Int(0x22), Arg::Str(b"x".to_vec())]),
            "\"x%"
        );
        assert_eq!(
            fmt("%05d %lX", vec![Arg::Int(-42i32 as u32), Arg::Int(0xbeef)]),
            "-0042 BEEF"
        );
        assert_eq!(fmt("%.2s", vec![Arg::Str(b"abc".to_vec())]), "ab");
    }
}
