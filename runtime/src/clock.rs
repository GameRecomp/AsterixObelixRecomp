// SPDX-License-Identifier: MIT
//! Guest time: the host's monotonic clock, or a virtual clock for scripted runs
//! (`RC_CLOCK=virtual`), which advances only when the runtime moves it (each frame).
//!
//! Guest time can run faster than the host's ([`set_speed`]: fast forward) and be put back
//! ([`set_ms`]: rewind puts the game's state back, and with it the time it last read). Both
//! keep guest time continuous: from the moment of the change it runs on from where it was (or
//! from where it was set) at the new speed.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

static VIRTUAL: AtomicBool = AtomicBool::new(false);
static VIRTUAL_MS: AtomicU64 = AtomicU64::new(0);
static START: OnceLock<u64> = OnceLock::new();
/// Guest time runs this many times as fast as the host's.
static SPEED: AtomicU32 = AtomicU32::new(1);

/// The real clock's anchor: guest time `guest` (ns) at host time `host` (ns since start-up);
/// from there it runs at [`SPEED`].
struct Anchor {
    host: u64,
    guest: u64,
}

static ANCHOR: Mutex<Anchor> = Mutex::new(Anchor { host: 0, guest: 0 });

fn since_start() -> u64 {
    let s = *START.get_or_init(crate::host::monotonic_ns);
    crate::host::monotonic_ns().saturating_sub(s)
}

/// Read `RC_CLOCK` once at start-up.
pub fn init_from_env() {
    START.get_or_init(crate::host::monotonic_ns);
    if crate::host::env("RC_CLOCK").is_some_and(|v| v == "virtual") {
        VIRTUAL.store(true, Ordering::Relaxed);
    }
}

pub fn is_virtual() -> bool {
    VIRTUAL.load(Ordering::Relaxed)
}

pub fn set_virtual(on: bool) {
    VIRTUAL.store(on, Ordering::Relaxed);
}

/// Guest nanoseconds of the real clock at host time `host`.
fn real_ns(a: &Anchor, host: u64) -> u64 {
    a.guest + host.saturating_sub(a.host) * u64::from(SPEED.load(Ordering::Relaxed))
}

/// Milliseconds since start-up (`timeGetTime`, `GetTickCount`).
pub fn ticks_ms() -> u64 {
    ticks_ns() / 1_000_000
}

/// Nanoseconds since start-up (the performance counter, `rdtsc`).
pub fn ticks_ns() -> u64 {
    if is_virtual() {
        VIRTUAL_MS.load(Ordering::Relaxed) * 1_000_000
    } else {
        real_ns(&ANCHOR.lock().expect("clock"), since_start())
    }
}

/// Move the virtual clock on by `ms` of the host's time (at [`speed`]).
pub fn advance_ms(ms: u64) {
    VIRTUAL_MS.fetch_add(ms * u64::from(speed()), Ordering::Relaxed);
}

/// Guest time's speed: 1 as the host's, more for fast forward.
pub fn speed() -> u32 {
    SPEED.load(Ordering::Relaxed)
}

/// Let guest time run `speed` times as fast as the host's from now on (at least 1).
pub fn set_speed(speed: u32) {
    let speed = speed.max(1);
    if speed == SPEED.load(Ordering::Relaxed) {
        return;
    }
    let mut a = ANCHOR.lock().expect("clock");
    let host = since_start();
    let guest = real_ns(&a, host);
    *a = Anchor { host, guest };
    SPEED.store(speed, Ordering::Relaxed);
}

/// Set guest time to `ms` (milliseconds since start-up); it runs on from there.
pub fn set_ms(ms: u64) {
    if is_virtual() {
        VIRTUAL_MS.store(ms, Ordering::Relaxed);
        return;
    }
    let mut a = ANCHOR.lock().expect("clock");
    *a = Anchor {
        host: since_start(),
        guest: ms * 1_000_000,
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guest_time_runs_on_at_its_speed_and_can_be_set() {
        set_virtual(true);
        set_ms(1000);
        advance_ms(10);
        assert_eq!(ticks_ms(), 1010);
        SPEED.store(4, Ordering::Relaxed);
        advance_ms(10);
        assert_eq!(ticks_ms(), 1050);
        SPEED.store(1, Ordering::Relaxed);
        set_ms(500);
        assert_eq!(ticks_ms(), 500);
        // The real clock: the anchor's guest time at its host time, then faster.
        let a = Anchor {
            host: 1_000,
            guest: 5_000,
        };
        assert_eq!(real_ns(&a, 3_000), 7_000);
        SPEED.store(3, Ordering::Relaxed);
        assert_eq!(real_ns(&a, 3_000), 11_000);
        SPEED.store(1, Ordering::Relaxed);
        set_virtual(false);
    }
}
