// SPDX-License-Identifier: MIT
//! OmniScale: pixel art enlarged to any size (`scale = omniscale`: the game's picture enlarged
//! to the window, [`frame`]), on the CPU: where the GPU renderer cannot run its shader
//! (`shaders/omniscale.glsl`, the same algorithm; `gpu.rs`). Ported to Rust from SameBoy's `Shaders/OmniScale.fsh` by
//! WarioLand3Recomp, taken over from there; the original carries this notice:
//!
//! > Copyright (c) 2015-2026 Lior Halphon
//! >
//! > Permission is hereby granted, free of charge, to any person obtaining a copy of this
//! > software and associated documentation files (the "Software"), to deal in the Software
//! > without restriction, including without limitation the rights to use, copy, modify, merge,
//! > publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons
//! > to whom the Software is furnished to do so, subject to the following conditions:
//! >
//! > The above copyright notice and this permission notice shall be included in all copies or
//! > substantial portions of the Software.
//! >
//! > THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED,
//! > INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR
//! > PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE
//! > FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR
//! > OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
//! > DEALINGS IN THE SOFTWARE.
//!
//! The algorithm (HQnx's patterns, its output drawn as a resolution independent picture): every
//! output pixel looks at the texel it lies in and the eight around it, from the corner of the
//! texel it is nearest to; which of them differ from the texel (in the HQ colour space) makes a
//! pattern, and the pattern picks how the corner is drawn: the texel itself, a blend towards a
//! neighbour, or an edge through the corner at the angle the neighbours suggest, softened over
//! one output pixel. Where the nine are not enough, seven more decide a diagonal. Colours are
//! blended in linear light (gamma 2.2), as SameBoy does.
//!
//! What is ours: the pattern and the neighbours are worked out once per quarter of a texel and
//! half row of texels, not per output pixel (the same decisions, made fewer times); a texel's transparency counts as a
//! difference and colours are blended with premultiplied alpha, so outlines of objects get
//! smooth without fringes; sampling past the picture's edge repeats the edge, so a tile scaled
//! with two texels of its surroundings is exactly that part of the whole picture scaled. A
//! pixel in the very middle of a texel belongs to its left or top quarter, as in the original,
//! so a mirrored picture may differ from the picture mirrored in those pixels.

type Px = [u8; 4];

/// A colour in linear light, premultiplied by its alpha.
type Lin = [f32; 4];

/// sRGB-ish (gamma 2.2) byte to linear, and linear (in 4096 steps) back.
struct Gamma {
    decode: [f32; 256],
    encode: Vec<u8>,
}

const ENCODE_STEPS: usize = 4096;

fn gamma() -> &'static Gamma {
    static G: std::sync::OnceLock<Gamma> = std::sync::OnceLock::new();
    G.get_or_init(|| {
        let mut decode = [0f32; 256];
        for (i, d) in decode.iter_mut().enumerate() {
            *d = (i as f32 / 255.0).powf(2.2);
        }
        let encode = (0..=ENCODE_STEPS)
            .map(|i| ((i as f32 / ENCODE_STEPS as f32).powf(1.0 / 2.2) * 255.0).round() as u8)
            .collect();
        Gamma { decode, encode }
    })
}

/// A texel as the algorithm sees it: its colour, and its place in the HQ colour space.
#[derive(Clone, Copy)]
struct Texel {
    lin: Lin,
    hq: [f32; 3],
    opaque: bool,
    raw: Px,
}

fn texel(p: Px, g: &Gamma) -> Texel {
    let (r, gr, b) = (
        g.decode[usize::from(p[0])],
        g.decode[usize::from(p[1])],
        g.decode[usize::from(p[2])],
    );
    let a = f32::from(p[3]) / 255.0;
    Texel {
        lin: [r * a, gr * a, b * a, a],
        hq: [
            0.250 * r + 0.250 * gr + 0.250 * b,
            0.250 * r - 0.250 * b,
            -0.125 * r + 0.250 * gr - 0.125 * b,
        ],
        opaque: p[3] >= 128,
        raw: p,
    }
}

fn is_different(a: &Texel, b: &Texel) -> bool {
    if a.opaque != b.opaque {
        return true;
    }
    if !a.opaque {
        return false;
    }
    (a.hq[0] - b.hq[0]).abs() > 0.018
        || (a.hq[1] - b.hq[1]).abs() > 0.002
        || (a.hq[2] - b.hq[2]).abs() > 0.005
}

