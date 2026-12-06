// SPDX-License-Identifier: MIT
// CRT-Lottes (`scale = crt`): Timothy Lottes' CRT shader, drawn at the size the picture is shown
// at in one pass: scanlines, a little bloom, a slightly curved screen and a shadow mask. Ported
// from libretro's slang-shaders, crt/shaders/crt-lottes.slang (the parameters' defaults; outside
// the picture black, as libretro's default edge), whose shader carries this notice
// (LICENSES/CRT-Lottes.txt):
//
//   PUBLIC DOMAIN CRT STYLED SCAN-LINE SHADER
//
//     by Timothy Lottes
//
//   This is more along the style of a really good CGA arcade monitor.
//   With RGB inputs instead of NTSC.
//   The shadow mask example has the mask rotated 90 degrees for less chromatic aberration.
//
//   Left it unoptimized to show the theory behind the algorithm.
//
//   It is an example what I personally would want as a display option for pixel art games.
//   Please take and use, change, or whatever.
//
// platform/src/crt.rs is the same on the CPU. The body only: whoever includes it defines IMAGE
// (the picture, read texel by texel) and calls crt_lottes(the place in the output, 0..1; the
// output's size in pixels): the colour to show. Its users as platform/shaders/superxbr.glsl's.

const float CRT_HARD_SCAN = -8.0;
const float CRT_HARD_PIX = -3.0;
const float CRT_WARP_X = 0.031;
const float CRT_WARP_Y = 0.041;
const float CRT_MASK_DARK = 0.5;
const float CRT_MASK_LIGHT = 1.5;
const float CRT_BRIGHT_BOOST = 1.0;
const float CRT_HARD_BLOOM_PIX = -1.5;
const float CRT_HARD_BLOOM_SCAN = -2.0;
const float CRT_BLOOM_AMOUNT = 0.15;
const float CRT_SHAPE = 2.0;

float crt_to_linear1(float c) {
  return (c <= 0.04045) ? c / 12.92 : pow((c + 0.055) / 1.055, 2.4);
}

vec3 crt_to_linear(vec3 c) {
  return vec3(crt_to_linear1(c.r), crt_to_linear1(c.g), crt_to_linear1(c.b));
}

float crt_to_srgb1(float c) {
  return (c < 0.0031308 ? c * 12.92 : 1.055 * pow(c, 0.41666) - 0.055);
}

vec3 crt_to_srgb(vec3 c) {
  return vec3(crt_to_srgb1(c.r), crt_to_srgb1(c.g), crt_to_srgb1(c.b));
}

// The texel at `pos` (0..1) moved by `off` texels, in linear light; black off the picture.
vec3 crt_fetch(vec2 pos, vec2 off) {
  ivec2 size = textureSize(IMAGE, 0);
  ivec2 at = ivec2(floor(pos * vec2(size) + off));
  if (at.x < 0 || at.y < 0 || at.x >= size.x || at.y >= size.y) {
    return vec3(0.0);
  }
  return crt_to_linear(CRT_BRIGHT_BOOST * texelFetch(IMAGE, at, 0).rgb);
}

// Distance in emulated pixels to the nearest texel.
vec2 crt_dist(vec2 pos) {
  pos = pos * vec2(textureSize(IMAGE, 0));
  return -((pos - floor(pos)) - vec2(0.5));
}

// 1D Gaussian.
float crt_gaus(float pos, float scale) {
  return exp2(scale * pow(abs(pos), CRT_SHAPE));
}

// 3-tap Gaussian filter along a horizontal line.
vec3 crt_horz3(vec2 pos, float off) {
  vec3 b = crt_fetch(pos, vec2(-1.0, off));
  vec3 c = crt_fetch(pos, vec2(0.0, off));
  vec3 d = crt_fetch(pos, vec2(1.0, off));
  float dst = crt_dist(pos).x;
  float scale = CRT_HARD_PIX;
  float wb = crt_gaus(dst - 1.0, scale);
  float wc = crt_gaus(dst + 0.0, scale);
  float wd = crt_gaus(dst + 1.0, scale);
  return (b * wb + c * wc + d * wd) / (wb + wc + wd);
}

// 5-tap Gaussian filter along a horizontal line.
vec3 crt_horz5(vec2 pos, float off) {
  vec3 a = crt_fetch(pos, vec2(-2.0, off));
  vec3 b = crt_fetch(pos, vec2(-1.0, off));
  vec3 c = crt_fetch(pos, vec2(0.0, off));
  vec3 d = crt_fetch(pos, vec2(1.0, off));
  vec3 e = crt_fetch(pos, vec2(2.0, off));
  float dst = crt_dist(pos).x;
  float scale = CRT_HARD_PIX;
  float wa = crt_gaus(dst - 2.0, scale);
  float wb = crt_gaus(dst - 1.0, scale);
  float wc = crt_gaus(dst + 0.0, scale);
  float wd = crt_gaus(dst + 1.0, scale);
  float we = crt_gaus(dst + 2.0, scale);
  return (a * wa + b * wb + c * wc + d * wd + e * we) / (wa + wb + wc + wd + we);
}

