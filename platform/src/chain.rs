// SPDX-License-Identifier: MIT
//! How each pixel art scaler (`render::Scale`) draws the game's picture into its place, the same
//! on every path: SDL's GPU renderer (`gpu`, render targets and a shader per pass), OpenGL
//! (`screen`, framebuffers), WebGL2 in the browser (`web/scale.js`) and the CPU (here and in
//! each scaler's module).
//!
//! - Sharp (sharp-bilinear, on every system): the picture enlarged by the largest whole factor
//!   that fits (nearest, [`sharp`], on the CPU: no shader needed), then linearly into the place;
//!   where the factor fills the place, nearest neighbour itself.
//! - OmniScale: one shader at the place's size (`shaders/omniscale.glsl`).
//! - Super-xBR: the picture doubled by three passes (`shaders/superxbr.glsl`), twice when the
//!   place is at least three times the picture's size, then enlarged linearly into the place.
//! - MMPX: the picture doubled by one pass (`shaders/mmpx.glsl`), twice as Super-xBR, then
//!   enlarged linearly into the place.
//! - CRT-Lottes: one shader at the place's size (`shaders/crt-lottes.glsl`).
//!
//! The picture is the game's own pixels: a frame of doubled pixels (this game's 320×200 picture
//! shown as 640×400) is halved first (`omniscale::picture`), and the place is the largest of the
//! picture's proportions in whole pixels (`omniscale::fit`), centred.

use crate::render::Scale;

mod list {
    include!("shader_list.rs");
}
use list::SHADER_LIST;

/// A scaler's shader (`shader_list.rs`, in its order).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Shader {
    OmniScale,
    SuperXbr0,
    SuperXbr1,
    SuperXbr2,
    Mmpx,
    Crt,
}

impl Shader {
    pub const ALL: [Shader; 6] = [
        Shader::OmniScale,
        Shader::SuperXbr0,
        Shader::SuperXbr1,
        Shader::SuperXbr2,
        Shader::Mmpx,
        Shader::Crt,
    ];

    /// Its name (`superxbr1`): its files in `OUT_DIR`, the browser's name for it.
    pub fn name(self) -> &'static str {
        SHADER_LIST[self as usize].0
    }

    /// The function its fragment shader's main calls with (the place in the output 0..1, the
    /// output's size in pixels), for the colour to store.
    pub fn function(self) -> &'static str {
        SHADER_LIST[self as usize].2
    }

    /// Its GLSL body (no version, no inputs: `IMAGE` is the sampler of its input).
    pub fn body(self) -> &'static str {
        match SHADER_LIST[self as usize].1 {
            "omniscale.glsl" => crate::OMNISCALE_GLSL,
            "superxbr.glsl" => SUPERXBR_GLSL,
            "mmpx.glsl" => MMPX_GLSL,
            "crt-lottes.glsl" => CRT_GLSL,
            f => unreachable!("{f}"),
        }
    }

    /// The shader by its index in [`Shader::ALL`].
    pub fn from_index(i: usize) -> Option<Shader> {
        Shader::ALL.get(i).copied()
    }
}

/// Super-xBR's three passes (`shaders/superxbr.glsl`).
pub const SUPERXBR_GLSL: &str = include_str!("../shaders/superxbr.glsl");

/// MMPX's pass (`shaders/mmpx.glsl`).
pub const MMPX_GLSL: &str = include_str!("../shaders/mmpx.glsl");

/// CRT-Lottes (`shaders/crt-lottes.glsl`).
pub const CRT_GLSL: &str = include_str!("../shaders/crt-lottes.glsl");

/// A pass: `shader` drawn into a picture of `size`, from the previous one (the first from the
/// game's picture).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Pass {
    pub shader: Shader,
    pub size: (u32, u32),
}

/// The last step, into the place on the screen.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Last {
    /// The last pass's picture enlarged linearly.
    Linear,
    /// A shader at the place's size.
    Shader(Shader),
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Plan {
    pub passes: Vec<Pass>,
    pub last: Last,
}

/// How often a doubling scaler doubles a `picture` shown in `place`: twice from three times
/// its size up, else once.
pub fn doublings(picture: (u32, u32), place: (u32, u32)) -> u32 {
    let f = (f64::from(place.0) / f64::from(picture.0.max(1)))
        .min(f64::from(place.1) / f64::from(picture.1.max(1)));
    if f >= 3.0 {
        2
    } else {
        1
    }
}

/// The shaders `scale` draws with (none: it is not shaders' work, smooth and sharp).
pub fn shaders(scale: Scale) -> &'static [Shader] {
    match scale {
        Scale::Smooth | Scale::Sharp => &[],
        Scale::OmniScale => &[Shader::OmniScale],
        Scale::SuperXbr => &[Shader::SuperXbr0, Shader::SuperXbr1, Shader::SuperXbr2],
        Scale::Mmpx => &[Shader::Mmpx],
        Scale::Crt => &[Shader::Crt],
    }
}

