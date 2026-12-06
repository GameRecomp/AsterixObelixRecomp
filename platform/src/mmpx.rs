// SPDX-License-Identifier: MIT
//! MMPX on the CPU (`scale = mmpx` where no shader runs): Morgan McGuire's and Mara Gagiu's
//! style-preserving magnifier, the picture doubled once or twice as `shaders/mmpx.glsl` does it
//! on the GPU (from the paper's supplement, `MMPX.glc`; LICENSES/MMPX.txt); the renderer then
//! enlarges it linearly into its place (`chain`). Every new pixel is one of the picture's
//! colours, so both give the same picture exactly. The original's notice:
//!
//! > Copyright 2020 Morgan McGuire & Mara Gagiu.
//! > Provided under the Open Source MIT license https://opensource.org/licenses/MIT

use crate::chain::rows;

/// A colour as the original compares them: its bytes, ABGR in one word.
type Abgr = u32;

fn luma(c: Abgr) -> u32 {
    let alpha = (c & 0xFF00_0000) >> 24;
    (((c & 0x00FF_0000) >> 16) + ((c & 0x0000_FF00) >> 8) + (c & 0x0000_00FF) + 1) * (256 - alpha)
}

fn all_eq2(b: Abgr, a0: Abgr, a1: Abgr) -> bool {
    ((b ^ a0) | (b ^ a1)) == 0
}

fn all_eq3(b: Abgr, a0: Abgr, a1: Abgr, a2: Abgr) -> bool {
    ((b ^ a0) | (b ^ a1) | (b ^ a2)) == 0
}

fn all_eq4(b: Abgr, a0: Abgr, a1: Abgr, a2: Abgr, a3: Abgr) -> bool {
    ((b ^ a0) | (b ^ a1) | (b ^ a2) | (b ^ a3)) == 0
}

fn any_eq3(b: Abgr, a0: Abgr, a1: Abgr, a2: Abgr) -> bool {
    b == a0 || b == a1 || b == a2
}

fn none_eq2(b: Abgr, a0: Abgr, a1: Abgr) -> bool {
    b != a0 && b != a1
}

fn none_eq4(b: Abgr, a0: Abgr, a1: Abgr, a2: Abgr, a3: Abgr) -> bool {
    b != a0 && b != a1 && b != a2 && b != a3
}

/// The four pixels (top left, top right, bottom left, bottom right) texel (`x`, `y`) becomes;
/// `src(x, y)` reads the picture, held to its edge. The original's rules in its order.
#[allow(clippy::many_single_char_names, non_snake_case)]
fn four(src: impl Fn(i32, i32) -> Abgr, x: i32, y: i32) -> [Abgr; 4] {
    let (A, B, C) = (src(x - 1, y - 1), src(x, y - 1), src(x + 1, y - 1));
    let (D, E, F) = (src(x - 1, y), src(x, y), src(x + 1, y));
    let (G, H, I) = (src(x - 1, y + 1), src(x, y + 1), src(x + 1, y + 1));
    let (mut J, mut K, mut L, mut M) = (E, E, E, E);
    if ((A ^ E) | (B ^ E) | (C ^ E) | (D ^ E) | (F ^ E) | (G ^ E) | (H ^ E) | (I ^ E)) == 0 {
        return [J, K, L, M];
    }
    let (P, S) = (src(x, y - 2), src(x, y + 2));
    let (Q, R) = (src(x - 2, y), src(x + 2, y));
    let (Bl, Dl, El, Fl, Hl) = (luma(B), luma(D), luma(E), luma(F), luma(H));

    // 1:1 slope rules
    if (D == B && D != H && D != F)
        && (El >= Dl || E == A)
        && any_eq3(E, A, C, G)
        && ((El < Dl) || A != D || E != P || E != Q)
    {
        J = D;
    }
    if (B == F && B != D && B != H)
        && (El >= Bl || E == C)
        && any_eq3(E, A, C, I)
        && ((El < Bl) || C != B || E != P || E != R)
    {
        K = B;
    }
    if (H == D && H != F && H != B)
        && (El >= Hl || E == G)
        && any_eq3(E, A, G, I)
        && ((El < Hl) || G != H || E != S || E != Q)
    {
        L = H;
    }
    if (F == H && F != B && F != D)
        && (El >= Fl || E == I)
        && any_eq3(E, C, G, I)
        && ((El < Fl) || I != H || E != R || E != S)
    {
        M = F;
    }

    // Intersection rules
    if (E != F && all_eq4(E, C, I, D, Q) && all_eq2(F, B, H)) && (F != src(x + 3, y)) {
        (K, M) = (F, F);
    }
    if (E != D && all_eq4(E, A, G, F, R) && all_eq2(D, B, H)) && (D != src(x - 3, y)) {
        (J, L) = (D, D);
    }
    if (E != H && all_eq4(E, G, I, B, P) && all_eq2(H, D, F)) && (H != src(x, y + 3)) {
        (L, M) = (H, H);
    }
    if (E != B && all_eq4(E, A, C, H, S) && all_eq2(B, D, F)) && (B != src(x, y - 3)) {
        (J, K) = (B, B);
    }
    if Bl < El && all_eq4(E, G, H, I, S) && none_eq4(E, A, D, C, F) {
        (J, K) = (B, B);
    }
    if Hl < El && all_eq4(E, A, B, C, P) && none_eq4(E, D, G, I, F) {
        (L, M) = (H, H);
    }
    if Fl < El && all_eq4(E, A, D, G, Q) && none_eq4(E, B, C, I, H) {
        (K, M) = (F, F);
    }
    if Dl < El && all_eq4(E, C, F, I, R) && none_eq4(E, B, A, G, H) {
        (J, L) = (D, D);
    }

    // 2:1 slope rules
    if H != B {
        if H != A && H != E && H != C {
            if all_eq3(H, G, F, R) && none_eq2(H, D, src(x + 2, y - 1)) {
                L = M;
            }
            if all_eq3(H, I, D, Q) && none_eq2(H, F, src(x - 2, y - 1)) {
                M = L;
            }
        }
        if B != I && B != G && B != E {
            if all_eq3(B, A, F, R) && none_eq2(B, D, src(x + 2, y + 1)) {
                J = K;
            }
            if all_eq3(B, C, D, Q) && none_eq2(B, F, src(x - 2, y + 1)) {
                K = J;
            }
        }
    }
    if F != D {
        if D != I && D != E && D != C {
            if all_eq3(D, A, H, S) && none_eq2(D, B, src(x + 1, y + 2)) {
                J = L;
            }
            if all_eq3(D, G, B, P) && none_eq2(D, H, src(x + 1, y - 2)) {
                L = J;
            }
        }
        if F != E && F != A && F != G {
            if all_eq3(F, C, H, S) && none_eq2(F, B, src(x - 1, y + 2)) {
                K = M;
            }
            if all_eq3(F, I, B, P) && none_eq2(F, H, src(x - 1, y - 2)) {
                M = K;
            }
        }
    }
    [J, K, L, M]
}