fn mix(a: Lin, b: Lin, t: f32) -> Lin {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
        a[3] + (b[3] - a[3]) * t,
    ]
}

fn sum3(a: Lin, wa: f32, b: Lin, wb: f32, c: Lin, wc: f32) -> Lin {
    [
        a[0] * wa + b[0] * wb + c[0] * wc,
        a[1] * wa + b[1] * wb + c[1] * wc,
        a[2] * wa + b[2] * wb + c[2] * wc,
        a[3] * wa + b[3] * wb + c[3] * wc,
    ]
}

/// One quarter of a texel (the corner towards `-o`): its nine neighbours, from the corner's
/// side, and the decisions that do not depend on where in the quarter a pixel lies.
struct Quarter {
    w: [Lin; 9],
    pattern: u32,
    /// is_different(w1, w5), (w7, w3), (w3, w1); w0 against w1 or w3.
    d15: bool,
    d73: bool,
    d31: bool,
    d0: bool,
    /// The diagonal solved by sixteen samples is drawn (`diagonal_bias <= 0`).
    diagonal: bool,
    /// All nine the same texel: the quarter is that texel.
    flat: Option<Px>,
}

/// The texels of a picture as the algorithm sees them.
struct Prepared {
    texels: Vec<Texel>,
}

/// A texel's 5×5 square (the picture's edge repeated): `g[dy + 2][dx + 2]`, fetched once for its
/// four quarters.
type Grid<'a> = [[&'a Texel; 5]; 5];

fn grid(p: &Prepared, w: usize, h: usize, tx: i32, ty: i32) -> Grid<'_> {
    std::array::from_fn(|j| {
        let y = (ty + j as i32 - 2).clamp(0, h as i32 - 1) as usize;
        let row = &p.texels[y * w..(y + 1) * w];
        std::array::from_fn(|i| &row[(tx + i as i32 - 2).clamp(0, w as i32 - 1) as usize])
    })
}

/// The quarter of the texel in the middle of `g` towards the corner `-o`.
fn quarter(g: &Grid, ox: i32, oy: i32) -> Quarter {
    let at = |dx: i32, dy: i32| -> &Texel { g[(dy + 2) as usize][(dx + 2) as usize] };
    let n = [
        at(-ox, -oy),
        at(0, -oy),
        at(ox, -oy),
        at(-ox, 0),
        at(0, 0),
        at(ox, 0),
        at(-ox, oy),
        at(0, oy),
        at(ox, oy),
    ];
    let c = n[4];
    if n.iter().all(|t| t.raw == c.raw) {
        // One colour all round: the quarter is that texel (no decisions needed).
        return Quarter {
            w: [c.lin; 9],
            pattern: 0,
            d15: false,
            d73: false,
            d31: false,
            d0: false,
            diagonal: false,
            flat: Some(c.raw),
        };
    }
    let mut pattern = 0u32;
    for (bit, i) in [0, 1, 2, 3, 5, 6, 7, 8].into_iter().enumerate() {
        if is_different(n[i], c) {
            pattern |= 1 << bit;
        }
    }
    // The sixteen-sample diagonal, needed only in the last case; cheap enough to decide always.
    let mut wide = pattern;
    for (bit, (dx, dy)) in [
        (-2 * ox, -2 * oy),
        (-ox, -2 * oy),
        (0, -2 * oy),
        (ox, -2 * oy),
        (-2 * ox, -oy),
        (-2 * ox, 0),
        (-2 * ox, oy),
    ]
    .into_iter()
    .enumerate()
    {
        if is_different(at(dx, dy), c) {
            wide |= 1 << (8 + bit);
        }
    }
    let diagonal_bias = wide.count_ones() as i32 - 7;
    Quarter {
        w: n.map(|t| t.lin),
        pattern,
        d15: is_different(n[1], n[5]),
        d73: is_different(n[7], n[3]),
        d31: is_different(n[3], n[1]),
        d0: is_different(n[0], n[1]) || is_different(n[0], n[3]),
        diagonal: diagonal_bias <= 0,
        flat: None,
    }
}

const SQRT_5: f32 = 2.236_068;

