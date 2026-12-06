// SPDX-License-Identifier: MIT
//! SDL's GPU renderer where it runs with Vulkan or Metal, so that the pixel art scalers
//! (OmniScale, Super-xBR: `chain`) are drawn by their shaders (`shaders/`, translated by
//! `build.rs`): each a custom render state, passes drawn into render targets, the last at the
//! window's size. The first choice of `screen`.
//!
//! The renderer is told it will be given SPIR-V and MSL shaders: SDL then makes its GPU device
//! for those (Vulkan on Windows, Linux and Android, Metal on macOS and iOS) with the settings it
//! picks for the widest range of hardware. Where there is no such device (no Vulkan driver, a
//! Direct3D 12 only Windows, the Switch) `screen` tries OpenGL next.

use crate::chain::Shader;
use sdl3::render::{FRect, WindowCanvas};
use sdl3::sys;
use sdl3::video::Window;
use std::ffi::{c_char, CStr};
use std::ptr::null_mut;

/// Each shader's SPIR-V, MSL and MSL entry point (`build.rs`), in `Shader::ALL`'s order.
static CODE: [(&[u8], &[u8], &[u8]); Shader::ALL.len()] =
    include!(concat!(env!("OUT_DIR"), "/shaders.rs"));

/// The scalers' shaders as render states of the GPU renderer, those the device took. Live as
/// long as the program (the renderer, and with it the device, goes when the program ends).
pub struct Shaders {
    states: Vec<*mut sys::render::SDL_GPURenderState>,
}

/// Whether SDL's GPU API has a device for SPIR-V or MSL here (Vulkan or Metal).
pub fn available() -> bool {
    use sys::gpu::*;
    let formats = SDL_GPUShaderFormat(SDL_GPU_SHADERFORMAT_SPIRV.0 | SDL_GPU_SHADERFORMAT_MSL.0);
    // SAFETY: a query; SDL is initialised.
    unsafe { SDL_GPUSupportsShaderFormats(formats, std::ptr::null()) }
}

/// The window's canvas (GPU renderer when it can be had) and, on the GPU renderer, the
/// scalers' shaders ready to draw.
pub fn canvas(window: Window) -> (WindowCanvas, Option<Shaders>) {
    // SAFETY: SDL is initialised and `window` is alive; the properties are SDL's own, made and
    // destroyed here, their names SDL's constants.
    let renderer = unsafe {
        use sys::properties::*;
        use sys::render::*;
        let props = SDL_CreateProperties();
        SDL_SetStringProperty(props, SDL_PROP_RENDERER_CREATE_NAME_STRING, c"gpu".as_ptr());
        SDL_SetPointerProperty(
            props,
            SDL_PROP_RENDERER_CREATE_WINDOW_POINTER,
            window.raw().cast(),
        );
        SDL_SetNumberProperty(props, SDL_PROP_RENDERER_CREATE_PRESENT_VSYNC_NUMBER, 1);
        SDL_SetBooleanProperty(
            props,
            SDL_PROP_RENDERER_CREATE_GPU_SHADERS_SPIRV_BOOLEAN,
            true,
        );
        SDL_SetBooleanProperty(
            props,
            SDL_PROP_RENDERER_CREATE_GPU_SHADERS_MSL_BOOLEAN,
            true,
        );
        let r = SDL_CreateRendererWithProperties(props);
        SDL_DestroyProperties(props);
        r
    };
    if renderer.is_null() {
        eprintln!(
            "SDL: no GPU renderer ({}): the scalers on the CPU",
            sdl3::get_error()
        );
        return (crate::screen::canvas_for(window), None);
    }
    // SAFETY: `renderer` was just made for `window`; the canvas owns it from here on.
    let canvas = unsafe { WindowCanvas::from_window_and_renderer(window, renderer) };
    match shaders(renderer) {
        Ok((shaders, driver)) => {
            eprintln!("SDL: GPU renderer ({driver}), the scalers on the GPU");
            (canvas, Some(shaders))
        }
        Err(e) => {
            eprintln!("SDL: GPU renderer without the scalers' shaders ({e}): on the CPU");
            (canvas, None)
        }
    }
}

/// The scalers' shaders for the GPU renderer `renderer`, and the device's driver's name; an
/// error if OmniScale's cannot be made (the others are left out where they fail).
fn shaders(renderer: *mut sys::render::SDL_Renderer) -> Result<(Shaders, String), String> {
    use sys::gpu::*;
    // SAFETY: `renderer` is a live GPU renderer.
    let device = unsafe { sys::render::SDL_GetGPURendererDevice(renderer) };
    if device.is_null() {
        return Err(sdl3::get_error().to_string());
    }
    // SAFETY: `device` is the renderer's; SDL returns static strings and flags.
    let (driver, formats) = unsafe {
        (
            CStr::from_ptr(SDL_GetGPUDeviceDriver(device))
                .to_string_lossy()
                .into_owned(),
            SDL_GetGPUShaderFormats(device),
        )
    };
    let mut states = vec![null_mut(); Shader::ALL.len()];
    for (shader, state) in Shader::ALL.into_iter().zip(&mut states) {
        match render_state(renderer, device, formats, shader) {
            Ok(s) => *state = s,
            Err(e) if shader == Shader::OmniScale => return Err(format!("{driver}: {e}")),
            Err(e) => eprintln!("SDL: {driver}: no {} shader ({e})", shader.name()),
        }
    }
    Ok((Shaders { states }, driver))
}

