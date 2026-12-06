// SPDX-License-Identifier: MIT
//! The window and what draws it, chosen when it opens, the first that can be had:
//!
//! 1. SDL's GPU renderer with Vulkan or Metal (`gpu`): OmniScale's shader as a render state.
//! 2. OpenGL (desktop 3.3 core, or ES 3.0 on Android, iOS and the like), drawn here: SDL's own
//!    OpenGL renderer takes no shaders of its own, so this draws the picture itself, through
//!    OmniScale's shader (`shaders/omniscale.glsl`, GLSL as it is) or a plain one.
//! 3. SDL's usual renderer (Direct3D 11, the PlayStation Vita's GXM, the software renderer, …):
//!    OmniScale on the CPU.
//!
//! `RC_RENDERER=gpu|gl|sdl` starts the search there (`sdl`: SDL's usual renderer, chosen by
//! `SDL_RENDER_DRIVER`); `gles` is `gl` with OpenGL ES 3.0, as on phones.

use crate::gpu;

/// Android, iOS and the Switch: the window is the whole screen, always.
pub const MOBILE: bool = cfg!(any(
    target_os = "android",
    target_os = "ios",
    target_os = "horizon"
));
use glow::HasContext;
use sdl3::pixels::PixelFormat;
use sdl3::render::{FRect, ScaleMode, Texture, TextureCreator, WindowCanvas};
use sdl3::video::{GLContext, GLProfile, Window, WindowContext};
use sdl3::VideoSubsystem;

/// How a picture is drawn into its place.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Draw {
    /// Enlarged smoothly (bilinear).
    Smooth,
    /// Every pixel a block (nearest; also a picture already at its size).
    Sharp,
    /// By OmniScale's shader ([`Screen::omniscale`] says whether there is one).
    OmniScale,
}

/// The pictures over the game's: each its own texture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Over {
    /// The frame rate's label.
    Label = 0,
    /// The on-screen controls, over the whole window.
    Touch = 1,
}

pub enum Screen {
    Renderer(RendererScreen),
    // Boxed: glow's table of GL's functions is large.
    Gl(Box<GlScreen>),
}

impl Screen {
    /// Open the window (`title`, its size in window coordinates) with the first renderer that
    /// can be had.
    pub fn open(video: &VideoSubsystem, title: &str, size: (u32, u32)) -> Result<Screen, String> {
        // The PlayStation Vita: SDL's renderer (on its GPU, GXM); SDL has neither its GPU
        // renderer nor OpenGL there.
        let start = std::env::var("RC_RENDERER")
            .unwrap_or_else(|_| if cfg!(target_os = "vita") { "sdl" } else { "" }.into());
        let build = |opengl: bool| {
            let mut b = video.window(title, size.0, size.1);
            b.position_centered().resizable().high_pixel_density();
            // Android, iOS, the Switch: the whole screen from the start (SDL hides the system bars,
            // sticky immersive, only for a fullscreen window), never a window: a switch later
            // resizes the surface while the game draws.
            if MOBILE {
                b.fullscreen();
            }
            if opengl {
                b.opengl();
            }
            b.build().map_err(|x| x.to_string())
        };
        if !matches!(start.as_str(), "gl" | "gles" | "sdl") && gpu::available() {
            let (canvas, omniscale) = gpu::canvas(build(false)?);
            return Ok(Screen::Renderer(RendererScreen::new(canvas, omniscale)));
        }
        if start != "sdl" {
            let es = start == "gles"
                || cfg!(any(
                    target_os = "android",
                    target_os = "ios",
                    target_os = "horizon"
                ));
            let attr = video.gl_attr();
            if es {
                attr.set_context_profile(GLProfile::GLES);
                attr.set_context_version(3, 0);
            } else {
                attr.set_context_profile(GLProfile::Core);
                attr.set_context_version(3, 3);
            }
            let window = build(true)?;
            match GlScreen::new(video, window, es) {
                Ok(s) => return Ok(Screen::Gl(Box::new(s))),
                Err((window, why)) => {
                    eprintln!("SDL: no OpenGL ({why}): SDL's renderer, OmniScale on the CPU");
                    return Ok(Screen::Renderer(RendererScreen::new(
                        window.into_canvas(),
                        None,
                    )));
                }
            }
        }
        Ok(Screen::Renderer(RendererScreen::new(
            build(false)?.into_canvas(),
            None,
        )))
    }