/// How `scale` draws a `picture`-sized picture into a `place`-sized place; None for those that
/// are not shaders' (smooth, sharp).
pub fn plan(scale: Scale, picture: (u32, u32), place: (u32, u32)) -> Option<Plan> {
    match scale {
        Scale::Smooth | Scale::Sharp => None,
        Scale::OmniScale | Scale::Crt => Some(Plan {
            passes: Vec::new(),
            last: Last::Shader(shaders(scale)[0]),
        }),
        Scale::SuperXbr | Scale::Mmpx => {
            let mut passes = Vec::new();
            let (mut w, mut h) = picture;
            for _ in 0..doublings(picture, place) {
                (w, h) = (w * 2, h * 2);
                for &shader in shaders(scale) {
                    passes.push(Pass {
                        shader,
                        size: (w, h),
                    });
                }
            }
            Some(Plan {
                passes,
                last: Last::Linear,
            })
        }
    }
}

/// The CPU's version of `scale` for a `picture` (RGBA, `w × h`, the game's own pixels) shown in
/// `place`: the pixels, their size, and whether they are to be enlarged linearly into the place
/// (else they are the place's size). None for those that are not shaders' (smooth, sharp) and
/// for CRT-Lottes, which has no CPU version.
pub fn cpu(
    scale: Scale,
    picture: &[u8],
    (w, h): (u32, u32),
    place: (u32, u32),
) -> Option<(Vec<u8>, u32, u32, bool)> {
    match scale {
        Scale::Smooth | Scale::Sharp => None,
        Scale::OmniScale => {
            let (px, pw, ph) = crate::omniscale::frame(picture, w, h, place);
            Some((px, pw, ph, false))
        }
        Scale::SuperXbr => {
            // Once: doubling twice takes a desktop's threads about 40 ms (docs/DEVELOPMENT.md).
            let (px, pw, ph) = crate::superxbr::scale(picture, w, h, 1);
            Some((px, pw, ph, true))
        }
        Scale::Mmpx => {
            let (px, pw, ph) = crate::mmpx::scale(picture, w, h, doublings((w, h), place));
            Some((px, pw, ph, true))
        }
        // Only as a shader: on the CPU a frame at 1080p takes 37 ms on a 16-thread laptop.
        Scale::Crt => None,
    }
}

/// Sharp-bilinear's first step (rsn8887's sharp-bilinear, public domain; libretro's
/// `sharp-bilinear-simple`): a `picture` (RGBA, `w × h`) shown in `place` enlarged by the
/// largest whole factor that fits, every pixel a block. The pixels, their size, and whether they
/// are to be enlarged linearly into the place (else the factor fills the place: drawn as they
/// are, nearest neighbour).
pub fn sharp(picture: Vec<u8>, (w, h): (u32, u32), place: (u32, u32)) -> (Vec<u8>, u32, u32, bool) {
    let k = (place.0 / w.max(1)).min(place.1 / h.max(1)).max(1);
    let (kw, kh) = (w * k, h * k);
    if (kw, kh) == place {
        return (picture, w, h, false);
    }
    if k == 1 || picture.len() < (w * h * 4) as usize {
        return (picture, w, h, true);
    }
    let (w, k) = (w as usize, k as usize);
    let mut out = vec![0u8; kw as usize * kh as usize * 4];
    for (y, block) in out.chunks_mut(w * k * k * 4).enumerate() {
        let (first, rest) = block.split_at_mut(w * k * 4);
        for (px, wide) in picture[y * w * 4..(y + 1) * w * 4]
            .chunks(4)
            .zip(first.chunks_mut(k * 4))
        {
            for to in wide.chunks_mut(4) {
                to.copy_from_slice(px);
            }
        }
        for line in rest.chunks_mut(w * k * 4) {
            line.copy_from_slice(first);
        }
    }
    (out, kw, kh, true)
}

/// `out` (rows of `width` items) filled by `row(y, line)` for each row, on threads where there
/// are threads: each takes the next few rows when it is done with its last (cores of unequal
/// speed, as a laptop's efficient and performant ones, finish together).
pub fn rows<T: Send>(out: &mut [T], width: usize, row: impl Fn(usize, &mut [T]) + Sync) {
    if width == 0 {
        return;
    }
    #[cfg(not(target_family = "wasm"))]
    {
        let height = out.len() / width;
        let n = threads().min(height).max(1);
        if n > 1 {
            // About sixteen pieces a thread.
            let piece = (height / (n * 16)).max(1);
            let work = std::sync::Mutex::new(out.chunks_mut(piece * width).enumerate());
            std::thread::scope(|s| {
                for _ in 0..n {
                    s.spawn(|| loop {
                        let next = work.lock().map(|mut w| w.next());
                        let Ok(Some((k, lines))) = next else { break };
                        for (j, line) in lines.chunks_mut(width).enumerate() {
                            row(k * piece + j, line);
                        }
                    });
                }
            });
            return;
        }
    }
    for (y, line) in out.chunks_mut(width).enumerate() {
        row(y, line);
    }
}