/// `shader` as a render state of `renderer` (whose device is `device`, taking `formats`).
fn render_state(
    renderer: *mut sys::render::SDL_Renderer,
    device: *mut sys::gpu::SDL_GPUDevice,
    formats: sys::gpu::SDL_GPUShaderFormat,
    shader: Shader,
) -> Result<*mut sys::render::SDL_GPURenderState, String> {
    use sys::gpu::*;
    let (spirv, msl, msl_entry) = CODE[shader as usize];
    let (code, entry, format) = if formats.0 & SDL_GPU_SHADERFORMAT_SPIRV.0 != 0 {
        (spirv, c"main".as_ptr(), SDL_GPU_SHADERFORMAT_SPIRV)
    } else if formats.0 & SDL_GPU_SHADERFORMAT_MSL.0 != 0 {
        // Metal takes the source text (NUL-terminated) and the function's name.
        (
            msl,
            msl_entry.as_ptr().cast::<c_char>(),
            SDL_GPU_SHADERFORMAT_MSL,
        )
    } else {
        return Err("neither SPIR-V nor MSL".into());
    };
    let info = SDL_GPUShaderCreateInfo {
        code_size: code.len(),
        code: code.as_ptr(),
        entrypoint: entry,
        format,
        stage: SDL_GPU_SHADERSTAGE_FRAGMENT,
        num_samplers: 1,
        num_uniform_buffers: 1,
        ..SDL_GPUShaderCreateInfo::default()
    };
    // SAFETY: `device` is live; the shader's code and entry point names are static and
    // NUL-terminated where SDL wants strings; SDL copies what it keeps.
    unsafe {
        let gpu_shader = SDL_CreateGPUShader(device, &info);
        if gpu_shader.is_null() {
            return Err(sdl3::get_error().to_string());
        }
        let state_info = sys::render::SDL_GPURenderStateCreateInfo {
            fragment_shader: gpu_shader,
            ..sys::render::SDL_GPURenderStateCreateInfo::default()
        };
        let state = sys::render::SDL_CreateGPURenderState(renderer, &state_info);
        if state.is_null() {
            let e = sdl3::get_error().to_string();
            SDL_ReleaseGPUShader(device, gpu_shader);
            return Err(e);
        }
        Ok(state)
    }
}

impl Shaders {
    /// Whether `shader` runs here.
    pub fn has(&self, shader: Shader) -> bool {
        !self.states[shader as usize].is_null()
    }

    /// Draw `texture` (read texel by texel: its own pixels) into `dst` (the whole render
    /// target when None) of `canvas`'s current render target, of `size` pixels, by `shader`.
    ///
    /// # Safety
    ///
    /// `texture` is a live texture of `canvas`'s renderer.
    pub unsafe fn draw(
        &self,
        canvas: &mut WindowCanvas,
        shader: Shader,
        texture: *mut sys::render::SDL_Texture,
        dst: Option<FRect>,
        size: (f32, f32),
    ) -> Result<(), String> {
        let state = self.states[shader as usize];
        if state.is_null() {
            return Err(format!("no {} shader", shader.name()));
        }
        // The shader's uniform: the size it draws at (std140: a vec2 in 16 bytes).
        let output = [size.0, size.1, 0.0f32, 0.0];
        let dst = dst.map(|d| d.to_ll());
        // SAFETY: `state` belongs to `canvas`'s renderer, `texture` too (the caller's
        // promise); SDL copies the uniform's bytes; the state is set for this one copy and
        // cleared again.
        unsafe {
            use sys::render::*;
            if !SDL_SetGPURenderStateFragmentUniforms(
                state,
                0,
                output.as_ptr().cast(),
                std::mem::size_of_val(&output) as u32,
            ) || !SDL_SetGPURenderState(canvas.raw(), state)
            {
                return Err(sdl3::get_error().to_string());
            }
            let ok = SDL_RenderTexture(
                canvas.raw(),
                texture,
                std::ptr::null(),
                dst.as_ref().map_or(std::ptr::null(), |d| d as *const _),
            );
            SDL_SetGPURenderState(canvas.raw(), null_mut());
            if ok {
                Ok(())
            } else {
                Err(sdl3::get_error().to_string())
            }
        }
    }
}