    pub fn window(&self) -> &Window {
        match self {
            Screen::Renderer(s) => s.canvas.window(),
            Screen::Gl(s) => &s.window,
        }
    }

    pub fn window_mut(&mut self) -> &mut Window {
        match self {
            Screen::Renderer(s) => s.canvas.window_mut(),
            Screen::Gl(s) => &mut s.window,
        }
    }

    /// The drawable's size in pixels (larger than the window's on high density displays).
    pub fn output_size(&self) -> (u32, u32) {
        match self {
            Screen::Renderer(s) => s.canvas.output_size().unwrap_or((0, 0)),
            Screen::Gl(s) => s.window.size_in_pixels(),
        }
    }

    /// Whether OmniScale's shader runs here ([`Draw::OmniScale`]); else it is the CPU's.
    pub fn omniscale(&self) -> bool {
        match self {
            Screen::Renderer(s) => s.omniscale.is_some(),
            Screen::Gl(s) => s.omniscale.is_some(),
        }
    }

    /// A screen of colour `bars` (the letterbox's) with `pixels` (RGBA, `w × h`) drawn into
    /// `dst` (output pixels).
    pub fn draw(
        &mut self,
        pixels: &[u8],
        (w, h): (u32, u32),
        dst: FRect,
        how: Draw,
        bars: [u8; 3],
    ) -> Result<(), String> {
        match self {
            Screen::Renderer(s) => s.draw(pixels, (w, h), dst, how, bars),
            Screen::Gl(s) => {
                s.draw(pixels, (w, h), dst, how, bars);
                Ok(())
            }
        }
    }

    /// A picture (RGBA, straight alpha, `w × h`) over what is drawn, into `dst`, pixel for pixel
    /// or enlarged by whole pixels, in its own `slot`: uploaded only when `key` (its content)
    /// changes, so a picture that stays the same costs only its drawing.
    pub fn draw_over(
        &mut self,
        slot: Over,
        pixels: &[u8],
        key: u64,
        (w, h): (u32, u32),
        dst: FRect,
    ) -> Result<(), String> {
        match self {
            Screen::Renderer(s) => s.draw_over(slot, pixels, key, (w, h), dst),
            Screen::Gl(s) => {
                s.draw_over(slot, pixels, key, (w, h), dst);
                Ok(())
            }
        }
    }

    /// The picture drawn, into a BMP file.
    pub fn save(&self, path: &str) -> Result<(), String> {
        match self {
            Screen::Renderer(s) => s
                .canvas
                .read_pixels(None)
                .and_then(|p| p.save_bmp(path))
                .map_err(|x| x.to_string()),
            Screen::Gl(s) => s.save(path),
        }
    }

    pub fn present(&mut self) {
        match self {
            Screen::Renderer(s) => {
                s.canvas.present();
            }
            Screen::Gl(s) => s.window.gl_swap_window(),
        }
    }
}

