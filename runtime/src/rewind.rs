// SPDX-License-Identifier: MIT
//! Rewind: the guest's state at a point the game passes once a frame, kept for as far back as a
//! budget holds, to go back to state by state (WarioLand3Recomp's design, for a guest whose
//! memory is a 4 GiB address space).
//!
//! A state is the CPU's registers, the address space's bookkeeping ([`crate::vm::Snapshot`]),
//! guest time and the memory of the ranges the caller names (a game's data, its stack) and of
//! every reserved region (its heaps). The newest state's memory is kept whole; each older one's
//! only as its difference to the next newer one (the bytes XOR, runs of equal bytes left out),
//! which a frame keeps small: going back one state applies one difference to the memory kept.
//! When the ranges change (a region reserved or released) the history starts again.
//!
//! The caller takes and puts back states at one point of the game's code, reached through the
//! same calls each time, so the host's own call stack (the lifted functions' frames) is the same
//! for every state; it checks that the stack pointer is the state's.

use crate::cpu::Cpu;
use crate::mem::Mem;
use std::collections::VecDeque;

/// The registers of a state (a [`Cpu`] but its memory and helper pointers).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Regs {
    pub r: [u32; 8],
    pub flags: [u8; 7],
    pub st: [f64; 8],
    pub top: u8,
    pub fpu: [u16; 3],
    pub fs_base: u32,
    pub eip: u32,
    pub mm: [u64; 8],
}

impl Regs {
    pub fn of(c: &Cpu) -> Regs {
        Regs {
            r: c.r,
            flags: [c.cf, c.pf, c.af, c.zf, c.sf, c.of, c.df],
            st: c.st,
            top: c.top,
            fpu: [c.fpu_control, c.fpu_status, c.fpu_tag],
            fs_base: c.fs_base,
            eip: c.eip,
            mm: c.mm,
        }
    }

    pub fn put(&self, c: &mut Cpu) {
        c.r = self.r;
        [c.cf, c.pf, c.af, c.zf, c.sf, c.of, c.df] = self.flags;
        c.st = self.st;
        c.top = self.top;
        [c.fpu_control, c.fpu_status, c.fpu_tag] = self.fpu;
        c.fs_base = self.fs_base;
        c.eip = self.eip;
        c.mm = self.mm;
    }
}

/// A state but its memory.
struct Saved {
    regs: Regs,
    vm: crate::vm::Snapshot,
    ms: u64,
    /// What the caller keeps with it (the host's state the game's depends on).
    extra: Vec<u8>,
    /// This state's memory XOR the next newer one's, encoded ([`encode`]); empty for the newest.
    diff: Vec<u8>,
}

/// What a state takes besides its difference.
const STATE_BYTES: usize = std::mem::size_of::<Saved>() + 1024;

/// The states, oldest first.
pub struct History {
    budget: usize,
    /// The reserved regions are part of a state.
    regions: bool,
    states: VecDeque<Saved>,
    /// The ranges the memory is made of (address, length), in order.
    ranges: Vec<(u32, u32)>,
    /// The newest state's memory: the ranges one after another.
    ram: Vec<u8>,
    /// The memory read for the next state, then swapped with `ram`: two buffers that take
    /// turns, not a new one of a few MiB every frame (on the Switch, whose newlib heap has no
    /// separate pages for large blocks, that split it up until a large block no longer fit).
    spare: Vec<u8>,
    /// The bytes the older states take.
    bytes: usize,
}

impl History {
    /// An empty history that keeps at most `budget` bytes; with `regions` the reserved regions'
    /// memory is part of each state.
    pub fn new(budget: usize, regions: bool) -> History {
        History {
            budget,
            regions,
            states: VecDeque::new(),
            ranges: Vec::new(),
            ram: Vec::new(),
            spare: Vec::new(),
            bytes: 0,
        }
    }

    /// The states kept.
    pub fn len(&self) -> usize {
        self.states.len()
    }

    pub fn is_empty(&self) -> bool {
        self.states.is_empty()
    }

    /// The bytes the states take.
    pub fn bytes(&self) -> usize {
        self.bytes + self.ram.len()
    }

    /// Forget every state.
    pub fn clear(&mut self) {
        self.states.clear();
        self.ram = Vec::new();
        self.ranges.clear();
        self.bytes = 0;
    }

    /// The stack pointer of the newest state.
    pub fn esp(&self) -> Option<u32> {
        self.states.back().map(|s| s.regs.r[crate::cpu::ESP])
    }