/// How a quarter is drawn: the original's cases in its order, decided once per quarter (they
/// depend on the pattern and the neighbours only), the drawing per pixel in [`shade`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Case {
    BlendLeft,
    BlendUp,
    Texel,
    BlendCorner,
    Edge08,
    Edge02,
    Round,
    Steep37,
    Steep49,
    Shallow8F,
    Shallow2A,
    BlendLeft2,
    BlendUp2,
    BlendDiagonal,
    Corner,
    Edge01,
    Edge00,
    Last,
}

fn case_of(q: &Quarter) -> Case {
    let p = |m: u32, r: u32| q.pattern & m == r;
    if (p(0xBF, 0x37) || p(0xDB, 0x13)) && q.d15 {
        return Case::BlendLeft;
    }
    if (p(0xDB, 0x49) || p(0xEF, 0x6D)) && q.d73 {
        return Case::BlendUp;
    }
    if (p(0x0B, 0x0B) || p(0xFE, 0x4A) || p(0xFE, 0x1A)) && q.d31 {
        return Case::Texel;
    }
    if (p(0x6F, 0x2A)
        || p(0x5B, 0x0A)
        || p(0xBF, 0x3A)
        || p(0xDF, 0x5A)
        || p(0x9F, 0x8A)
        || p(0xCF, 0x8A)
        || p(0xEF, 0x4E)
        || p(0x3F, 0x0E)
        || p(0xFB, 0x5A)
        || p(0xBB, 0x8A)
        || p(0x7F, 0x5A)
        || p(0xAF, 0x8A)
        || p(0xEB, 0x8A))
        && q.d31
    {
        return Case::BlendCorner;
    }
    if p(0x0B, 0x08) {
        return Case::Edge08;
    }
    if p(0x0B, 0x02) {
        return Case::Edge02;
    }
    if p(0x2F, 0x2F) {
        return Case::Round;
    }
    if p(0xBF, 0x37) || p(0xDB, 0x13) {
        return Case::Steep37;
    }
    if p(0xDB, 0x49) || p(0xEF, 0x6D) {
        return Case::Steep49;
    }
    if p(0xBF, 0x8F) || p(0x7E, 0x0E) {
        return Case::Shallow8F;
    }
    if p(0x7E, 0x2A) || p(0xEF, 0xAB) {
        return Case::Shallow2A;
    }
    if p(0x1B, 0x03) || p(0x4F, 0x43) || p(0x8B, 0x83) || p(0x6B, 0x43) {
        return Case::BlendLeft2;
    }
    if p(0x4B, 0x09) || p(0x8B, 0x89) || p(0x1F, 0x19) || p(0x3B, 0x19) {
        return Case::BlendUp2;
    }
    if p(0xFB, 0x6A)
        || p(0x6F, 0x6E)
        || p(0x3F, 0x3E)
        || p(0xFB, 0xFA)
        || p(0xDF, 0xDE)
        || p(0xDF, 0x1E)
    {
        return Case::BlendDiagonal;
    }
    if p(0x4F, 0x4B)
        || p(0x9F, 0x1B)
        || p(0x2F, 0x0B)
        || p(0xBE, 0x0A)
        || p(0xEE, 0x0A)
        || p(0x7E, 0x0A)
        || p(0xEB, 0x4B)
        || p(0x3B, 0x1B)
    {
        return Case::Corner;
    }
    if p(0x0B, 0x01) {
        return Case::Edge01;
    }
    if p(0x0B, 0x00) {
        return Case::Edge00;
    }
    Case::Last
}

