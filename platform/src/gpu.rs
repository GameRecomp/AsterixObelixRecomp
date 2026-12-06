// SPDX-License-Identifier: MIT
//! SDL's GPU renderer where it runs with Vulkan or Metal, so that OmniScale (`scale =
//! omniscale`) is drawn by its shader (`shaders/omniscale.glsl`, translated by `build.rs`) at
//! the window's size: the first choice of `screen`.
//!
//! The renderer is told it will be given SPIR-V and MSL shaders: SDL then makes its GPU device
//! for those (Vulkan on Windows, Linux and Android, Metal on macOS and iOS) with the settings it
//! picks for the widest range of hardware. Where there is no such device (no Vulkan driver, a
//! Direct3D 12 only Windows, the Switch) `screen` tries OpenGL next.

use sdl3::render::{FRect, Texture, WindowCanvas};
use sdl3::sys;
use sdl3::video::Window;
use std::ffi::{c_char, CStr};
use std::ptr::null_mut;

static SPIRV: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/omniscale.spv"));
static MSL: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/omniscale.msl"));
static MSL_ENTRY: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/omniscale.msl.entry"));

/// OmniScale's shader as a render state of the GPU renderer. Lives as long as the program (the
/// renderer, and with it the device, goes when the program ends).
pub struct OmniScale {
    state: *mut sys::render::SDL_GPURenderState,
}

/// Whether SDL's GPU API has a device for SPIR-V or MSL here (Vulkan or Metal).
pub fn available() -> bool {
    use sys::gpu::*;
    let formats = SDL_GPUShaderFormat(SDL_GPU_SHADERFORMAT_SPIRV.0 | SDL_GPU_SHADERFORMAT_MSL.0);
    // SAFETY: a query; SDL is initialised.
    unsafe { SDL_GPUSupportsShaderFormats(formats, std::ptr::null()) }
}

/// The window's canvas (GPU renderer when it can be had) and, on the GPU renderer, OmniScale's
/// shader ready to draw.
pub fn canvas(window: Window) -> (WindowCanvas, Option<OmniScale>) {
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
            "SDL: no GPU renderer ({}): OmniScale on the CPU",
            sdl3::get_error()
        );
        return (window.into_canvas(), None);
    }
    // SAFETY: `renderer` was just made for `window`; the canvas owns it from here on.
    let canvas = unsafe { WindowCanvas::from_window_and_renderer(window, renderer) };
    match shader(renderer) {
        Ok((omni, driver)) => {
            eprintln!("SDL: GPU renderer ({driver}), OmniScale on the GPU");
            (canvas, Some(omni))
        }
        Err(e) => {
            eprintln!("SDL: GPU renderer without OmniScale's shader ({e}): OmniScale on the CPU");
            (canvas, None)
        }
    }
}

/// OmniScale's shader for the GPU renderer `renderer`, and the device's driver's name.
fn shader(renderer: *mut sys::render::SDL_Renderer) -> Result<(OmniScale, String), String> {
    use sys::gpu::*;
    // SAFETY: `renderer` is a live GPU renderer; the shader's code and entry point names are
    // static and NUL-terminated where SDL wants strings; SDL copies what it keeps.
    unsafe {
        let device = sys::render::SDL_GetGPURendererDevice(renderer);
        if device.is_null() {
            return Err(sdl3::get_error().to_string());
        }
        let driver = CStr::from_ptr(SDL_GetGPUDeviceDriver(device))
            .to_string_lossy()
            .into_owned();
        let formats = SDL_GetGPUShaderFormats(device);
        let (code, entry, format) = if formats.0 & SDL_GPU_SHADERFORMAT_SPIRV.0 != 0 {
            (SPIRV, c"main".as_ptr(), SDL_GPU_SHADERFORMAT_SPIRV)
        } else if formats.0 & SDL_GPU_SHADERFORMAT_MSL.0 != 0 {
            // Metal takes the source text (NUL-terminated) and the function's name.
            (
                MSL,
                MSL_ENTRY.as_ptr().cast::<c_char>(),
                SDL_GPU_SHADERFORMAT_MSL,
            )
        } else {
            return Err(format!("{driver} takes neither SPIR-V nor MSL"));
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
        let shader = SDL_CreateGPUShader(device, &info);
        if shader.is_null() {
            return Err(format!("{driver}: {}", sdl3::get_error()));
        }
        let state_info = sys::render::SDL_GPURenderStateCreateInfo {
            fragment_shader: shader,
            ..sys::render::SDL_GPURenderStateCreateInfo::default()
        };
        let state = sys::render::SDL_CreateGPURenderState(renderer, &state_info);
        if state.is_null() {
            let e = sdl3::get_error().to_string();
            SDL_ReleaseGPUShader(device, shader);
            return Err(format!("{driver}: {e}"));
        }
        Ok((OmniScale { state }, driver))
    }
}

impl OmniScale {
    /// Draw `picture` (the game's picture, its own pixels: the texture's size) into `dst` of
    /// `canvas`, the canvas this shader was made for, by OmniScale.
    pub fn copy(
        &self,
        canvas: &mut WindowCanvas,
        picture: &Texture,
        dst: FRect,
    ) -> Result<(), String> {
        // The shader's uniform: the size it draws at (std140: a vec2 in 16 bytes).
        let output = [dst.w, dst.h, 0.0f32, 0.0];
        // SAFETY: `state` belongs to `canvas`'s renderer; SDL copies the uniform's bytes; the
        // state is set for this one copy and cleared again.
        unsafe {
            use sys::render::*;
            if !SDL_SetGPURenderStateFragmentUniforms(
                self.state,
                0,
                output.as_ptr().cast(),
                std::mem::size_of_val(&output) as u32,
            ) || !SDL_SetGPURenderState(canvas.raw(), self.state)
            {
                return Err(sdl3::get_error().to_string());
            }
            let r = canvas.copy(picture, None, dst).map_err(|e| e.to_string());
            SDL_SetGPURenderState(canvas.raw(), null_mut());
            r
        }
    }
}
