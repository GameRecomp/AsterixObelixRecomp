// SPDX-License-Identifier: MIT
//! The window and what draws it, chosen when it opens, the first that can be had:
//!
//! 1. SDL's GPU renderer with Vulkan or Metal (`gpu`): the scalers' shaders as render states,
//!    their passes drawn into render targets.
//! 2. OpenGL (desktop 3.3 core, or ES 3.0 on Android, iOS and the like), drawn here: SDL's own
//!    OpenGL renderer takes no shaders of its own, so this draws the picture itself, through
//!    the scalers' shaders (`shaders/`, GLSL as it is; passes into framebuffers) or a plain one.
//! 3. SDL's usual renderer (Direct3D 11, the PlayStation Vita's GXM, the software renderer, …):
//!    the scalers on the CPU.
//!
//! How each scaler goes from the picture to the window, the same on every path: `chain`.
//!
//! `RC_RENDERER=gpu|gl|sdl` starts the search there (`sdl`: SDL's usual renderer, chosen by
//! `SDL_RENDER_DRIVER`); `gles` is `gl` with OpenGL ES 3.0, as on phones.

use crate::chain::{self, Last, Shader};
use crate::gpu;
use crate::render::Scale;

/// Android, iOS and the Switch: the window is the whole screen, always.
pub const MOBILE: bool = cfg!(any(
    target_os = "android",
    target_os = "ios",
    target_os = "horizon"
));
use glow::HasContext;
use sdl3::pixels::PixelFormat;
use sdl3::render::{FRect, ScaleMode, Texture, TextureCreator, WindowCanvas};
use sdl3::sys::render::{
    SDL_RenderTexture, SDL_SetRenderTarget, SDL_SetTextureScaleMode, SDL_Texture,
};
use sdl3::sys::surface::SDL_ScaleMode;
use sdl3::video::{GLContext, GLProfile, Window, WindowContext};
use sdl3::VideoSubsystem;

/// How a picture is drawn into its place.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Draw {
    /// Enlarged smoothly (bilinear).
    Smooth,
    /// Every pixel a block (nearest; also a picture already at its size).
    Sharp,
    /// By a scaler's shaders (`chain::plan`; [`Screen::shades`] says whether they run here),
    /// the picture its own pixels.
    Shaded(Scale),
}

/// The pictures over the game's: each its own texture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Over {
    /// The frame rate's label.
    Label = 0,
    /// The on-screen controls, over the whole window.
    Touch = 1,
}

