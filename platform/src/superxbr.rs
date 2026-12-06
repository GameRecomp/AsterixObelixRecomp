// SPDX-License-Identifier: MIT
//! Super-xBR on the CPU (`scale = superxbr` where no shader runs): the picture doubled by
//! Hyllian's three passes, as `shaders/superxbr.glsl` draws them on the GPU (that file has the
//! original's notice and what is ours; LICENSES/Super-xBR.txt), once or twice; the renderer then
//! enlarges it linearly into its place (`chain`). Every pass works in floating point and stores
//! its picture with 8 bits a channel, as the GPU's render targets do, so both give the same
//! picture to a rounding step.

use crate::chain::rows;
use std::sync::Mutex;

/// A texel between the passes: red, green, blue (0..1, in steps of 1/255) and its luma.
type Texel = [f32; 4];

const Y: [f32; 3] = [0.2126, 0.7152, 0.0722];

/// The weights of one pass (the shader's `XbrWeights`).
struct Weights {
    wp: [f32; 6],
    weight1: f32,
    weight2: f32,
    edge: f32,
}

const PASS0: Weights = Weights {
    wp: [2.0, 1.0, -1.0, 4.0, -1.0, 1.0],
    weight1: 0.0,
    weight2: 0.0,
    edge: 3.0,
};
const PASS1: Weights = Weights {
    wp: [1.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    weight1: 0.129_633,
    weight2: 0.087_534,
    edge: 3.0,
};
const PASS2: Weights = Weights {
    wp: [0.0, 0.0, 0.0, 1.0, 0.0, 0.0],
    weight1: 0.129_633,
    weight2: 0.087_534,
    edge: 3.0,
};

/// A colour as stored between the passes (8 bits a channel), with its luma.
#[inline(always)]
fn texel(r: f32, g: f32, b: f32) -> Texel {
    // To the nearest step (the colours are not negative).
    let q = |v: f32| ((v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8) as f32 / 255.0;
    let (r, g, b) = (q(r), q(g), q(b));
    [r, g, b, r * Y[0] + g * Y[1] + b * Y[2]]
}

#[inline(always)]
fn df(a: f32, b: f32) -> f32 {
    (a - b).abs()
}

/// `wp * terms()`, nothing where the weight is 0 (the same sum: a pass's weights are constants,
/// so each pass computes only its own terms).
#[inline(always)]
fn term(wp: f32, terms: impl FnOnce() -> f32) -> f32 {
    if wp == 0.0 {
        0.0
    } else {
        wp * terms()
    }
}

#[allow(clippy::too_many_arguments)]
#[inline(always)]
fn d_wd(
    w: &Weights,
    b0: f32,
    b1: f32,
    c0: f32,
    c1: f32,
    c2: f32,
    d0: f32,
    d1: f32,
    d2: f32,
    d3: f32,
    e1: f32,
    e2: f32,
    e3: f32,
    f2: f32,
    f3: f32,
) -> f32 {
    let [wp1, wp2, wp3, wp4, wp5, wp6] = w.wp;
    term(wp1, || df(c1, c2) + df(c1, c0) + df(e2, e1) + df(e2, e3))
        + term(wp2, || df(d2, d3) + df(d0, d1))
        + term(wp3, || df(d1, d3) + df(d0, d2))
        + term(wp4, || df(d1, d2))
        + term(wp5, || df(c0, c2) + df(e1, e3))
        + term(wp6, || df(b0, b1) + df(f2, f3))
}

#[allow(clippy::too_many_arguments)]
#[inline(always)]
fn hv_wd(
    w: &Weights,
    i1: f32,
    i2: f32,
    i3: f32,
    i4: f32,
    e1: f32,
    e2: f32,
    e3: f32,
    e4: f32,
) -> f32 {
    let [wp1, _, wp3, wp4, _, _] = w.wp;
    term(wp4, || df(i1, i2) + df(i3, i4))
        + term(wp1, || df(i1, e1) + df(i2, e2) + df(i3, e3) + df(i4, e4))
        + term(wp3, || df(i1, e2) + df(i3, e4) + df(e1, i2) + df(e3, i4))
}

#[inline(always)]
fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The new colour from sixteen, in the order P0 B C P1, D E F F4, G H I I4, P2 H5 I5 P3 (the
/// shader's `xbr`; of each pair of directions only the one the shader's `step` picks).
#[inline(always)]
fn xbr(s: &[Texel; 16], w: &Weights) -> Texel {
    let [p0, b, c, p1, d, e, f, f4, g, h, i, i4, p2, h5, i5, p3] = s.map(|t| t[3]);
    let d_edge = d_wd(w, d, b, g, e, c, p2, h, f, p1, h5, i, f4, i5, i4)
        - d_wd(w, c, f4, b, f, i4, p0, e, i, p3, d, h, i5, g, h5);
    let hv_edge = hv_wd(w, f, i, e, h, c, i5, b, h5) - hv_wd(w, e, f, h, i, d, f4, g, i4);
    let edge_strength = smoothstep(0.0, w.edge + 0.000_001, d_edge.abs());
    let (w1, w2) = (w.weight1, w.weight2);
    let mut out = [0.0f32; 3];
    for (k, o) in out.iter_mut().enumerate() {
        let [p0, b, c, p1, d, e, f, f4, g, h, i, i4, p2, h5, i5, p3] = s.map(|t| t[k]);
        let diagonal = if d_edge >= 0.0 {
            -w1 * p0 + (w1 + 0.5) * e + (w1 + 0.5) * i - w1 * p3
        } else {
            -w1 * p2 + (w1 + 0.5) * h + (w1 + 0.5) * f - w1 * p1
        };
        let straight = if hv_edge >= 0.0 {
            -w2 * (c + b) + (w2 + 0.25) * (f + e) + (w2 + 0.25) * (i + h) - w2 * (i5 + h5)
        } else {
            -w2 * (d + g) + (w2 + 0.25) * (e + h) + (w2 + 0.25) * (f + i) - w2 * (f4 + i4)
        };
        let colour = diagonal + (straight - diagonal) * (1.0 - edge_strength);
        let lo = e.min(f.min(h.min(i)));
        let hi = e.max(f.max(h.max(i)));
        *o = colour.clamp(lo, hi);
    }
    texel(out[0], out[1], out[2])
}

/// Pass 0: the picture (`w × h`) into twice its size, its texels at (even, even), the centres
/// between four at (odd, odd), the rest the texels again.
fn pass0(src: &[Texel], w: usize, h: usize, out: &mut Vec<Texel>) {
    let (ow, oh) = (w * 2, h * 2);
    out.resize(ow * oh, [0.0; 4]);
    let at = |x: isize, y: isize| -> Texel {
        src[y.clamp(0, h as isize - 1) as usize * w + x.clamp(0, w as isize - 1) as usize]
    };
    rows(out, ow, |qy, line| {
        let ty = qy / 2;
        let row = &src[ty * w..(ty + 1) * w];
        for (qx, px) in line.iter_mut().enumerate() {
            let tx = qx / 2;
            *px = if qx % 2 == 0 || qy % 2 == 0 {
                row[tx]
            } else {
                let s: [Texel; 16] = std::array::from_fn(|k| {
                    at(
                        tx as isize + (k % 4) as isize - 1,
                        ty as isize + (k / 4) as isize - 1,
                    )
                });
                xbr(&s, &PASS0)
            };
        }
    });
}

/// Pass 1: the points between the texels and the centres of pass 0's picture (`w × h`).
fn pass1(src: &[Texel], w: usize, h: usize, out: &mut Vec<Texel>) {
    let (hw, hh) = (w as isize / 2, h as isize / 2);
    // A point of the grid, each kind (texels at even, centres at odd) held to its own edge.
    let grid = |x: isize, y: isize| -> Texel {
        let (ox, oy) = (x & 1, y & 1);
        let tx = ((x - ox) / 2).clamp(0, hw - 1);
        let ty = ((y - oy) / 2).clamp(0, hh - 1);
        src[(ty * 2 + oy) as usize * w + (tx * 2 + ox) as usize]
    };
    out.resize(w * h, [0.0; 4]);
    rows(out, w, |qy, line| {
        for (qx, px) in line.iter_mut().enumerate() {
            if (qx ^ qy) & 1 == 0 {
                *px = src[qy * w + qx];
                continue;
            }
            let (x, y) = (qx as isize, qy as isize);
            let (g1, g2) = if qx & 1 == 1 {
                ((1, 0), (0, 1))
            } else {
                ((0, 1), (1, 0))
            };
            // q + a * g1 + b * g2.
            let at = |a: isize, b: isize| grid(x + a * g1.0 + b * g2.0, y + a * g1.1 + b * g2.1);
            let s = [
                at(-3, 0),
                at(-2, -1),
                at(-1, -2),
                at(0, -3),
                at(-2, 1),
                at(-1, 0),
                at(0, -1),
                at(1, -2),
                at(-1, 2),
                at(0, 1),
                at(1, 0),
                at(2, -1),
                at(0, 3),
                at(1, 2),
                at(2, 1),
                at(3, 0),
            ];
            *px = xbr(&s, &PASS1);
        }
    });
}

/// Pass 2: every pixel again from the sixteen around its top left corner.
fn pass2(src: &[Texel], w: usize, h: usize, out: &mut Vec<Texel>) {
    out.resize(w * h, [0.0; 4]);
    rows(out, w, |qy, line| {
        let ys: [usize; 4] = std::array::from_fn(|k| {
            (qy as isize + k as isize - 2).clamp(0, h as isize - 1) as usize
        });
        for (qx, px) in line.iter_mut().enumerate() {
            let xs: [usize; 4] = std::array::from_fn(|k| {
                (qx as isize + k as isize - 2).clamp(0, w as isize - 1) as usize
            });
            let s: [Texel; 16] = std::array::from_fn(|k| src[ys[k / 4] * w + xs[k % 4]]);
            *px = xbr(&s, &PASS2);
        }
    });
}

/// `rgba` (`w × h`) doubled `doublings` times by Super-xBR: the pixels (RGBA, opaque) and
/// their size.
pub fn scale(rgba: &[u8], w: u32, h: u32, doublings: u32) -> (Vec<u8>, u32, u32) {
    let (mut w, mut h) = (w as usize, h as usize);
    if w == 0 || h == 0 || rgba.len() < w * h * 4 {
        return (rgba.to_vec(), w as u32, h as u32);
    }
    // The pictures between the passes, kept from frame to frame (no new memory each frame).
    static SCRATCH: Mutex<(Vec<Texel>, Vec<Texel>)> = Mutex::new((Vec::new(), Vec::new()));
    let mut scratch = SCRATCH.lock().unwrap_or_else(|e| e.into_inner());
    let (px, other) = &mut *scratch;
    let to = |v: u8| f32::from(v) / 255.0;
    px.clear();
    px.extend(
        rgba.as_chunks::<4>()
            .0
            .iter()
            .take(w * h)
            .map(|p| texel(to(p[0]), to(p[1]), to(p[2]))),
    );
    for _ in 0..doublings {
        pass0(px, w, h, other);
        (w, h) = (w * 2, h * 2);
        pass1(other, w, h, px);
        pass2(px, w, h, other);
        std::mem::swap(px, other);
    }
    let byte = |v: f32| (v * 255.0 + 0.5) as u8;
    let out = px
        .iter()
        .flat_map(|t| [byte(t[0]), byte(t[1]), byte(t[2]), 255])
        .collect();
    (out, w as u32, h as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(w: usize, h: usize, f: impl Fn(usize, usize) -> [u8; 4]) -> Vec<u8> {
        (0..w * h).flat_map(|i| f(i % w, i / w)).collect()
    }

    #[test]
    fn a_flat_picture_stays_flat() {
        let src = picture(5, 3, |_, _| [30, 200, 90, 255]);
        for n in [1, 2] {
            let (out, w, h) = scale(&src, 5, 3, n);
            assert_eq!((w, h), (5 << n, 3 << n));
            assert!(out
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| *p == [30, 200, 90, 255]));
        }
    }

    #[test]
    fn a_staircase_becomes_a_slope() {
        // A diagonal of dark on light: doubled twice, the step's corners take blends, the dark
        // side keeps its colour away from the edge, and the picture keeps its place.
        let src = picture(8, 8, |x, y| {
            if x <= y {
                [20, 20, 20, 255]
            } else {
                [240, 240, 240, 255]
            }
        });
        let (out, w, _) = scale(&src, 8, 8, 2);
        let px = out.as_chunks::<4>().0;
        let colours: std::collections::HashSet<_> = px.iter().collect();
        assert!(colours.len() > 2, "{} colours", colours.len());
        assert_eq!(px[31 * w as usize], [20, 20, 20, 255]);
        assert_eq!(px[31], [240, 240, 240, 255]);
        // Within the colours of the picture (no ringing).
        assert!(px
            .iter()
            .all(|p| p[0] >= 20 && p[0] <= 240 && p[0] == p[1] && p[1] == p[2]));
    }
}