#[cfg(not(target_family = "wasm"))]
pub(crate) fn threads() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get().min(16))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The CPU's cost of a frame for each scaler: `RC_BENCH_PPM=frame.ppm cargo test --release
    /// -p rc-platform -- --ignored scalers_cost --nocapture` (a screenshot, `RC_SCREENSHOT`, of
    /// doubled pixels: the picture is its half); `RC_BENCH_OUT=dir` writes each scaler's picture
    /// for a 1920×1080 window there (`superxbr.ppm`, …, the size it is drawn at).
    #[test]
    #[ignore = "needs a screenshot (RC_BENCH_PPM)"]
    fn scalers_cost() {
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
        let (pic, pw, ph) = crate::omniscale::picture(rgba, w, h);
        for scale in crate::render::OFFERED.iter().copied() {
            for output in [(1280, 800), (1920, 1080), (2560, 1440), (3840, 2160)] {
                let (dw, dh) = crate::omniscale::fit(pw as usize, ph as usize, output);
                let place = (dw as u32, dh as u32);
                let n = 10;
                let t = std::time::Instant::now();
                let mut size = None;
                for _ in 0..n {
                    size = cpu(scale, &pic, (pw, ph), place).map(|(_, w, h, l)| (w, h, l));
                }
                let Some((ow, oh, linear)) = size else { break };
                println!(
                    "{scale:?} {pw}x{ph} for {output:?}: {ow}x{oh}{} in {:.2} ms",
                    if linear { " (then linearly)" } else { "" },
                    t.elapsed().as_secs_f64() * 1000.0 / f64::from(n)
                );
                if output == (1920, 1080) {
                    if let Ok(dir) = std::env::var("RC_BENCH_OUT") {
                        let (px, ow, oh, _) = cpu(scale, &pic, (pw, ph), place).unwrap();
                        let mut ppm = format!("P6\n{ow} {oh}\n255\n").into_bytes();
                        for p in px.as_chunks::<4>().0 {
                            ppm.extend_from_slice(&p[..3]);
                        }
                        let name = format!("{dir}/{scale:?}.ppm").to_lowercase();
                        std::fs::write(name, ppm).expect("write");
                    }
                }
            }
        }
    }

    #[test]
    fn the_shaders_are_listed_in_order() {
        assert_eq!(Shader::ALL.len(), SHADER_LIST.len());
        for (i, s) in Shader::ALL.into_iter().enumerate() {
            assert_eq!(s as usize, i);
            assert!(s.body().contains(&format!("vec4 {}(", s.function())));
        }
    }

    #[test]
    fn super_xbr_doubles_twice_for_a_large_place() {
        let p = plan(Scale::SuperXbr, (320, 200), (1728, 1080)).unwrap();
        assert_eq!(p.passes.len(), 6);
        assert_eq!(p.passes[5].size, (1280, 800));
        assert_eq!(p.last, Last::Linear);
        let p = plan(Scale::SuperXbr, (320, 200), (800, 500)).unwrap();
        assert_eq!(p.passes.len(), 3);
        assert_eq!(p.passes[2].size, (640, 400));
        assert!(plan(Scale::Sharp, (320, 200), (800, 500)).is_none());
        let p = plan(Scale::Mmpx, (320, 200), (1728, 1080)).unwrap();
        assert_eq!(p.passes.len(), 2);
        assert_eq!(p.passes[1].size, (1280, 800));
    }

    #[test]
    fn sharp_enlarges_by_whole_pixels() {
        // 2 × 1: red, blue.
        let pic = vec![255, 0, 0, 255, 0, 0, 255, 255];
        // A place of three times its size: nearest neighbour itself.
        assert_eq!(
            sharp(pic.clone(), (2, 1), (6, 3)),
            (pic.clone(), 2, 1, false)
        );
        // 2.5 times: twice, then linearly.
        let (px, w, h, linear) = sharp(pic.clone(), (2, 1), (5, 2));
        assert_eq!((w, h, linear), (4, 2, true));
        let red = [255, 0, 0, 255];
        let blue = [0, 0, 255, 255];
        assert_eq!(px, [red, red, blue, blue, red, red, blue, blue].concat());
        // Smaller than the picture: linearly from the picture.
        assert_eq!(sharp(pic.clone(), (2, 1), (1, 1)), (pic, 2, 1, true));
    }

    #[test]
    fn rows_fill_every_row() {
        let mut out = vec![0usize; 7 * 13];
        rows(&mut out, 7, |y, line| {
            line.iter_mut().for_each(|v| *v = y + 1)
        });
        for (i, v) in out.iter().enumerate() {
            assert_eq!(*v, i / 7 + 1);
        }
    }
}