/// The colour at (`px`, `py`) (0..=0.5 from the quarter's corner) of a quarter drawn as `case`;
/// `size`: an output pixel's diagonal in texels.
fn shade(q: &Quarter, case: Case, px: f32, py: f32, size: f32) -> Lin {
    let [w0, w1, _, w3, w4, _, _, _, _] = q.w;
    // The corner drawn as an edge between w1 and w3, used by several cases.
    let corner = || {
        if q.d0 {
            mix(w1, w3, py - px + 0.5)
        } else {
            mix(
                mix(sum3(w1, 0.375, w0, 0.25, w3, 0.375), w3, py * 2.0),
                w1,
                px * 2.0,
            )
        }
    };
    // From `r` to `s` across a line at `dist`, `edge` and `width` wide (in the original's
    // terms: below `edge - width / 2` r, above `edge + width / 2` s, between a blend).
    let across = |r: Lin, s: Lin, dist: f32, edge: f32, width: f32| {
        if dist < edge - width / 2.0 {
            r
        } else if dist > edge + width / 2.0 {
            s
        } else {
            mix(r, s, (dist - edge + width / 2.0) / width)
        }
    };
    match case {
        Case::BlendLeft | Case::BlendLeft2 => mix(w4, w3, 0.5 - px),
        Case::BlendUp | Case::BlendUp2 => mix(w4, w1, 0.5 - py),
        Case::Texel => w4,
        Case::BlendCorner => mix(w4, mix(w4, w0, 0.5 - px), 0.5 - py),
        Case::Edge08 => mix(
            mix(
                sum3(w0, 0.375, w1, 0.25, w4, 0.375),
                mix(w4, w1, 0.5),
                px * 2.0,
            ),
            w4,
            py * 2.0,
        ),
        Case::Edge02 => mix(
            mix(
                sum3(w0, 0.375, w3, 0.25, w4, 0.375),
                mix(w4, w3, 0.5),
                py * 2.0,
            ),
            w4,
            px * 2.0,
        ),
        Case::Round => {
            let dist = ((px - 0.5) * (px - 0.5) + (py - 0.5) * (py - 0.5)).sqrt();
            if dist < 0.5 - size / 2.0 {
                return w4;
            }
            across(w4, corner(), dist, 0.5, size)
        }
        Case::Steep37 => {
            // As the original: w1 beyond the line, blends of w3 and w4 before it.
            across(mix(w3, w4, px + 0.5), w1, px - 2.0 * py, 0.0, size * SQRT_5)
        }
        Case::Steep49 => {
            // As the original: blended by x here too.
            across(mix(w1, w4, px + 0.5), w3, py - 2.0 * px, 0.0, size * SQRT_5)
        }
        Case::Shallow8F => {
            let dist = px + 2.0 * py;
            let width = size * SQRT_5;
            if dist > 1.0 + width / 2.0 {
                return w4;
            }
            across(corner(), w4, dist, 1.0, width)
        }
        Case::Shallow2A => {
            let dist = py + 2.0 * px;
            let width = size * SQRT_5;
            if dist > 1.0 + width / 2.0 {
                return w4;
            }
            across(corner(), w4, dist, 1.0, width)
        }
        Case::BlendDiagonal => mix(w4, w0, (1.0 - px - py) / 2.0),
        Case::Corner => {
            let dist = px + py;
            if dist > 0.5 + size / 2.0 {
                return w4;
            }
            across(corner(), w4, dist, 0.5, size)
        }
        Case::Edge01 => mix(
            mix(w4, w3, 0.5 - px),
            mix(w1, mix(w1, w3, 0.5), 0.5 - px),
            0.5 - py,
        ),
        Case::Edge00 => mix(mix(w4, w3, 0.5 - px), mix(w1, w0, 0.5 - px), 0.5 - py),
        Case::Last => {
            let dist = px + py;
            if dist > 0.5 + size / 2.0 || !q.diagonal {
                return w4;
            }
            across(mix(w1, w3, py - px + 0.5), w4, dist, 0.5, size)
        }
    }
}

fn encode(c: Lin, g: &Gamma) -> Px {
    let a = c[3].clamp(0.0, 1.0);
    if a <= 0.0 {
        return [0; 4];
    }
    let ch = |v: f32| g.encode[((v / a).clamp(0.0, 1.0) * ENCODE_STEPS as f32 + 0.5) as usize];
    [ch(c[0]), ch(c[1]), ch(c[2]), (a * 255.0 + 0.5) as u8]
}

/// `src` (`width × height`) enlarged `factor` times.
pub fn scale(src: &[Px], width: usize, height: usize, factor: usize) -> Vec<Px> {
    let f = factor.max(1);
    let (ow, oh) = (width * f, height * f);
    let mut out = vec![[0u8; 4]; ow * oh];
    draw(&prepare(src), width, height, (ow, oh), 0, &mut out);
    out
}

/// The texels of `src` as the algorithm sees them (once per picture, shared by the threads).
fn prepare(src: &[Px]) -> Prepared {
    let g = gamma();
    Prepared {
        texels: src.iter().map(|&p| texel(p, g)).collect(),
    }
}

