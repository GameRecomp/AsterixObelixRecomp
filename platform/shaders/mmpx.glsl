// SPDX-License-Identifier: MIT
// MMPX (`scale = mmpx`), Morgan McGuire's and Mara Gagiu's style-preserving pixel art magnifier
// ("MMPX Style-Preserving Pixel Art Magnification", Journal of Graphics Techniques, 2021): the
// picture doubled, every new pixel one of the picture's colours, then enlarged linearly to the
// size it is shown at (twice doubled for a large window). Ported from the paper's supplement,
// code/data-files/MMPX.glc (a compute shader, four pixels an invocation: here a fragment shader,
// each pixel its quarter), which carries this notice (LICENSES/MMPX.txt):
//
//   Copyright 2020 Morgan McGuire & Mara Gagiu.
//   Provided under the Open Source MIT license https://opensource.org/licenses/MIT
//
// platform/src/mmpx.rs is the same on the CPU. The body only: whoever includes it defines IMAGE
// (the picture, read texel by texel) and calls mmpx(the place in the output, 0..1; the output's
// size in pixels): the colour to store. Its users as platform/shaders/superxbr.glsl's.

// A colour as the original compares them: its bytes, ABGR in one word.
uint mmpx_src(ivec2 at) {
  ivec2 size = textureSize(IMAGE, 0);
  uvec4 c = uvec4(round(texelFetch(IMAGE, clamp(at, ivec2(0), size - 1), 0) * 255.0));
  return c.r | (c.g << 8) | (c.b << 16) | (c.a << 24);
}

uint mmpx_luma(uint c) {
  uint alpha = (c & 0xFF000000u) >> 24;
  return (((c & 0x00FF0000u) >> 16) + ((c & 0x0000FF00u) >> 8) + (c & 0x000000FFu) + 1u) *
         (256u - alpha);
}

bool mmpx_all_eq2(uint b, uint a0, uint a1) {
  return ((b ^ a0) | (b ^ a1)) == 0u;
}

bool mmpx_all_eq3(uint b, uint a0, uint a1, uint a2) {
  return ((b ^ a0) | (b ^ a1) | (b ^ a2)) == 0u;
}

bool mmpx_all_eq4(uint b, uint a0, uint a1, uint a2, uint a3) {
  return ((b ^ a0) | (b ^ a1) | (b ^ a2) | (b ^ a3)) == 0u;
}

bool mmpx_any_eq3(uint b, uint a0, uint a1, uint a2) {
  return b == a0 || b == a1 || b == a2;
}

bool mmpx_none_eq2(uint b, uint a0, uint a1) {
  return (b != a0) && (b != a1);
}

bool mmpx_none_eq4(uint b, uint a0, uint a1, uint a2, uint a3) {
  return b != a0 && b != a1 && b != a2 && b != a3;
}