    /// The ranges a state is made of now: `fixed` and the reserved regions (if they are part), in order, merged
    /// where they overlap.
    fn ranges_now(&self, fixed: &[(u32, u32)], exclude: &[(u32, u32)]) -> Vec<(u32, u32)> {
        let regions = if self.regions {
            crate::vm::regions()
        } else {
            Vec::new()
        };
        let mut all: Vec<(u32, u32)> = fixed
            .iter()
            .copied()
            .chain(regions)
            .filter(|r| r.1 > 0)
            .collect();
        all.sort_unstable();
        let mut out: Vec<(u32, u32)> = Vec::new();
        for (a, n) in all {
            match out.last_mut() {
                Some((b, m)) if a <= *b + *m => {
                    let end = (*b + *m).max(a + n);
                    *m = end - *b;
                }
                _ => out.push((a, n)),
            }
        }
        cut(out, exclude)
    }

    fn read(m: Mem, ranges: &[(u32, u32)], into: &mut Vec<u8>) {
        let total: usize = ranges.iter().map(|r| r.1 as usize).sum();
        into.resize(total, 0);
        let mut at = 0;
        for &(a, n) in ranges {
            m.read(a, &mut into[at..at + n as usize]);
            at += n as usize;
        }
    }

    /// Keep the guest's state as it is now: `c`'s registers, guest time, `extra` and the memory
    /// of `fixed` and the reserved regions but `exclude` (pictures: what a frame draws again)
    /// (the oldest states go beyond the budget).
    pub fn push(&mut self, c: &Cpu, fixed: &[(u32, u32)], exclude: &[(u32, u32)], extra: Vec<u8>) {
        let ranges = self.ranges_now(fixed, exclude);
        if ranges != self.ranges {
            self.clear();
            self.ranges = ranges;
        }
        let mut now = std::mem::take(&mut self.spare);
        Self::read(c.mem(), &self.ranges, &mut now);
        if let Some(newest) = self.states.back_mut() {
            newest.diff = encode(&self.ram, &now);
            self.bytes += newest.diff.len();
        }
        self.spare = std::mem::replace(&mut self.ram, now);
        self.states.push_back(Saved {
            regs: Regs::of(c),
            vm: crate::vm::snapshot(),
            ms: crate::clock::ticks_ms(),
            extra,
            diff: Vec::new(),
        });
        self.bytes += STATE_BYTES;
        while self.bytes() > self.budget && self.states.len() > 1 {
            if let Some(old) = self.states.pop_front() {
                self.bytes -= STATE_BYTES + old.diff.len();
            }
        }
    }

    /// One state back: the newest is dropped, the one before becomes the newest. At the oldest
    /// it stays. Whether there is a state at all.
    pub fn back(&mut self) -> bool {
        if self.states.len() > 1 {
            if self.states.pop_back().is_some() {
                self.bytes -= STATE_BYTES;
            }
            if let Some(newest) = self.states.back_mut() {
                apply(&newest.diff, &mut self.ram);
                self.bytes -= newest.diff.len();
                newest.diff = Vec::new();
            }
        }
        !self.states.is_empty()
    }

    /// Put the newest state back: the registers, the bookkeeping, guest time and the memory.
    /// Returns what the caller kept with it.
    pub fn restore(&self, c: &mut Cpu) -> Option<&[u8]> {
        let newest = self.states.back()?;
        newest.regs.put(c);
        crate::vm::restore(&newest.vm);
        crate::clock::set_ms(newest.ms);
        let m = c.mem();
        let mut at = 0;
        for &(a, n) in &self.ranges {
            m.write(a, &self.ram[at..at + n as usize]);
            at += n as usize;
        }
        Some(&newest.extra)
    }
}

/// `ranges` (sorted, apart) without what `exclude` covers.
fn cut(ranges: Vec<(u32, u32)>, exclude: &[(u32, u32)]) -> Vec<(u32, u32)> {
    let mut out = ranges;
    for &(xa, xn) in exclude.iter().filter(|x| x.1 > 0) {
        let xe = u64::from(xa) + u64::from(xn);
        let mut next = Vec::with_capacity(out.len() + 1);
        for (a, n) in out {
            let e = u64::from(a) + u64::from(n);
            if xe <= u64::from(a) || e <= u64::from(xa) {
                next.push((a, n));
                continue;
            }
            if xa > a {
                next.push((a, xa - a));
            }
            if xe < e {
                next.push((xe as u32, (e - xe) as u32));
            }
        }
        out = next;
    }
    out
}