/// A frame made ready to draw ([`Screen::prepare`]): its pixels (RGBA), their size, their place
/// and how they are drawn.
pub type Prepared = (Vec<u8>, u32, u32, FRect, Draw);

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
        Screen::open_from(video, title, size, &start)
    }

    /// [`Screen::open`] with the search starting at `start` (as `RC_RENDERER`).
    pub fn open_from(
        video: &VideoSubsystem,
        title: &str,
        size: (u32, u32),
        start: &str,
    ) -> Result<Screen, String> {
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
        if !matches!(start, "gl" | "gles" | "sdl") && gpu::available() {
            let (canvas, shaders) = gpu::canvas(build(false)?);
            return Ok(Screen::Renderer(RendererScreen::new(canvas, shaders)));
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
                    eprintln!("SDL: no OpenGL ({why}): SDL's renderer, the scalers on the CPU");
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

    /// Whether `scale`'s shaders run here ([`Draw::Shaded`]); else it is the CPU's.
    pub fn shades(&self, scale: Scale) -> bool {
        let all = chain::shaders(scale);
        !all.is_empty()
            && all.iter().all(|&shader| match self {
                Screen::Renderer(s) => s.shaders.as_ref().is_some_and(|x| x.has(shader)),
                Screen::Gl(s) => s.programs[shader as usize].is_some(),
            })
    }

    /// A frame (RGBA, `fw × fh`) made ready for [`Screen::draw`] by `scale`: the pixels, their
    /// size, their place (output pixels) and how they are drawn. Smooth: the frame letterboxed.
    /// Sharp: `chain::sharp`. The pixel art scalers (`chain`): where their shaders run they are given the
    /// game's picture (a frame of doubled pixels halved), drawn into the largest place of its
    /// proportions in whole pixels, centred; else the picture is scaled here, on the CPU.
    pub fn prepare(&self, scale: Scale, rgba: Vec<u8>, (fw, fh): (u32, u32)) -> Prepared {
        // CRT-Lottes has no CPU version: without its shader, OmniScale.
        let scale = if scale == Scale::Crt && !self.shades(scale) {
            Scale::OmniScale
        } else {
            scale
        };
        let output = self.output_size();
        let (ow, oh) = output;
        let centred = |(dw, dh): (u32, u32)| {
            FRect::new(
                (ow.saturating_sub(dw) / 2) as f32,
                (oh.saturating_sub(dh) / 2) as f32,
                dw as f32,
                dh as f32,
            )
        };
        let fit = |w: u32, h: u32| {
            let (dw, dh) = crate::omniscale::fit(w as usize, h as usize, output);
            (dw as u32, dh as u32)
        };
        if scale == Scale::Smooth {
            let (x, y, w, h) = crate::letterbox(fw, fh, ow, oh);
            (rgba, fw, fh, FRect::new(x, y, w, h), Draw::Smooth)
        } else if scale == Scale::Sharp {
            // Sharp-bilinear: whole pixels by the largest factor that fits, then linearly.
            let (pic, pw, ph) = crate::omniscale::picture(rgba, fw, fh);
            let place = fit(pw, ph);
            let (px, w, h, linear) = chain::sharp(pic, (pw, ph), place);
            let how = if linear { Draw::Smooth } else { Draw::Sharp };
            (px, w, h, centred(place), how)
        } else if self.shades(scale) {
            let (pic, w, h) = crate::omniscale::picture(rgba, fw, fh);
            (pic, w, h, centred(fit(w, h)), Draw::Shaded(scale))
        } else if scale == Scale::OmniScale {
            // Drawn at the window's size, pixel for pixel (with no room to enlarge, the frame
            // itself shown smaller).
            let (px, w, h) = crate::omniscale::frame(&rgba, fw, fh, output);
            let place = if w <= ow && h <= oh {
                (w, h)
            } else {
                fit(w, h)
            };
            (px, w, h, centred(place), Draw::Sharp)
        } else {
            let (pic, pw, ph) = crate::omniscale::picture(rgba, fw, fh);
            let place = fit(pw, ph);
            match chain::cpu(scale, &pic, (pw, ph), place) {
                // Enlarged linearly into its place.
                Some((px, w, h, true)) => (px, w, h, centred(place), Draw::Smooth),
                // At its place's size.
                Some((px, w, h, false)) => (px, w, h, centred((w, h)), Draw::Sharp),
                None => (pic, pw, ph, centred(place), Draw::Smooth),
            }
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

    /// The renderer opened anew on the same window, of the same kind (SDL's GPU renderer, OpenGL
    /// or OpenGL ES, SDL's usual one): its graphics context or the window's surface was lost
    /// (Android back from the background, a lost device), and with it everything drawn on it.
    /// Where the kind no longer opens, SDL's usual renderer.
    pub fn rebuild(self, video: &VideoSubsystem) -> Screen {
        match self {
            Screen::Renderer(s) => {
                // SDL's GPU renderer is the one with the scalers' shaders.
                let gpu = s.shaders.is_some();
                let window = s.into_window();
                if gpu && gpu::available() {
                    let (canvas, shaders) = gpu::canvas(window);
                    Screen::Renderer(RendererScreen::new(canvas, shaders))
                } else {
                    Screen::Renderer(RendererScreen::new(canvas_for(window), None))
                }
            }
            Screen::Gl(s) => {
                let es = s.es;
                match GlScreen::new(video, s.into_window(), es) {
                    Ok(g) => Screen::Gl(Box::new(g)),
                    Err((window, why)) => {
                        eprintln!("SDL: no OpenGL again ({why}): SDL's renderer");
                        Screen::Renderer(RendererScreen::new(canvas_for(window), None))
                    }
                }
            }
        }
    }

    /// Whether the window has what a renderer needs: on Android its surface, which exists again
    /// only some time after the app is back in the foreground.
    pub fn surface_ready(&self) -> bool {
        #[cfg(target_os = "android")]
        {
            // SAFETY: the window is alive; the property is SDL's, read only.
            unsafe {
                use sdl3::sys::properties::SDL_GetPointerProperty;
                use sdl3::sys::video::{
                    SDL_GetWindowProperties, SDL_PROP_WINDOW_ANDROID_WINDOW_POINTER,
                };
                !SDL_GetPointerProperty(
                    SDL_GetWindowProperties(self.window().raw()),
                    SDL_PROP_WINDOW_ANDROID_WINDOW_POINTER,
                    std::ptr::null_mut(),
                )
                .is_null()
            }
        }
        #[cfg(not(target_os = "android"))]
        true
    }

    /// The textures and render targets made and filled again at the next drawing: SDL lost them
    /// (its render device or its targets reset; Android back from the background, where the
    /// screen stayed black: the frame's texture, the pictures over it and a scaler's passes
    /// were the lost ones, uploaded only when their content changed).
    pub fn reset(&mut self) {
        match self {
            Screen::Renderer(s) => {
                s.texture = None;
                s.over = [None, None];
                s.targets.clear();
            }
            Screen::Gl(s) => {
                s.size = (0, 0);
                for o in &mut s.over {
                    o.1 = (0, 0);
                }
                for t in &mut s.targets {
                    t.2 = (0, 0);
                }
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
        let (mut px, w, h) = self.read()?;
        sdl3::surface::Surface::from_data(&mut px, w, h, w * 4, PixelFormat::RGBA32)
            .and_then(|s| s.save_bmp(path))
            .map_err(|x| x.to_string())
    }

    /// The picture drawn: its pixels (RGBA, the top row first) and size.
    pub fn read(&self) -> Result<(Vec<u8>, u32, u32), String> {
        match self {
            Screen::Renderer(s) => {
                let surface = s
                    .canvas
                    .read_pixels(None)
                    .and_then(|p| p.convert_format(PixelFormat::RGBA32))
                    .map_err(|x| x.to_string())?;
                let (w, h, pitch) = (surface.width(), surface.height(), surface.pitch());
                let px = surface.with_lock(|b| {
                    b.chunks(pitch as usize)
                        .take(h as usize)
                        .flat_map(|row| &row[..w as usize * 4])
                        .copied()
                        .collect()
                });
                Ok((px, w, h))
            }
            Screen::Gl(s) => Ok(s.read()),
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

/// An SDL renderer: the GPU renderer (with the scalers' shaders) or SDL's usual one.
pub struct RendererScreen {
    canvas: WindowCanvas,
    // One for the program's life (a texture borrows its creator).
    creator: &'static TextureCreator<WindowContext>,
    texture: Option<(Texture<'static>, (u32, u32))>,
    /// The pictures over the game's ([`Screen::draw_over`]): texture, size and content key.
    over: [Option<OverTexture>; 2],
    shaders: Option<gpu::Shaders>,
    /// The render targets of a scaler's passes, one a pass, each with its size.
    targets: Vec<(Texture<'static>, (u32, u32))>,
}

/// SDL's usual renderer for `window`: tried again for a while where it does not open at once (a
/// window whose surface or device is still coming back), never given up silently.
pub fn canvas_for(window: Window) -> WindowCanvas {
    for _ in 0..50 {
        // SAFETY: the window is alive; a renderer it gets is handed to the canvas, which owns it.
        let raw = unsafe { sdl3::sys::render::SDL_CreateRenderer(window.raw(), std::ptr::null()) };
        if !raw.is_null() {
            // SAFETY: a renderer just made for this window.
            return unsafe { WindowCanvas::from_window_and_renderer(window, raw) };
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    panic!("SDL: no renderer for the window ({})", sdl3::get_error());
}

impl RendererScreen {
    fn new(canvas: WindowCanvas, shaders: Option<gpu::Shaders>) -> Self {
        let creator = Box::leak(Box::new(canvas.texture_creator()));
        RendererScreen {
            canvas,
            creator,
            texture: None,
            over: [None, None],
            shaders,
            targets: Vec::new(),
        }
    }

    /// The window back, the renderer and its textures gone. The texture creator lives on
    /// (leaked, the textures borrow it) and holds SDL's renderer with it, so the renderer is
    /// destroyed here: a new one is made for the window.
    fn into_window(mut self) -> Window {
        self.texture = None;
        self.over = [None, None];
        self.targets.clear();
        let raw = self.canvas.raw();
        let window = self.canvas.into_window();
        // SAFETY: the renderer is the canvas's, whose textures are all destroyed above; nothing
        // uses it after (the leaked creator is never used or dropped again).
        unsafe { sdl3::sys::render::SDL_DestroyRenderer(raw) };
        window
    }

    /// Pass `i`'s render target, of `size` (made again when its size changes).
    fn target(&mut self, i: usize, size: (u32, u32)) -> Result<*mut SDL_Texture, String> {
        if self.targets.get(i).is_none_or(|t| t.1 != size) {
            let mut t = self
                .creator
                .create_texture_target(PixelFormat::RGBA32, size.0, size.1)
                .map_err(|x| x.to_string())?;
            t.set_blend_mode(sdl3::render::BlendMode::None);
            if i < self.targets.len() {
                self.targets[i] = (t, size);
            } else {
                self.targets.push((t, size));
            }
        }
        Ok(self.targets[i].0.raw())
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
        let picture = t.raw();
        let place = (dst.w.round() as u32, dst.h.round() as u32);
        let plan = match how {
            Draw::Shaded(scale) if self.shaders.is_some() => chain::plan(scale, size, place),
            _ => None,
        };
        let Some(plan) = plan else {
            self.canvas.set_draw_color((bars[0], bars[1], bars[2]));
            self.canvas.clear();
            let t = &self.texture.as_ref().expect("texture").0;
            return self.canvas.copy(t, None, dst).map_err(|x| e(&x));
        };
        // The passes, each into its render target.
        let mut src = picture;
        for (i, pass) in plan.passes.iter().enumerate() {
            let target = self.target(i, pass.size)?;
            let shaders = self.shaders.as_ref().expect("shaders");
            let size = (pass.size.0 as f32, pass.size.1 as f32);
            // SAFETY: `target` is a render target of this renderer, alive in `targets`.
            unsafe { SDL_SetRenderTarget(self.canvas.raw(), target) };
            // SAFETY: `src` is the picture's texture or the last pass's target, alive in `self`.
            let r = unsafe { shaders.draw(&mut self.canvas, pass.shader, src, None, size) };
            // SAFETY: back to the window.
            unsafe { SDL_SetRenderTarget(self.canvas.raw(), std::ptr::null_mut()) };
            r?;
            src = target;
        }
        self.canvas.set_draw_color((bars[0], bars[1], bars[2]));
        self.canvas.clear();
        match plan.last {
            Last::Linear => {
                let dst = dst.to_ll();
                // SAFETY: `src` is the picture's texture or a render target, alive in `self`.
                let ok = unsafe {
                    SDL_SetTextureScaleMode(src, SDL_ScaleMode::LINEAR)
                        && SDL_RenderTexture(self.canvas.raw(), src, std::ptr::null(), &dst)
                };
                if ok {
                    Ok(())
                } else {
                    Err(sdl3::get_error().to_string())
                }
            }
            Last::Shader(shader) => {
                let shaders = self.shaders.as_ref().expect("shaders");
                // SAFETY: `src` is the picture's texture or a render target, alive in `self`.
                unsafe { shaders.draw(&mut self.canvas, shader, src, Some(dst), (dst.w, dst.h)) }
            }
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
    /// The scalers' shaders (`Shader::ALL`'s order), those that compiled.
    programs: Vec<Option<Program>>,
    /// The framebuffers of a scaler's passes, one a pass: framebuffer, its texture, its size.
    targets: Vec<(glow::Framebuffer, glow::Texture, (u32, u32))>,
    /// OpenGL ES (opened as such again by [`Screen::rebuild`]).
    es: bool,
}

struct Program {
    program: glow::Program,
    image: Option<glow::UniformLocation>,
    output: Option<glow::UniformLocation>,
    flip: Option<glow::UniformLocation>,
}

/// The quad covering the viewport, from the vertex numbers (no buffers); `v_uv` the
/// texture's coordinate: drawn into the window (`flip`) its top row at the top, into a
/// framebuffer its top row at the framebuffer's first, as the pictures uploaded have theirs.
const VERTEX: &str = "
uniform float flip;
out vec2 v_uv;
void main() {
  vec2 corner = vec2(float(gl_VertexID & 1), float(gl_VertexID >> 1));
  v_uv = vec2(corner.x, flip > 0.5 ? 1.0 - corner.y : corner.y);
  gl_Position = vec4(corner * 2.0 - 1.0, 0.0, 1.0);
}
";

const PLAIN: &str = "
in vec2 v_uv;
uniform sampler2D image;
out vec4 o_color;
void main() { o_color = texture(image, v_uv); }
";

/// A scaler's shader: this, its body (`Shader::body`), then a main calling its function.
const SHADER_HEAD: &str = "
in vec2 v_uv;
uniform sampler2D image;
uniform vec2 output_resolution;
out vec4 o_color;
#define IMAGE image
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
        let programs: Vec<Option<Program>> = Shader::ALL
            .into_iter()
            .map(|shader| {
                let fragment = format!(
                    "{SHADER_HEAD}{}\nvoid main() {{ o_color = {}(v_uv, output_resolution); }}\n",
                    shader.body(),
                    shader.function()
                );
                program(&gl, head, &fragment)
                    .map_err(|x| {
                        eprintln!("SDL: OpenGL without the {} shader ({x})", shader.name())
                    })
                    .ok()
            })
            .collect();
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
            if programs.iter().all(Option::is_some) {
                ", the scalers on the GPU"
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
            programs,
            targets: Vec::new(),
            es,
        })
    }

    /// The window back, the context and its objects gone (with the context, or lost already).
    fn into_window(self) -> Window {
        let GlScreen {
            gl,
            _context,
            window,
            ..
        } = self;
        drop(gl);
        drop(_context);
        window
    }

    /// Pass `i`'s framebuffer and its texture, of `size` (made again when its size changes).
    fn target(&mut self, i: usize, size: (u32, u32)) -> (glow::Framebuffer, glow::Texture) {
        let gl = &self.gl;
        if let Some(&(fb, t, s)) = self.targets.get(i) {
            if s == size {
                return (fb, t);
            }
        }
        // SAFETY: the context is current; the objects are made for it (the old ones deleted).
        unsafe {
            if let Some(&(fb, t, _)) = self.targets.get(i) {
                gl.delete_framebuffer(fb);
                gl.delete_texture(t);
            }
            let t = gl.create_texture().expect("texture");
            gl.bind_texture(glow::TEXTURE_2D, Some(t));
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                size.0 as i32,
                size.1 as i32,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(None),
            );
            for p in [glow::TEXTURE_WRAP_S, glow::TEXTURE_WRAP_T] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, p, glow::CLAMP_TO_EDGE as i32);
            }
            let fb = gl.create_framebuffer().expect("framebuffer");
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fb));
            gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                Some(t),
                0,
            );
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            let made = (fb, t, size);
            if i < self.targets.len() {
                self.targets[i] = made;
            } else {
                self.targets.push(made);
            }
            (fb, t)
        }
    }

    /// `program` drawn from `texture` (filtered by `filter`) into the viewport set, of `output`
    /// pixels; `flip` for the window.
    fn run(
        &self,
        program: &Program,
        texture: glow::Texture,
        filter: u32,
        output: (i32, i32),
        flip: bool,
    ) {
        let gl = &self.gl;
        // SAFETY: the context is current; `texture` and `program` are its own.
        unsafe {
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, filter as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, filter as i32);
            gl.use_program(Some(program.program));
            gl.uniform_1_i32(program.image.as_ref(), 0);
            gl.uniform_2_f32(program.output.as_ref(), output.0 as f32, output.1 as f32);
            gl.uniform_1_f32(program.flip.as_ref(), if flip { 1.0 } else { 0.0 });
            gl.bind_vertex_array(Some(self.vao));
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
        }
    }

    fn draw(&mut self, pixels: &[u8], (w, h): (u32, u32), dst: FRect, how: Draw, bars: [u8; 3]) {
        let (ow, oh) = self.window.size_in_pixels();
        // The place in whole pixels; GL's rows count from the bottom.
        let (x, y) = (dst.x.round() as i32, dst.y.round() as i32);
        let (dw, dh) = (dst.w.round() as i32, dst.h.round() as i32);
        {
            let gl = &self.gl;
            // SAFETY: the context is current on this (the window's) thread; `pixels` holds
            // `w × h` RGBA pixels, read with an alignment of one.
            unsafe {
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
            }
        }
        let plan = match how {
            Draw::Shaded(scale) => chain::plan(scale, (w, h), (dw as u32, dh as u32)),
            _ => None,
        };
        // The passes, each into its framebuffer.
        let mut src = self.texture;
        for (i, pass) in plan.iter().flat_map(|p| p.passes.iter().enumerate()) {
            let (fb, texture) = self.target(i, pass.size);
            let (pw, ph) = (pass.size.0 as i32, pass.size.1 as i32);
            // SAFETY: the context is current; `fb` is its own.
            unsafe {
                self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fb));
                self.gl.viewport(0, 0, pw, ph);
            }
            if let Some(p) = &self.programs[pass.shader as usize] {
                self.run(p, src, glow::NEAREST, (pw, ph), false);
            }
            src = texture;
        }
        let gl = &self.gl;
        // SAFETY: the context is current.
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.viewport(0, 0, ow as i32, oh as i32);
            let c = |v: u8| f32::from(v) / 255.0;
            gl.clear_color(c(bars[0]), c(bars[1]), c(bars[2]), 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
            gl.viewport(x, oh as i32 - y - dh, dw, dh);
        }
        let (program, filter) = match plan.map(|p| p.last) {
            Some(Last::Shader(shader)) => match &self.programs[shader as usize] {
                Some(p) => (p, glow::NEAREST),
                None => (&self.plain, glow::LINEAR),
            },
            Some(Last::Linear) => (&self.plain, glow::LINEAR),
            None if how == Draw::Smooth => (&self.plain, glow::LINEAR),
            None => (&self.plain, glow::NEAREST),
        };
        self.run(program, src, filter, (dw, dh), true);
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
            gl.uniform_1_f32(self.plain.flip.as_ref(), 1.0);
            gl.bind_vertex_array(Some(self.vao));
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            gl.disable(glow::BLEND);
        }
    }

    fn read(&self) -> (Vec<u8>, u32, u32) {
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
        let flipped = px.chunks(row).rev().flatten().copied().collect();
        (flipped, w, h)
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
            flip: gl.get_uniform_location(program, "flip"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The scalers on every path, for the same picture: `SDL_VIDEO_DRIVER=offscreen
    /// RC_BENCH_PPM=frame.ppm cargo test --release -p rc-platform --features sdl-static --
    /// --ignored scalers_on_every_path --nocapture --test-threads=1` (a screenshot,
    /// `RC_SCREENSHOT`): each scaler drawn into a 1920 × 1080 window (`RC_BENCH_SIZE=WxH`) by SDL's GPU renderer,
    /// OpenGL and SDL's usual renderer (the CPU's version), the time a frame takes there, and how
    /// far the pictures are from the GPU renderer's (the largest difference of a channel and the
    /// share of pixels more than 2 steps apart); `RC_BENCH_OUT=dir` writes them as BMP files.
    #[test]
    #[ignore = "needs a screenshot (RC_BENCH_PPM) and a display or SDL's offscreen driver"]
    fn scalers_on_every_path() {
        let path = std::env::var("RC_BENCH_PPM").expect("RC_BENCH_PPM");
        let data = std::fs::read(path).expect("ppm");
        let mut parts = data.splitn(4, |&b| b == b'\n');
        let _ = parts.next();
        let size = String::from_utf8_lossy(parts.next().expect("size")).to_string();
        let _ = parts.next();
        let rgb = parts.next().expect("pixels");
        let (w, h) = size.split_once(' ').expect("w h");
        let (fw, fh): (u32, u32) = (w.parse().unwrap(), h.trim().parse().unwrap());
        let rgba: Vec<u8> = rgb
            .chunks(3)
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect();
        let out = std::env::var("RC_BENCH_OUT").ok();
        // RC_BENCH_SIZE=WxH: another window size.
        let size = std::env::var("RC_BENCH_SIZE")
            .ok()
            .and_then(|v| {
                let (w, h) = v.split_once('x')?;
                Some((w.parse().ok()?, h.parse().ok()?))
            })
            .unwrap_or((1920, 1080));
        let sdl = sdl3::init().expect("SDL");
        let video = sdl.video().expect("video");
        let mut first: Vec<(Scale, Vec<u8>)> = Vec::new();
        for start in ["gpu", "gl", "sdl"] {
            let mut screen = Screen::open_from(&video, "scalers", size, start).expect("window");
            for &scale in crate::render::OFFERED {
                let shaded = screen.shades(scale);
                let n = 30;
                let t = std::time::Instant::now();
                for _ in 0..n {
                    let (px, w, h, dst, how) = screen.prepare(scale, rgba.clone(), (fw, fh));
                    screen.draw(&px, (w, h), dst, how, [0, 0, 0]).expect("draw");
                    screen.present();
                }
                // The last frame read back (it waits for the GPU to finish).
                let (px, w, h) = screen.read().expect("read");
                let ms = t.elapsed().as_secs_f64() * 1000.0 / f64::from(n);
                let compared = match first.iter().find(|(s, _)| *s == scale) {
                    None => {
                        first.push((scale, px.clone()));
                        String::new()
                    }
                    Some((_, base)) => {
                        let mut most = 0;
                        let mut apart = 0usize;
                        for (a, b) in px.chunks(4).zip(base.chunks(4)) {
                            let d = (0..3).map(|i| a[i].abs_diff(b[i])).max().unwrap_or(0);
                            most = most.max(d);
                            apart += usize::from(d > 2);
                        }
                        format!(
                            ", against the first: at most {most} steps, {:.3} % of the pixels more than 2",
                            apart as f64 * 100.0 / (px.len() / 4) as f64
                        )
                    }
                };
                println!(
                    "{start} {scale:?} ({}): {w}x{h}, {ms:.2} ms a frame{compared}",
                    if shaded { "shader" } else { "CPU" }
                );
                if let Some(dir) = &out {
                    let name = format!("{dir}/{start}-{scale:?}.bmp").to_lowercase();
                    screen.save(&name).expect("save");
                }
            }
        }
    }
}