vec4 mmpx(vec2 position, vec2 output_resolution) {
  ivec2 q = ivec2(floor(position * output_resolution));
  int srcX = q.x / 2;
  int srcY = q.y / 2;

  uint A = mmpx_src(ivec2(srcX - 1, srcY - 1));
  uint B = mmpx_src(ivec2(srcX, srcY - 1));
  uint C = mmpx_src(ivec2(srcX + 1, srcY - 1));
  uint D = mmpx_src(ivec2(srcX - 1, srcY));
  uint E = mmpx_src(ivec2(srcX, srcY));
  uint F = mmpx_src(ivec2(srcX + 1, srcY));
  uint G = mmpx_src(ivec2(srcX - 1, srcY + 1));
  uint H = mmpx_src(ivec2(srcX, srcY + 1));
  uint I = mmpx_src(ivec2(srcX + 1, srcY + 1));

  uint J = E;
  uint K = E;
  uint L = E;
  uint M = E;

  if (((A ^ E) | (B ^ E) | (C ^ E) | (D ^ E) | (F ^ E) | (G ^ E) | (H ^ E) | (I ^ E)) != 0u) {
    uint P = mmpx_src(ivec2(srcX, srcY - 2));
    uint S = mmpx_src(ivec2(srcX, srcY + 2));
    uint Q = mmpx_src(ivec2(srcX - 2, srcY));
    uint R = mmpx_src(ivec2(srcX + 2, srcY));
    uint Bl = mmpx_luma(B);
    uint Dl = mmpx_luma(D);
    uint El = mmpx_luma(E);
    uint Fl = mmpx_luma(F);
    uint Hl = mmpx_luma(H);

    // 1:1 slope rules
    if ((D == B && D != H && D != F) && (El >= Dl || E == A) && mmpx_any_eq3(E, A, C, G) &&
        ((El < Dl) || A != D || E != P || E != Q)) J = D;
    if ((B == F && B != D && B != H) && (El >= Bl || E == C) && mmpx_any_eq3(E, A, C, I) &&
        ((El < Bl) || C != B || E != P || E != R)) K = B;
    if ((H == D && H != F && H != B) && (El >= Hl || E == G) && mmpx_any_eq3(E, A, G, I) &&
        ((El < Hl) || G != H || E != S || E != Q)) L = H;
    if ((F == H && F != B && F != D) && (El >= Fl || E == I) && mmpx_any_eq3(E, C, G, I) &&
        ((El < Fl) || I != H || E != R || E != S)) M = F;

    // Intersection rules
    if ((E != F && mmpx_all_eq4(E, C, I, D, Q) && mmpx_all_eq2(F, B, H)) &&
        (F != mmpx_src(ivec2(srcX + 3, srcY)))) { K = F; M = F; }
    if ((E != D && mmpx_all_eq4(E, A, G, F, R) && mmpx_all_eq2(D, B, H)) &&
        (D != mmpx_src(ivec2(srcX - 3, srcY)))) { J = D; L = D; }
    if ((E != H && mmpx_all_eq4(E, G, I, B, P) && mmpx_all_eq2(H, D, F)) &&
        (H != mmpx_src(ivec2(srcX, srcY + 3)))) { L = H; M = H; }
    if ((E != B && mmpx_all_eq4(E, A, C, H, S) && mmpx_all_eq2(B, D, F)) &&
        (B != mmpx_src(ivec2(srcX, srcY - 3)))) { J = B; K = B; }
    if (Bl < El && mmpx_all_eq4(E, G, H, I, S) && mmpx_none_eq4(E, A, D, C, F)) { J = B; K = B; }
    if (Hl < El && mmpx_all_eq4(E, A, B, C, P) && mmpx_none_eq4(E, D, G, I, F)) { L = H; M = H; }
    if (Fl < El && mmpx_all_eq4(E, A, D, G, Q) && mmpx_none_eq4(E, B, C, I, H)) { K = F; M = F; }
    if (Dl < El && mmpx_all_eq4(E, C, F, I, R) && mmpx_none_eq4(E, B, A, G, H)) { J = D; L = D; }

    // 2:1 slope rules
    if (H != B) {
      if (H != A && H != E && H != C) {
        if (mmpx_all_eq3(H, G, F, R) && mmpx_none_eq2(H, D, mmpx_src(ivec2(srcX + 2, srcY - 1)))) L = M;
        if (mmpx_all_eq3(H, I, D, Q) && mmpx_none_eq2(H, F, mmpx_src(ivec2(srcX - 2, srcY - 1)))) M = L;
      }
      if (B != I && B != G && B != E) {
        if (mmpx_all_eq3(B, A, F, R) && mmpx_none_eq2(B, D, mmpx_src(ivec2(srcX + 2, srcY + 1)))) J = K;
        if (mmpx_all_eq3(B, C, D, Q) && mmpx_none_eq2(B, F, mmpx_src(ivec2(srcX - 2, srcY + 1)))) K = J;
      }
    }
    if (F != D) {
      if (D != I && D != E && D != C) {
        if (mmpx_all_eq3(D, A, H, S) && mmpx_none_eq2(D, B, mmpx_src(ivec2(srcX + 1, srcY + 2)))) J = L;
        if (mmpx_all_eq3(D, G, B, P) && mmpx_none_eq2(D, H, mmpx_src(ivec2(srcX + 1, srcY - 2)))) L = J;
      }
      if (F != E && F != A && F != G) {
        if (mmpx_all_eq3(F, C, H, S) && mmpx_none_eq2(F, B, mmpx_src(ivec2(srcX - 1, srcY + 2)))) K = M;
        if (mmpx_all_eq3(F, I, B, P) && mmpx_none_eq2(F, H, mmpx_src(ivec2(srcX - 1, srcY - 2)))) M = K;
      }
    }
  }

  // This pixel's quarter of the four.
  uint c = (q.y & 1) == 0 ? ((q.x & 1) == 0 ? J : K) : ((q.x & 1) == 0 ? L : M);
  return vec4(uvec4(c & 0xFFu, (c >> 8) & 0xFFu, (c >> 16) & 0xFFu, c >> 24)) / 255.0;
}