// 7-tap Gaussian filter along a horizontal line.
vec3 crt_horz7(vec2 pos, float off) {
  vec3 a = crt_fetch(pos, vec2(-3.0, off));
  vec3 b = crt_fetch(pos, vec2(-2.0, off));
  vec3 c = crt_fetch(pos, vec2(-1.0, off));
  vec3 d = crt_fetch(pos, vec2(0.0, off));
  vec3 e = crt_fetch(pos, vec2(1.0, off));
  vec3 f = crt_fetch(pos, vec2(2.0, off));
  vec3 g = crt_fetch(pos, vec2(3.0, off));
  float dst = crt_dist(pos).x;
  float scale = CRT_HARD_BLOOM_PIX;
  float wa = crt_gaus(dst - 3.0, scale);
  float wb = crt_gaus(dst - 2.0, scale);
  float wc = crt_gaus(dst - 1.0, scale);
  float wd = crt_gaus(dst + 0.0, scale);
  float we = crt_gaus(dst + 1.0, scale);
  float wf = crt_gaus(dst + 2.0, scale);
  float wg = crt_gaus(dst + 3.0, scale);
  return (a * wa + b * wb + c * wc + d * wd + e * we + f * wf + g * wg) /
         (wa + wb + wc + wd + we + wf + wg);
}

// The scanline's weight.
float crt_scan(vec2 pos, float off) {
  float dst = crt_dist(pos).y;
  return crt_gaus(dst + off, CRT_HARD_SCAN);
}

// The scanline's weight for the bloom.
float crt_bloom_scan(vec2 pos, float off) {
  float dst = crt_dist(pos).y;
  return crt_gaus(dst + off, CRT_HARD_BLOOM_SCAN);
}

// The nearest three lines.
vec3 crt_tri(vec2 pos) {
  vec3 a = crt_horz3(pos, -1.0);
  vec3 b = crt_horz5(pos, 0.0);
  vec3 c = crt_horz3(pos, 1.0);
  float wa = crt_scan(pos, -1.0);
  float wb = crt_scan(pos, 0.0);
  float wc = crt_scan(pos, 1.0);
  return a * wa + b * wb + c * wc;
}

// A small bloom.
vec3 crt_bloom(vec2 pos) {
  vec3 a = crt_horz5(pos, -2.0);
  vec3 b = crt_horz7(pos, -1.0);
  vec3 c = crt_horz7(pos, 0.0);
  vec3 d = crt_horz7(pos, 1.0);
  vec3 e = crt_horz5(pos, 2.0);
  float wa = crt_bloom_scan(pos, -2.0);
  float wb = crt_bloom_scan(pos, -1.0);
  float wc = crt_bloom_scan(pos, 0.0);
  float wd = crt_bloom_scan(pos, 1.0);
  float we = crt_bloom_scan(pos, 2.0);
  return a * wa + b * wb + c * wc + d * wd + e * we;
}

// The screen's curvature.
vec2 crt_warp(vec2 pos) {
  pos = pos * 2.0 - 1.0;
  pos *= vec2(1.0 + (pos.y * pos.y) * CRT_WARP_X, 1.0 + (pos.x * pos.x) * CRT_WARP_Y);
  return pos * 0.5 + 0.5;
}

// The shadow mask: the stretched VGA style (the original's mask 3), at `pos` in output pixels.
vec3 crt_mask(vec2 pos) {
  vec3 mask = vec3(CRT_MASK_DARK);
  pos.x += pos.y * 3.0;
  pos.x = fract(pos.x * 0.166666666);
  if (pos.x < 0.333) mask.r = CRT_MASK_LIGHT;
  else if (pos.x < 0.666) mask.g = CRT_MASK_LIGHT;
  else mask.b = CRT_MASK_LIGHT;
  return mask;
}

vec4 crt_lottes(vec2 position, vec2 output_resolution) {
  vec2 pos = crt_warp(position);
  vec3 color = crt_tri(pos);
  color += crt_bloom(pos) * CRT_BLOOM_AMOUNT;
  color *= crt_mask(position * output_resolution * 1.000001);
  // Off the curved screen: black.
  if (!(pos.x > 0.0001 && pos.x < 0.9999 && pos.y > 0.0001 && pos.y < 0.9999)) {
    color = vec3(0.0);
  }
  return vec4(crt_to_srgb(color), 1.0);
}