/// Where an output pixel's centre lies along one axis of `n` texels drawn as `size` pixels: its
/// texel, whether it is in the texel's far half (right or bottom), and its distance from the
/// texel's near corner of that half (0..=0.5), as the original's `fract` and its mirroring.
#[derive(Clone, Copy)]
struct Place {
    texel: usize,
    far: bool,
    p: f32,
}

fn places(n: usize, size: usize) -> Vec<Place> {
    (0..size)
        .map(|i| {
            let at = (i as f64 + 0.5) * n as f64 / size as f64;
            let texel = (at.floor() as usize).min(n - 1);
            let f = (at - texel as f64) as f32;
            if f > 0.5 {
                Place {
                    texel,
                    far: true,
                    p: 1.0 - f,
                }
            } else {
                Place {
                    texel,
                    far: false,
                    p: f,
                }
            }
        })
        .collect()
}

/// The rows from `y0` on of the picture (`width × height` texels) drawn at `output` size, into
/// `out` (whole rows of `output.0` pixels): every pixel from where its centre lies in its texel,
/// as the shader does, so any size works. The quarters a half row of texels needs are worked
/// out once for all the pixel rows that lie in it.
fn draw(
    texels: &Prepared,
    width: usize,
    height: usize,
    output: (usize, usize),
    y0: usize,
    out: &mut [Px],
) {
    let g = gamma();
    let (ow, oh) = output;
    let columns = places(width, ow);
    let rows = places(height, oh);
    // An output pixel's diagonal, in texels.
    let size = ((width as f32 / ow as f32).powi(2) + (height as f32 / oh as f32).powi(2)).sqrt();
    // The half row of texels whose quarters are at hand: for each texel its left and right
    // quarter (towards the row's top or bottom), and how each is drawn.
    let mut cached: Option<(usize, bool)> = None;
    let mut quarters: Vec<[(Quarter, Case); 2]> = Vec::with_capacity(width);
    for (j, line) in out.chunks_mut(ow).enumerate() {
        let row = rows[y0 + j];
        if cached != Some((row.texel, row.far)) {
            cached = Some((row.texel, row.far));
            let oy = if row.far { -1 } else { 1 };
            quarters.clear();
            for tx in 0..width {
                let square = grid(texels, width, height, tx as i32, row.texel as i32);
                quarters.push([1, -1].map(|ox| {
                    let q = quarter(&square, ox, oy);
                    let c = case_of(&q);
                    (q, c)
                }));
            }
        }
        for (px, column) in line.iter_mut().zip(&columns) {
            let (q, case) = &quarters[column.texel][usize::from(column.far)];
            *px = match q.flat {
                Some(raw) => raw,
                None => encode(shade(q, *case, column.p, row.p, size), g),
            };
        }
    }
}

/// A frame (RGBA, `width × height`) enlarged by OmniScale to fill an `output`-sized window, its
/// proportions kept: the pixels and their size (at most `output`, as large as fits). A frame
/// whose pixels are the game's picture doubled (every 2×2 block one colour, as this game's
/// 320×200 picture is shown) is enlarged from the picture itself; the frame as it is when the
/// window has no room to enlarge it. On threads where there are threads.
pub fn frame(rgba: &[u8], width: u32, height: u32, output: (u32, u32)) -> (Vec<u8>, u32, u32) {
    let (w, h) = (width as usize, height as usize);
    if w == 0 || h == 0 || rgba.len() < w * h * 4 {
        return (rgba.to_vec(), width, height);
    }
    let px: &[Px] = rgba.as_chunks::<4>().0;
    let (src, sw, sh) = match halve(px, w, h) {
        Some(half) => (half, w / 2, h / 2),
        None => (px.to_vec(), w, h),
    };
    let (ow, oh) = fit(sw, sh, output);
    if ow <= sw || oh <= sh {
        return (rgba.to_vec(), width, height);
    }
    let prepared = prepare(&src);
    // Written straight into the bytes handed over.
    let mut bytes = vec![0u8; ow * oh * 4];
    let out: &mut [Px] = bytes.as_chunks_mut::<4>().0;
    // Bands of rows, one per thread.
    #[cfg(not(target_family = "wasm"))]
    {
        let rows = oh.div_ceil(threads().min(oh).max(1));
        std::thread::scope(|s| {
            for (k, band) in out.chunks_mut(rows * ow).enumerate() {
                let prepared = &prepared;
                s.spawn(move || draw(prepared, sw, sh, (ow, oh), k * rows, band));
            }
        });
    }
    #[cfg(target_family = "wasm")]
    draw(&prepared, sw, sh, (ow, oh), 0, out);
    (bytes, ow as u32, oh as u32)
}