/// A picture over the game's: its texture, size and content key.
type OverTexture = (Texture<'static>, (u32, u32), u64);

/// An SDL renderer: the GPU renderer (with OmniScale's shader) or SDL's usual one.
pub struct RendererScreen {
    canvas: WindowCanvas,
    // One for the program's life (a texture borrows its creator).
    creator: &'static TextureCreator<WindowContext>,
    texture: Option<(Texture<'static>, (u32, u32))>,
    /// The pictures over the game's ([`Screen::draw_over`]): texture, size and content key.
    over: [Option<OverTexture>; 2],
    omniscale: Option<gpu::OmniScale>,
}

impl RendererScreen {
    fn new(canvas: WindowCanvas, omniscale: Option<gpu::OmniScale>) -> Self {
        let creator = Box::leak(Box::new(canvas.texture_creator()));
        RendererScreen {
            canvas,
            creator,
            texture: None,
            over: [None, None],
            omniscale,
        }
    }

    fn draw(
        &mut self,
        pixels: &[u8],
        size: (u32, u32),
        dst: FRect,
        how: Draw,
        bars: [u8; 3],
    ) -> Result<(), String> {
        let e = |x: &dyn std::fmt::Display| x.to_string();
        if self.texture.as_ref().is_none_or(|t| t.1 != size) {
            let t = self
                .creator
                .create_texture_streaming(PixelFormat::RGBA32, size.0, size.1)
                .map_err(|x| e(&x))?;
            self.texture = Some((t, size));
        }
        let (t, _) = self.texture.as_mut().expect("texture");
        t.set_scale_mode(if how == Draw::Smooth {
            ScaleMode::Linear
        } else {
            ScaleMode::Nearest
        });
        t.update(None, pixels, size.0 as usize * 4)
            .map_err(|x| e(&x))?;
        self.canvas.set_draw_color((bars[0], bars[1], bars[2]));
        self.canvas.clear();
        match (&self.omniscale, how) {
            (Some(o), Draw::OmniScale) => o.copy(&mut self.canvas, t, dst),
            _ => self.canvas.copy(t, None, dst).map_err(|x| e(&x)),
        }
    }
}

impl RendererScreen {
    fn draw_over(
        &mut self,
        slot: Over,
        pixels: &[u8],
        key: u64,
        size: (u32, u32),
        dst: FRect,
    ) -> Result<(), String> {
        let e = |x: &dyn std::fmt::Display| x.to_string();
        let over = &mut self.over[slot as usize];
        if over.as_ref().is_none_or(|t| t.1 != size) {
            let mut t = self
                .creator
                .create_texture_streaming(PixelFormat::RGBA32, size.0, size.1)
                .map_err(|x| e(&x))?;
            t.set_blend_mode(sdl3::render::BlendMode::Blend);
            t.set_scale_mode(ScaleMode::Nearest);
            t.update(None, pixels, size.0 as usize * 4)
                .map_err(|x| e(&x))?;
            *over = Some((t, size, key));
        }
        let (t, _, k) = over.as_mut().expect("texture");
        if *k != key {
            t.update(None, pixels, size.0 as usize * 4)
                .map_err(|x| e(&x))?;
            *k = key;
        }
        self.canvas.copy(t, None, dst).map_err(|x| e(&x))
    }
}

/// The window drawn with OpenGL by this module.
pub struct GlScreen {
    gl: glow::Context,
    // Dropped after `gl`'s last use, before the window.
    _context: GLContext,
    window: Window,
    vao: glow::VertexArray,
    texture: glow::Texture,
    size: (u32, u32),
    /// The pictures over the game's ([`Screen::draw_over`]), each its size and content key.
    over: [(glow::Texture, (u32, u32), u64); 2],
    plain: Program,
    omniscale: Option<Program>,
}

struct Program {
    program: glow::Program,
    image: Option<glow::UniformLocation>,
    output: Option<glow::UniformLocation>,
}

/// The quad covering the viewport, from the vertex numbers (no buffers); `v_uv` the
/// texture's coordinate, its top row at the top.
const VERTEX: &str = "
out vec2 v_uv;
void main() {
  vec2 corner = vec2(float(gl_VertexID & 1), float(gl_VertexID >> 1));
  v_uv = vec2(corner.x, 1.0 - corner.y);
  gl_Position = vec4(corner * 2.0 - 1.0, 0.0, 1.0);
}
";

const PLAIN: &str = "
in vec2 v_uv;
uniform sampler2D image;
out vec4 o_color;
void main() { o_color = texture(image, v_uv); }
";

const OMNISCALE_HEAD: &str = "
in vec2 v_uv;
uniform sampler2D image;
uniform vec2 output_resolution;
out vec4 o_color;
#define IMAGE image
";

const OMNISCALE_MAIN: &str = "
void main() {
  vec2 input_resolution = vec2(textureSize(image, 0));
  o_color = pow(scale(v_uv, input_resolution, output_resolution), vec4(1.0 / GAMMA));
}
";

impl GlScreen {
    fn new(video: &VideoSubsystem, window: Window, es: bool) -> Result<Self, (Window, String)> {
        let context = match window.gl_create_context() {
            Ok(c) => c,
            Err(x) => return Err((window, x.to_string())),
        };
        if let Err(x) = window.gl_make_current(&context) {
            return Err((window, x.to_string()));
        }
        // SAFETY: the context is current on this thread; SDL's loader returns GL's functions
        // (null for those it lacks, which glow leaves unloaded).
        let gl = unsafe {
            glow::Context::from_loader_function_cstr(|name| {
                video
                    .gl_get_proc_address(&name.to_string_lossy())
                    .map_or(std::ptr::null(), |f| f as *const _)
            })
        };
        let version = gl.version().clone();
        if version.major < 3 {
            return Err((
                window,
                format!("OpenGL {}.{} (3 needed)", version.major, version.minor),
            ));
        }
        let _ = video.gl_set_swap_interval(sdl3::video::SwapInterval::VSync);
        let head = if es {
            "#version 300 es\nprecision highp float;\nprecision highp int;\n"
        } else {
            "#version 330 core\n"
        };
        let plain = match program(&gl, head, PLAIN) {
            Ok(p) => p,
            Err(x) => return Err((window, x)),
        };
        let fragment = format!("{OMNISCALE_HEAD}{}{OMNISCALE_MAIN}", crate::OMNISCALE_GLSL);
        let omniscale = program(&gl, head, &fragment)
            .map_err(|x| eprintln!("SDL: OpenGL without OmniScale's shader ({x}): on the CPU"))
            .ok();
        // SAFETY: the context is current; the objects are made for it.
        let made = unsafe {
            (
                gl.create_vertex_array(),
                gl.create_texture(),
                gl.create_texture(),
                gl.create_texture(),
            )
        };
        let (vao, texture, over) = match made {
            (Ok(v), Ok(t), Ok(o), Ok(p)) => (v, t, [(o, (0, 0), 0), (p, (0, 0), 0)]),
            (Err(x), _, _, _) | (_, Err(x), _, _) | (_, _, Err(x), _) | (_, _, _, Err(x)) => {
                return Err((window, x));
            }
        };
        eprintln!(
            "SDL: OpenGL{} {}.{}{}",
            if es { " ES" } else { "" },
            version.major,
            version.minor,
            if omniscale.is_some() {
                ", OmniScale on the GPU"
            } else {
                ""
            }
        );
        Ok(GlScreen {
            gl,
            _context: context,
            window,
            vao,
            texture,
            size: (0, 0),
            over,
            plain,
            omniscale,
        })
    }

    fn draw(&mut self, pixels: &[u8], (w, h): (u32, u32), dst: FRect, how: Draw, bars: [u8; 3]) {
        let gl = &self.gl;
        let (ow, oh) = self.window.size_in_pixels();
        let program = match (&self.omniscale, how) {
            (Some(p), Draw::OmniScale) => p,
            _ => &self.plain,
        };
        let filter = if how == Draw::Smooth {
            glow::LINEAR
        } else {
            glow::NEAREST
        } as i32;
        // The place in whole pixels; GL's rows count from the bottom.
        let (x, y) = (dst.x.round() as i32, dst.y.round() as i32);
        let (dw, dh) = (dst.w.round() as i32, dst.h.round() as i32);
        // SAFETY: the context is current on this (the window's) thread; `pixels` holds
        // `w × h` RGBA pixels, read with an alignment of one.
        unsafe {
            gl.viewport(0, 0, ow as i32, oh as i32);
            let c = |v: u8| f32::from(v) / 255.0;
            gl.clear_color(c(bars[0]), c(bars[1]), c(bars[2]), 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.texture));
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            let data = glow::PixelUnpackData::Slice(Some(pixels));
            if self.size != (w, h) {
                gl.tex_image_2d(
                    glow::TEXTURE_2D,
                    0,
                    glow::RGBA8 as i32,
                    w as i32,
                    h as i32,
                    0,
                    glow::RGBA,
                    glow::UNSIGNED_BYTE,
                    data,
                );
                self.size = (w, h);
                for p in [glow::TEXTURE_WRAP_S, glow::TEXTURE_WRAP_T] {
                    gl.tex_parameter_i32(glow::TEXTURE_2D, p, glow::CLAMP_TO_EDGE as i32);
                }
            } else {
                let (w, h) = (w as i32, h as i32);
                gl.tex_sub_image_2d(
                    glow::TEXTURE_2D,
                    0,
                    0,
                    0,
                    w,
                    h,
                    glow::RGBA,
                    glow::UNSIGNED_BYTE,
                    data,
                );
            }
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, filter);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, filter);
            gl.viewport(x, oh as i32 - y - dh, dw, dh);
            gl.use_program(Some(program.program));
            gl.uniform_1_i32(program.image.as_ref(), 0);
            gl.uniform_2_f32(program.output.as_ref(), dw as f32, dh as f32);
            gl.bind_vertex_array(Some(self.vao));
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
        }
    }

    fn draw_over(&mut self, slot: Over, pixels: &[u8], key: u64, (w, h): (u32, u32), dst: FRect) {
        let gl = &self.gl;
        let (_, oh) = self.window.size_in_pixels();
        let (x, y) = (dst.x.round() as i32, dst.y.round() as i32);
        let (dw, dh) = (dst.w.round() as i32, dst.h.round() as i32);
        let (texture, size, k) = &mut self.over[slot as usize];
        let upload = *size != (w, h) || *k != key;
        (*size, *k) = ((w, h), key);
        // SAFETY: the context is current on this thread; `pixels` holds `w × h` RGBA pixels.
        unsafe {
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(*texture));
            if upload {
                gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
                gl.tex_image_2d(
                    glow::TEXTURE_2D,
                    0,
                    glow::RGBA8 as i32,
                    w as i32,
                    h as i32,
                    0,
                    glow::RGBA,
                    glow::UNSIGNED_BYTE,
                    glow::PixelUnpackData::Slice(Some(pixels)),
                );
            }
            for (p, v) in [
                (glow::TEXTURE_MIN_FILTER, glow::NEAREST),
                (glow::TEXTURE_MAG_FILTER, glow::NEAREST),
                (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
            ] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, p, v as i32);
            }
            gl.viewport(x, oh as i32 - y - dh, dw, dh);
            gl.enable(glow::BLEND);
            gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
            gl.use_program(Some(self.plain.program));
            gl.uniform_1_i32(self.plain.image.as_ref(), 0);
            gl.bind_vertex_array(Some(self.vao));
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            gl.disable(glow::BLEND);
        }
    }

    fn save(&self, path: &str) -> Result<(), String> {
        let (w, h) = self.window.size_in_pixels();
        let row = w as usize * 4;
        let mut px = vec![0u8; row * h as usize];
        // SAFETY: the context is current; `px` holds the drawable's RGBA pixels.
        unsafe {
            self.gl.pixel_store_i32(glow::PACK_ALIGNMENT, 1);
            self.gl.read_pixels(
                0,
                0,
                w as i32,
                h as i32,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelPackData::Slice(Some(&mut px)),
            );
        }
        // GL's rows start at the bottom.
        let mut flipped: Vec<u8> = px.chunks(row).rev().flatten().copied().collect();
        sdl3::surface::Surface::from_data(&mut flipped, w, h, row as u32, PixelFormat::RGBA32)
            .and_then(|s| s.save_bmp(path))
            .map_err(|x| x.to_string())
    }
}

/// A program of [`VERTEX`] and `fragment`, both after `head` (the GLSL version).
fn program(gl: &glow::Context, head: &str, fragment: &str) -> Result<Program, String> {
    // SAFETY: the context is current; the objects are made for it.
    unsafe {
        let program = gl.create_program()?;
        for (kind, text) in [
            (glow::VERTEX_SHADER, VERTEX),
            (glow::FRAGMENT_SHADER, fragment),
        ] {
            let s = gl.create_shader(kind)?;
            gl.shader_source(s, &format!("{head}{text}"));
            gl.compile_shader(s);
            if !gl.get_shader_compile_status(s) {
                return Err(gl.get_shader_info_log(s));
            }
            gl.attach_shader(program, s);
        }
        gl.link_program(program);
        if !gl.get_program_link_status(program) {
            return Err(gl.get_program_info_log(program));
        }
        Ok(Program {
            program,
            image: gl.get_uniform_location(program, "image"),
            output: gl.get_uniform_location(program, "output_resolution"),
        })
    }
}
