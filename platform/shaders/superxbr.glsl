// SPDX-License-Identifier: MIT
// Super-xBR (`scale = superxbr`), Hyllian's: the picture doubled in three passes, each a function
// here (superxbr_pass0, superxbr_pass1, superxbr_pass2), then enlarged linearly to the size it is
// shown at (twice doubled for a large window). Ported from libretro's slang-shaders,
// edge-smoothing/xbr/shaders/super-xbr/super-xbr-pass{0,1,2}.slang, with the settings of its
// preset super-xbr.slangp (mode "Details", the parameters' defaults, edge strength 3); the
// original carries this notice (LICENSES/Super-xBR.txt):
//
//   *******  Super XBR Shader  *******
//
//   Copyright (c) 2015 Hyllian - sergiogdb@gmail.com
//
//   Permission is hereby granted, free of charge, to any person obtaining a copy
//   of this software and associated documentation files (the "Software"), to deal
//   in the Software without restriction, including without limitation the rights
//   to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
//   copies of the Software, and to permit persons to whom the Software is
//   furnished to do so, subject to the following conditions:
//
//   The above copyright notice and this permission notice shall be included in
//   all copies or substantial portions of the Software.
//
//   THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
//   IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
//   FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
//   AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
//   LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
//   OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
//   THE SOFTWARE.
//
// What is ours: the original's passes 0 and 1 read two textures (the picture and pass 0's
// centres); here pass 0 writes a picture twice the size that holds both, the picture's texels
// at (even, even), the centres at (odd, odd), so every pass reads one texture (each kind still
// held to its own edge, as the original's two textures are). The luma is worked out from the
// colour where the original keeps it in the alpha channel; the pictures between the passes are
// 8 bits a channel. platform/src/superxbr.rs is the same on the CPU.
//
// The body only: whoever includes it defines IMAGE (the pass's input, read texel by texel) and
// calls a pass with (the place in its output, 0..1; the output's size in pixels): the colour to
// store. Its users: platform/build.rs (SDL's GPU renderer), platform/src/screen.rs (OpenGL) and
// web/scale.js (WebGL2), as platform/shaders/omniscale.glsl.

const vec3 XBR_Y = vec3(0.2126, 0.7152, 0.0722);

float xbr_luma(vec3 c) {
  return dot(c, XBR_Y);
}

float xbr_df(float a, float b) {
  return abs(a - b);
}

// The weights of one pass: wp1 to wp6, the filter's two weights and the edge strength.
struct XbrWeights {
  float wp1;
  float wp2;
  float wp3;
  float wp4;
  float wp5;
  float wp6;
  float weight1;
  float weight2;
  float edge;
};

/*
                              P1
     |P0|B |C |P1|         C     F4          |a0|b1|c2|d3|
     |D |E |F |F4|      B     F     I4       |b0|c1|d2|e3|   |e1|i1|i2|e2|
     |G |H |I |I4|   P0    E  A  I     P3    |c0|d1|e2|f3|   |e3|i3|i4|e4|
     |P2|H5|I5|P3|      D     H     I5       |d0|e1|f2|g3|
                           G     H5
                              P2
*/

float xbr_d_wd(XbrWeights w, float b0, float b1, float c0, float c1, float c2, float d0, float d1,
               float d2, float d3, float e1, float e2, float e3, float f2, float f3) {
  return w.wp1 * (xbr_df(c1, c2) + xbr_df(c1, c0) + xbr_df(e2, e1) + xbr_df(e2, e3)) +
         w.wp2 * (xbr_df(d2, d3) + xbr_df(d0, d1)) + w.wp3 * (xbr_df(d1, d3) + xbr_df(d0, d2)) +
         w.wp4 * xbr_df(d1, d2) + w.wp5 * (xbr_df(c0, c2) + xbr_df(e1, e3)) +
         w.wp6 * (xbr_df(b0, b1) + xbr_df(f2, f3));
}

float xbr_hv_wd(XbrWeights w, float i1, float i2, float i3, float i4, float e1, float e2, float e3,
                float e4) {
  return w.wp4 * (xbr_df(i1, i2) + xbr_df(i3, i4)) +
         w.wp1 * (xbr_df(i1, e1) + xbr_df(i2, e2) + xbr_df(i3, e3) + xbr_df(i4, e4)) +
         w.wp3 * (xbr_df(i1, e2) + xbr_df(i3, e4) + xbr_df(e1, i2) + xbr_df(e3, i4));
}