/// The picture a frame shows (RGBA): a frame of doubled pixels halved (every 2×2 block one
/// colour, as this game's 320×200 picture is shown at 640×400), else the frame itself. What
/// the GPU's OmniScale is given.
pub fn picture(rgba: Vec<u8>, width: u32, height: u32) -> (Vec<u8>, u32, u32) {
    let (w, h) = (width as usize, height as usize);
    if rgba.len() < w * h * 4 {
        return (rgba, width, height);
    }
    match halve(rgba.as_chunks::<4>().0, w, h) {
        Some(half) => (half.into_iter().flatten().collect(), width / 2, height / 2),
        None => (rgba, width, height),
    }
}

/// The largest size of a `w × h` picture's proportions within `output` (whole pixels).
pub fn fit(w: usize, h: usize, output: (u32, u32)) -> (usize, usize) {
    let (ow, oh) = (output.0 as usize, output.1 as usize);
    // Whichever side fills its edge; the other rounded down (`ow * h / w`, exactly).
    if ow * h <= oh * w {
        (ow, ow * h / w)
    } else {
        (oh * w / h, oh)
    }
}

/// The picture behind a frame of doubled pixels (every 2×2 block one colour), if it is one.
fn halve(px: &[Px], w: usize, h: usize) -> Option<Vec<Px>> {
    if !w.is_multiple_of(2) || !h.is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(w * h / 4);
    for y in (0..h).step_by(2) {
        let (a, b) = (&px[y * w..(y + 1) * w], &px[(y + 1) * w..(y + 2) * w]);
        for x in (0..w).step_by(2) {
            let p = a[x];
            if a[x + 1] != p || b[x] != p || b[x + 1] != p {
                return None;
            }
            out.push(p);
        }
    }
    Some(out)
}