/// `a` XOR `b` (the same length) as runs: the count of equal bytes skipped, the count of bytes
/// that follow, those bytes XOR; counts as LEB128. Equal stretches are skipped eight bytes at a
/// time (a frame changes little of megabytes).
fn encode(a: &[u8], b: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let n = a.len().min(b.len());
    let word = |s: &[u8], i: usize| u64::from_ne_bytes(s[i..i + 8].try_into().expect("8"));
    let mut i = 0;
    while i < n {
        let start = i;
        while i + 8 <= n && word(a, i) == word(b, i) {
            i += 8;
        }
        while i < n && a[i] == b[i] {
            i += 1;
        }
        if i == n {
            break;
        }
        let skip = i - start;
        // The bytes that differ, up to a run of 8 equal ones (shorter runs are cheaper inside).
        let from = i;
        let mut end = i;
        while i < n {
            if a[i] != b[i] {
                i += 1;
                end = i;
            } else if i - end >= 8 {
                break;
            } else {
                i += 1;
            }
        }
        i = end;
        leb(&mut out, skip);
        leb(&mut out, end - from);
        out.extend(a[from..end].iter().zip(&b[from..end]).map(|(x, y)| x ^ y));
    }
    out
}

/// XORs a difference [`encode`] made into `ram`: one of the two it was made of becomes the other.
fn apply(diff: &[u8], ram: &mut [u8]) {
    let mut at = 0;
    let mut i = 0;
    while i < diff.len() {
        let skip = read_leb(diff, &mut i);
        let len = read_leb(diff, &mut i);
        at += skip;
        for (r, d) in ram[at..at + len].iter_mut().zip(&diff[i..i + len]) {
            *r ^= d;
        }
        at += len;
        i += len;
    }
}

fn leb(out: &mut Vec<u8>, mut v: usize) {
    loop {
        let b = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            out.push(b);
            return;
        }
        out.push(b | 0x80);
    }
}

fn read_leb(b: &[u8], i: &mut usize) -> usize {
    let mut v = 0;
    let mut shift = 0;
    while let Some(&x) = b.get(*i) {
        *i += 1;
        v |= usize::from(x & 0x7f) << shift;
        shift += 7;
        if x & 0x80 == 0 {
            break;
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mem::GuestMemory;

    #[test]
    fn a_difference_turns_either_into_the_other() {
        let a: Vec<u8> = (0..5000u32).map(|i| (i * 7 % 251) as u8).collect();
        let mut b = a.clone();
        for i in [0, 1, 3, 200, 201, 209, 4000, 4999] {
            b[i] ^= 0x5a;
        }
        let d = encode(&a, &b);
        assert!(d.len() < 64, "{} bytes", d.len());
        let mut x = a.clone();
        apply(&d, &mut x);
        assert_eq!(x, b);
        apply(&d, &mut x);
        assert_eq!(x, a);
        assert!(encode(&a, &a).is_empty());
    }

    #[test]
    fn excluded_memory_is_cut_out() {
        let r = vec![(0x1000, 0x1000), (0x4000, 0x100)];
        assert_eq!(
            cut(r.clone(), &[(0x1800, 0x100)]),
            vec![(0x1000, 0x800), (0x1900, 0x700), (0x4000, 0x100)]
        );
        assert_eq!(
            cut(r.clone(), &[(0x0, 0x1800)]),
            vec![(0x1800, 0x800), (0x4000, 0x100)]
        );
        assert_eq!(cut(r, &[(0x3000, 0x2000)]), vec![(0x1000, 0x1000)]);
    }

    #[test]
    fn states_come_back_newest_first() {
        let m = GuestMemory::get(1 << 30).mem();
        let mut c = Cpu::new(m);
        let fixed = [(0x0010_0000, 0x100)];
        let mut h = History::new(1 << 20, false);
        for v in 1..=3u32 {
            m.st32(0x0010_0010, v);
            c.r[0] = v;
            h.push(&c, &fixed, &[], vec![v as u8]);
        }
        m.st32(0x0010_0010, 99);
        assert_eq!(h.len(), 3);
        assert_eq!(h.restore(&mut c), Some(&[3u8][..]));
        assert_eq!((m.ld32(0x0010_0010), c.r[0]), (3, 3));
        assert!(h.back());
        h.restore(&mut c);
        assert_eq!((m.ld32(0x0010_0010), c.r[0]), (2, 2));
        assert!(h.back() && h.back());
        h.restore(&mut c);
        assert_eq!((m.ld32(0x0010_0010), c.r[0], h.len()), (1, 1, 1));
    }
}
