// SPDX-License-Identifier: MIT
// The shaders of the picture's scalers, in `shaders/`: (name, file, the function a fragment
// shader's main calls with (the place in the output 0..1, the output's size)). Shared by
// `build.rs` (`include!`: it translates each for SDL's GPU renderer) and `chain` (`Shader`, in
// this order).

pub const SHADER_LIST: &[(&str, &str, &str)] = &[
    ("omniscale", "omniscale.glsl", "omniscale"),
    ("superxbr0", "superxbr.glsl", "superxbr_pass0"),
    ("superxbr1", "superxbr.glsl", "superxbr_pass1"),
    ("superxbr2", "superxbr.glsl", "superxbr_pass2"),
    ("mmpx", "mmpx.glsl", "mmpx"),
    ("crt", "crt-lottes.glsl", "crt_lottes"),
];