#[cfg(not(target_family = "wasm"))]
fn threads() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get().min(16))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The cost of a frame: `RC_BENCH_PPM=frame.ppm cargo test --release -p rc-platform --
    /// --ignored omniscale_cost --nocapture` (a screenshot, `RC_SCREENSHOT`); `RC_BENCH_OUT=x.ppm`
    /// writes the picture for a 1920×1080 window.
    #[test]
    #[ignore = "needs a screenshot (RC_BENCH_PPM)"]
    fn omniscale_cost() {
        let path = std::env::var("RC_BENCH_PPM").expect("RC_BENCH_PPM");
        let data = std::fs::read(path).expect("ppm");
        let mut parts = data.splitn(4, |&b| b == b'\n');
        let _ = parts.next();
        let size = String::from_utf8_lossy(parts.next().expect("size")).to_string();
        let _ = parts.next();
        let rgb = parts.next().expect("pixels");
        let (w, h) = size.split_once(' ').expect("w h");
        let (w, h): (u32, u32) = (w.parse().unwrap(), h.trim().parse().unwrap());
        let rgba: Vec<u8> = rgb
            .chunks(3)
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect();
        if let Ok(out) = std::env::var("RC_BENCH_OUT") {
            let (px, ow, oh) = super::frame(&rgba, w, h, (1920, 1080));
            let mut ppm = format!("P6\n{ow} {oh}\n255\n").into_bytes();
            for p in px.as_chunks::<4>().0 {
                ppm.extend_from_slice(&p[..3]);
            }
            std::fs::write(out, ppm).expect("write");
        }
        for output in [(1280, 800), (1920, 1080), (2560, 1440), (3840, 2160)] {
            let t = std::time::Instant::now();
            let n = 10;
            let mut size = (0, 0);
            for _ in 0..n {
                let (_, ow, oh) = super::frame(&rgba, w, h, output);
                size = (ow, oh);
            }
            println!(
                "{w}x{h} for {output:?}: {}x{} in {:.2} ms",
                size.0,
                size.1,
                t.elapsed().as_secs_f64() * 1000.0 / f64::from(n)
            );
        }
    }

    #[test]
    fn a_doubled_frame_is_scaled_from_its_picture() {
        // A 4×2 picture doubled to 8×4.
        let pic: Vec<Px> = (0..8).map(|i| [i * 30, 0, 0, 255]).collect();
        let mut frame = Vec::new();
        for y in 0..4 {
            for x in 0..8 {
                frame.extend_from_slice(&pic[(y / 2) * 4 + x / 2]);
            }
        }
        // A window three times the picture's size: threads or not, the picture scaled 3×.
        let (out, w, h) = super::frame(&frame, 8, 4, (12, 9));
        assert_eq!((w, h), (12, 6));
        let whole: Vec<u8> = scale(&pic, 4, 2, 3).into_iter().flatten().collect();
        assert_eq!(out, whole);
        // Any size: the window filled, the proportions kept.
        let (out, w, h) = super::frame(&frame, 8, 4, (13, 7));
        assert_eq!((w, h), (13, 6));
        assert_eq!(out.len(), 13 * 6 * 4);
        let (_, w, h) = super::frame(&frame, 8, 4, (100, 1000));
        assert_eq!((w, h), (100, 50));
        // No room to enlarge the picture: the frame as it is.
        assert_eq!(super::frame(&frame, 8, 4, (4, 2)).1, 8);
        // Not doubled: scaled from the frame itself.
        let odd: Vec<u8> = (0..8 * 4).flat_map(|i| [i as u8, 0, 0, 255]).collect();
        assert_eq!(super::frame(&odd, 8, 4, (17, 9)).1, 17);
    }

    #[test]
    fn a_fraction_of_a_texel_is_drawn_from_its_place() {
        // A staircase at 3.5×: the same colours as at whole factors, the dark side kept.
        let mut src = vec![[240, 240, 240, 255]; 64];
        for y in 0..8 {
            for x in 0..=y {
                src[y * 8 + x] = [20, 20, 20, 255];
            }
        }
        let rgba: Vec<u8> = src.iter().flatten().copied().collect();
        let (out, w, h) = super::frame(&rgba, 8, 8, (28, 28));
        assert_eq!((w, h), (28, 28));
        let px = out.as_chunks::<4>().0;
        assert_eq!(px[27 * 28], [20, 20, 20, 255]);
        assert_eq!(px[27], [240, 240, 240, 255]);
        assert!(px.iter().collect::<std::collections::HashSet<_>>().len() > 2);
    }

    #[test]
    fn a_flat_picture_stays_flat_at_any_factor() {
        for f in [1, 2, 3, 4, 7, 15] {
            let src = vec![[30, 200, 90, 255]; 9];
            assert!(scale(&src, 3, 3, f)
                .iter()
                .all(|&p| p == [30, 200, 90, 255]));
        }
    }

    #[test]
    fn a_staircase_becomes_a_slope() {
        // A diagonal of dark on light: at 4× the step's corners take blends, so there are more
        // colours than the two, and the dark side keeps its colour away from the edge.
        let mut src = vec![[240, 240, 240, 255]; 64];
        for y in 0..8 {
            for x in 0..=y {
                src[y * 8 + x] = [20, 20, 20, 255];
            }
        }
        let out = scale(&src, 8, 8, 4);
        let colours: std::collections::HashSet<Px> = out.iter().copied().collect();
        assert!(colours.len() > 2, "{} colours", colours.len());
        assert_eq!(out[31 * 32], [20, 20, 20, 255]);
        assert_eq!(out[31], [240, 240, 240, 255]);
    }

    #[test]
    fn transparency_makes_no_fringe() {
        // An opaque block on transparency: no pixel is transparent with a colour, and every
        // opaque one has the block's colour.
        let mut src = vec![[255, 0, 255, 0]; 16];
        for y in 1..3 {
            for x in 1..3 {
                src[y * 4 + x] = [200, 100, 50, 255];
            }
        }
        for p in scale(&src, 4, 4, 6) {
            if p[3] == 0 {
                assert_eq!(p, [0, 0, 0, 0]);
            } else {
                // The block's colour (to a rounding step: blends are unpremultiplied).
                for (c, want) in p[..3].iter().zip([200u8, 100, 50]) {
                    assert!(c.abs_diff(want) <= 1, "{p:?}");
                }
            }
        }
    }
}
