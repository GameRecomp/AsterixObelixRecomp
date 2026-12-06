// SPDX-License-Identifier: MIT
//! The scalers' shaders (`src/shader_list.rs`: OmniScale, Super-xBR's passes, MMPX, CRT-Lottes)
//! for SDL's GPU renderer (`src/gpu.rs`): each shared body wrapped in a fragment shader of SDL's
//! interface, translated by naga (pure Rust) to SPIR-V for Vulkan and to MSL for Metal, into
//! `OUT_DIR`, with `shaders.rs` there listing them for `gpu.rs`. Direct3D 12 would want DXIL,
//! which needs Microsoft's compiler: the GPU device is asked for Vulkan or Metal only.
//!
//! SDL's interface (SDL_gpu.h, and its own `tri_texture` vertex shader): the colour and the
//! texture coordinate at locations 0 and 1; the drawn texture as fragment sampler 0 (SPIR-V
//! set 2, binding 0; Metal texture and sampler 0); fragment uniform buffer 0 (set 3, binding 0;
//! Metal buffer 0). Metal matches the stages' variables by name: `[[user(locnN)]]`.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/shader_list.rs");
    for (_, file, _) in shader_list::SHADER_LIST {
        println!("cargo:rerun-if-changed=shaders/{file}");
    }
    #[cfg(feature = "sdl")]
    shaders::build();
}

mod shader_list {
    #![allow(dead_code)]
    include!("src/shader_list.rs");
}

#[cfg(feature = "sdl")]
mod shaders {
    use super::shader_list::SHADER_LIST;
    use naga::back::{msl, spv};
    use naga::valid::{Capabilities, ValidationFlags, Validator};
    use naga::{ResourceBinding, ShaderStage};
    use std::path::PathBuf;

    const HEAD: &str = "#version 450
layout(location = 0) in vec4 v_color;
layout(location = 1) in vec2 v_uv;
layout(location = 0) out vec4 o_color;
// The drawn texture (one combined descriptor: read texel by texel, the sampler unused).
layout(set = 2, binding = 0) uniform texture2D u_texture;
layout(set = 2, binding = 0) uniform sampler u_sampler;
// The size the picture is drawn at, in pixels.
layout(set = 3, binding = 0) uniform Output { vec2 output_resolution; } u_output;
#define IMAGE sampler2D(u_texture, u_sampler)
";

    pub fn build() {
        let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
        let mut list = String::from("[\n");
        for (name, file, function) in SHADER_LIST {
            translate(&out, name, file, function);
            list += &format!(
                "    (include_bytes!(concat!(env!(\"OUT_DIR\"), \"/{name}.spv\")).as_slice(), \
                 include_bytes!(concat!(env!(\"OUT_DIR\"), \"/{name}.msl\")).as_slice(), \
                 include_bytes!(concat!(env!(\"OUT_DIR\"), \"/{name}.msl.entry\")).as_slice()),\n"
            );
        }
        list += "]\n";
        std::fs::write(out.join("shaders.rs"), list).expect("write");
    }

    /// `shaders/file`'s `function` as SDL's fragment shader `name` (`.spv`, `.msl`, `.msl.entry`).
    fn translate(out: &std::path::Path, name: &str, file: &str, function: &str) {
        let body = std::fs::read_to_string(format!("shaders/{file}")).expect(file);
        let main = format!(
            "
void main() {{
  o_color = {function}(v_uv, u_output.output_resolution) * v_color;
}}
"
        );
        let source = format!("{HEAD}{body}{main}");
        let module = naga::front::glsl::Frontend::default()
            .parse(
                &naga::front::glsl::Options::from(ShaderStage::Fragment),
                &source,
            )
            .unwrap_or_else(|e| panic!("{file} ({name}): {}", e.emit_to_string(&source)));
        let info = Validator::new(ValidationFlags::all(), Capabilities::empty())
            .validate(&module)
            .unwrap_or_else(|e| panic!("{file} ({name}): {}", e.emit_to_string(&source)));

        let words = spv::write_vec(
            &module,
            &info,
            &spv::Options {
                lang_version: (1, 0),
                flags: spv::WriterFlags::empty(),
                ..spv::Options::default()
            },
            Some(&spv::PipelineOptions {
                shader_stage: ShaderStage::Fragment,
                entry_point: "main".into(),
            }),
        )
        .expect("SPIR-V");
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        std::fs::write(out.join(format!("{name}.spv")), bytes).expect("write");

        let mut resources = msl::EntryPointResources::default();
        resources.resources.insert(
            ResourceBinding {
                group: 2,
                binding: 0,
            },
            msl::BindTarget {
                texture: Some(0),
                sampler: Some(msl::BindSamplerTarget::Resource(0)),
                ..msl::BindTarget::default()
            },
        );
        resources.resources.insert(
            ResourceBinding {
                group: 3,
                binding: 0,
            },
            msl::BindTarget {
                buffer: Some(0),
                ..msl::BindTarget::default()
            },
        );
        let options = msl::Options {
            lang_version: (2, 0),
            per_entry_point_map: [("main".to_string(), resources)].into_iter().collect(),
            fake_missing_bindings: false,
            ..msl::Options::default()
        };
        let (text, translation) =
            msl::write_string(&module, &info, &options, &msl::PipelineOptions::default())
                .expect("MSL");
        // SDL's vertex shaders name their outputs `[[user(locnN)]]`.
        let text = text.replace("[[user(loc", "[[user(locn");
        let entry = translation.entry_point_names[0]
            .as_ref()
            .expect("MSL entry point")
            .clone();
        std::fs::write(out.join(format!("{name}.msl")), format!("{text}\0")).expect("write");
        std::fs::write(out.join(format!("{name}.msl.entry")), format!("{entry}\0")).expect("write");
    }
}