/// `src` (`w × h`) doubled.
fn double(src: &[Abgr], w: usize, h: usize) -> Vec<Abgr> {
    let mut out = vec![0; w * h * 4];
    let at = |x: i32, y: i32| -> Abgr {
        src[y.clamp(0, h as i32 - 1) as usize * w + x.clamp(0, w as i32 - 1) as usize]
    };
    // A row of texels a call: its two rows of pixels.
    rows(&mut out, w * 4, |y, pair| {
        let (top, bottom) = pair.split_at_mut(w * 2);
        for x in 0..w {
            let [j, k, l, m] = four(at, x as i32, y as i32);
            top[x * 2] = j;
            top[x * 2 + 1] = k;
            bottom[x * 2] = l;
            bottom[x * 2 + 1] = m;
        }
    });
    out
}

/// `rgba` (`w × h`) doubled `doublings` times by MMPX: the pixels (RGBA) and their size.
pub fn scale(rgba: &[u8], w: u32, h: u32, doublings: u32) -> (Vec<u8>, u32, u32) {
    let (mut w, mut h) = (w as usize, h as usize);
    if w == 0 || h == 0 || rgba.len() < w * h * 4 {
        return (rgba.to_vec(), w as u32, h as u32);
    }
    let mut px: Vec<Abgr> = rgba.as_chunks::<4>().0[..w * h]
        .iter()
        .map(|p| u32::from_le_bytes(*p))
        .collect();
    for _ in 0..doublings {
        px = double(&px, w, h);
        (w, h) = (w * 2, h * 2);
    }
    let out = px.iter().flat_map(|p| p.to_le_bytes()).collect();
    (out, w as u32, h as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flat_picture_stays_flat() {
        let src: Vec<u8> = [30, 200, 90, 255].repeat(15);
        let (out, w, h) = scale(&src, 5, 3, 2);
        assert_eq!((w, h), (20, 12));
        assert_eq!(out, [30, 200, 90, 255].repeat(240));
    }

    #[test]
    fn a_diagonal_line_stays_one_pixel_wide_and_keeps_its_colours() {
        // A dark diagonal on light: doubled, the steps between its pixels are filled (a
        // smoother line), and no colour is new.
        let (dark, light) = ([20u8, 20, 20, 255], [240u8, 240, 240, 255]);
        let src: Vec<u8> = (0..64)
            .flat_map(|i| if i % 8 == i / 8 { dark } else { light })
            .collect();
        let (out, w, _) = scale(&src, 8, 8, 1);
        let px = out.as_chunks::<4>().0;
        assert!(px.iter().all(|p| *p == dark || *p == light));
        let darks = px.iter().filter(|p| **p == dark).count();
        // Each of the 8 dark pixels became 2×2 = 4, and the steps between got some more.
        assert!(darks > 32, "{darks}");
        assert_eq!(px[3 * w as usize + 3], dark);
    }
}