// The new colour from sixteen, in the order P0 B C P1, D E F F4, G H I I4, P2 H5 I5 P3.
vec3 xbr(vec3 s[16], XbrWeights w) {
  vec3 P0 = s[0]; vec3 B = s[1]; vec3 C = s[2]; vec3 P1 = s[3];
  vec3 D = s[4]; vec3 E = s[5]; vec3 F = s[6]; vec3 F4 = s[7];
  vec3 G = s[8]; vec3 H = s[9]; vec3 I = s[10]; vec3 I4 = s[11];
  vec3 P2 = s[12]; vec3 H5 = s[13]; vec3 I5 = s[14]; vec3 P3 = s[15];
  float p0 = xbr_luma(P0); float b = xbr_luma(B); float c = xbr_luma(C); float p1 = xbr_luma(P1);
  float d = xbr_luma(D); float e = xbr_luma(E); float f = xbr_luma(F); float f4 = xbr_luma(F4);
  float g = xbr_luma(G); float h = xbr_luma(H); float i = xbr_luma(I); float i4 = xbr_luma(I4);
  float p2 = xbr_luma(P2); float h5 = xbr_luma(H5); float i5 = xbr_luma(I5); float p3 = xbr_luma(P3);

  // Edgeness in the diagonal directions, and in the horizontal and vertical ones.
  float d_edge = xbr_d_wd(w, d, b, g, e, c, p2, h, f, p1, h5, i, f4, i5, i4) -
                 xbr_d_wd(w, c, f4, b, f, i4, p0, e, i, p3, d, h, i5, g, h5);
  float hv_edge = xbr_hv_wd(w, f, i, e, h, c, i5, b, h5) - xbr_hv_wd(w, e, f, h, i, d, f4, g, i4);
  float edge_strength = smoothstep(0.0, w.edge + 0.000001, abs(d_edge));

  // Filtering in four directions (two taps each side).
  float w1 = w.weight1;
  float w2 = w.weight2;
  vec3 c1 = -w1 * P2 + (w1 + 0.5) * H + (w1 + 0.5) * F - w1 * P1;
  vec3 c2 = -w1 * P0 + (w1 + 0.5) * E + (w1 + 0.5) * I - w1 * P3;
  vec3 c3 = -w2 * (D + G) + (w2 + 0.25) * (E + H) + (w2 + 0.25) * (F + I) - w2 * (F4 + I4);
  vec3 c4 = -w2 * (C + B) + (w2 + 0.25) * (F + E) + (w2 + 0.25) * (I + H) - w2 * (I5 + H5);

  // The two strongest directions blended (one diagonal, one horizontal or vertical).
  vec3 color = mix(mix(c1, c2, step(0.0, d_edge)), mix(c3, c4, step(0.0, hv_edge)),
                   1.0 - edge_strength);
  // No ringing: within the four nearest.
  vec3 lo = min(E, min(F, min(H, I)));
  vec3 hi = max(E, max(F, max(H, I)));
  return clamp(color, lo, hi);
}

vec3 xbr_texel(ivec2 at) {
  ivec2 size = textureSize(IMAGE, 0);
  return texelFetch(IMAGE, clamp(at, ivec2(0), size - 1), 0).rgb;
}

// Pass 0 (twice the input's size): the picture's texels at (even, even), between four of them
// the centre at (odd, odd).
vec4 superxbr_pass0(vec2 position, vec2 output_resolution) {
  ivec2 q = ivec2(floor(position * output_resolution));
  ivec2 t = q / 2;
  if ((q.x & 1) == 0 || (q.y & 1) == 0) {
    return vec4(xbr_texel(t), 1.0);
  }
  vec3 s[16];
  for (int y = 0; y < 4; y++) {
    for (int x = 0; x < 4; x++) {
      s[y * 4 + x] = xbr_texel(t + ivec2(x - 1, y - 1));
    }
  }
  // The slang's pass 0: its own filter weight 0 (the parameter's default).
  return vec4(xbr(s, XbrWeights(2.0, 1.0, -1.0, 4.0, -1.0, 1.0, 0.0, 0.0, 3.0)), 1.0);
}

// A point of pass 0's grid (both coordinates even: a texel of the picture; both odd: a centre),
// each kind held to its own edge.
vec3 xbr_grid(ivec2 q) {
  ivec2 half_size = textureSize(IMAGE, 0) / 2;
  ivec2 odd = q & ivec2(1);
  ivec2 t = clamp((q - odd) / 2, ivec2(0), half_size - 1);
  return texelFetch(IMAGE, t * 2 + odd, 0).rgb;
}

// Pass 1 (the same size): the points between, from the texels and centres around them.
vec4 superxbr_pass1(vec2 position, vec2 output_resolution) {
  ivec2 q = ivec2(floor(position * output_resolution));
  if (((q.x ^ q.y) & 1) == 0) {
    return vec4(texelFetch(IMAGE, q, 0).rgb, 1.0);
  }
  ivec2 g1 = (q.x & 1) == 1 ? ivec2(1, 0) : ivec2(0, 1);
  ivec2 g2 = (q.x & 1) == 1 ? ivec2(0, 1) : ivec2(1, 0);
  vec3 s[16];
  s[0] = xbr_grid(q - 3 * g1);
  s[1] = xbr_grid(q - 2 * g1 - g2);
  s[2] = xbr_grid(q - g1 - 2 * g2);
  s[3] = xbr_grid(q - 3 * g2);
  s[4] = xbr_grid(q - 2 * g1 + g2);
  s[5] = xbr_grid(q - g1);
  s[6] = xbr_grid(q - g2);
  s[7] = xbr_grid(q + g1 - 2 * g2);
  s[8] = xbr_grid(q - g1 + 2 * g2);
  s[9] = xbr_grid(q + g2);
  s[10] = xbr_grid(q + g1);
  s[11] = xbr_grid(q + 2 * g1 - g2);
  s[12] = xbr_grid(q + 3 * g2);
  s[13] = xbr_grid(q + g1 + 2 * g2);
  s[14] = xbr_grid(q + 2 * g1 + g2);
  s[15] = xbr_grid(q + 3 * g1);
  return vec4(xbr(s, XbrWeights(1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.129633, 0.087534, 3.0)), 1.0);
}

// Pass 2 (the same size): every pixel again from the sixteen around its top left corner.
vec4 superxbr_pass2(vec2 position, vec2 output_resolution) {
  ivec2 q = ivec2(floor(position * output_resolution));
  vec3 s[16];
  for (int y = 0; y < 4; y++) {
    for (int x = 0; x < 4; x++) {
      s[y * 4 + x] = xbr_texel(q + ivec2(x - 2, y - 2));
    }
  }
  return vec4(xbr(s, XbrWeights(0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.129633, 0.087534, 3.0)), 1.0);
}
