// SPDX-License-Identifier: MIT
// OmniScale on WebGL2 (`scale = omniscale` in the browser): the game's picture redrawn at the size
// it is shown in, on the GPU. The fragment shader is SameBoy's Shaders/OmniScale.fsh
// (https://github.com/LIJI32/SameBoy, Expat licence: LICENSES/OmniScale.txt) ported to GLSL ES
// 3.00, with its master shader's gamma (2.2) and neighbour sampling; the picture's edge repeats,
// as in platform/src/omniscale.rs, the same algorithm in Rust for the native window.
//
//   const omni = createOmniScale();       // null without WebGL2
//   omni.draw(rgba, w, h, outW, outH);    // the frame; omni.canvas holds the picture
//   omni.read();                          // its pixels (RGBA, top row first), for tests
//
// A frame whose pixels are the game's picture doubled (every 2×2 block one colour: this game's
// 320×200 picture shown as 640×400) is scaled from the picture itself.

const VERTEX = `#version 300 es
in vec2 corner;
void main() { gl_Position = vec4(corner, 0.0, 1.0); }
`;

const FRAGMENT = `#version 300 es
precision highp float;
precision highp int;
uniform sampler2D image;
uniform vec2 output_resolution;
out vec4 frag_color;

const float GAMMA = 2.2;

vec4 texel_at(vec2 position, vec2 offset) {
  ivec2 size = textureSize(image, 0);
  ivec2 at = ivec2(floor(position * vec2(size)) + offset);
  at = clamp(at, ivec2(0), size - 1);
  return pow(texelFetch(image, at, 0), vec4(GAMMA));
}

vec3 rgb_to_hq_colospace(vec4 rgb) {
  return vec3(0.250 * rgb.r + 0.250 * rgb.g + 0.250 * rgb.b,
              0.250 * rgb.r - 0.000 * rgb.g - 0.250 * rgb.b,
             -0.125 * rgb.r + 0.250 * rgb.g - 0.125 * rgb.b);
}

bool is_different(vec4 a, vec4 b) {
  vec3 diff = abs(rgb_to_hq_colospace(a) - rgb_to_hq_colospace(b));
  return diff.x > 0.018 || diff.y > 0.002 || diff.z > 0.005;
}

#define P(m, r) ((pattern & (m)) == (r))

vec4 scale(vec2 position, vec2 input_resolution, vec2 output_resolution) {
  vec2 o = vec2(1, 1);
  vec2 p = fract(position * input_resolution);
  if (p.x > 0.5) { o.x = -o.x; p.x = 1.0 - p.x; }
  if (p.y > 0.5) { o.y = -o.y; p.y = 1.0 - p.y; }

  vec4 w0 = texel_at(position, vec2(-o.x, -o.y));
  vec4 w1 = texel_at(position, vec2(   0, -o.y));
  vec4 w2 = texel_at(position, vec2( o.x, -o.y));
  vec4 w3 = texel_at(position, vec2(-o.x,    0));
  vec4 w4 = texel_at(position, vec2(   0,    0));
  vec4 w5 = texel_at(position, vec2( o.x,    0));
  vec4 w6 = texel_at(position, vec2(-o.x,  o.y));
  vec4 w7 = texel_at(position, vec2(   0,  o.y));
  vec4 w8 = texel_at(position, vec2( o.x,  o.y));

  int pattern = 0;
  if (is_different(w0, w4)) pattern |= 1 << 0;
  if (is_different(w1, w4)) pattern |= 1 << 1;
  if (is_different(w2, w4)) pattern |= 1 << 2;
  if (is_different(w3, w4)) pattern |= 1 << 3;
  if (is_different(w5, w4)) pattern |= 1 << 4;
  if (is_different(w6, w4)) pattern |= 1 << 5;
  if (is_different(w7, w4)) pattern |= 1 << 6;
  if (is_different(w8, w4)) pattern |= 1 << 7;

  if ((P(0xBF,0x37) || P(0xDB,0x13)) && is_different(w1, w5)) {
    return mix(w4, w3, 0.5 - p.x);
  }
  if ((P(0xDB,0x49) || P(0xEF,0x6D)) && is_different(w7, w3)) {
    return mix(w4, w1, 0.5 - p.y);
  }
  if ((P(0x0B,0x0B) || P(0xFE,0x4A) || P(0xFE,0x1A)) && is_different(w3, w1)) {
    return w4;
  }
  if ((P(0x6F,0x2A) || P(0x5B,0x0A) || P(0xBF,0x3A) || P(0xDF,0x5A) ||
       P(0x9F,0x8A) || P(0xCF,0x8A) || P(0xEF,0x4E) || P(0x3F,0x0E) ||
       P(0xFB,0x5A) || P(0xBB,0x8A) || P(0x7F,0x5A) || P(0xAF,0x8A) ||
       P(0xEB,0x8A)) && is_different(w3, w1)) {
    return mix(w4, mix(w4, w0, 0.5 - p.x), 0.5 - p.y);
  }
  if (P(0x0B,0x08)) {
    return mix(mix(w0 * 0.375 + w1 * 0.25 + w4 * 0.375, w4 * 0.5 + w1 * 0.5, p.x * 2.0), w4, p.y * 2.0);
  }
  if (P(0x0B,0x02)) {
    return mix(mix(w0 * 0.375 + w3 * 0.25 + w4 * 0.375, w4 * 0.5 + w3 * 0.5, p.y * 2.0), w4, p.x * 2.0);
  }
  if (P(0x2F,0x2F)) {
    float dist = length(p - vec2(0.5));
    float pixel_size = length(1.0 / (output_resolution / input_resolution));
    if (dist < 0.5 - pixel_size / 2.0) return w4;
    vec4 r;
    if (is_different(w0, w1) || is_different(w0, w3)) r = mix(w1, w3, p.y - p.x + 0.5);
    else r = mix(mix(w1 * 0.375 + w0 * 0.25 + w3 * 0.375, w3, p.y * 2.0), w1, p.x * 2.0);
    if (dist > 0.5 + pixel_size / 2.0) return r;
    return mix(w4, r, (dist - 0.5 + pixel_size / 2.0) / pixel_size);
  }
  if (P(0xBF,0x37) || P(0xDB,0x13)) {
    float dist = p.x - 2.0 * p.y;
    float pixel_size = length(1.0 / (output_resolution / input_resolution)) * sqrt(5.0);
    if (dist > pixel_size / 2.0) return w1;
    vec4 r = mix(w3, w4, p.x + 0.5);
    if (dist < -pixel_size / 2.0) return r;
    return mix(r, w1, (dist + pixel_size / 2.0) / pixel_size);
  }
  if (P(0xDB,0x49) || P(0xEF,0x6D)) {
    float dist = p.y - 2.0 * p.x;
    float pixel_size = length(1.0 / (output_resolution / input_resolution)) * sqrt(5.0);
    if (p.y - 2.0 * p.x > pixel_size / 2.0) return w3;
    vec4 r = mix(w1, w4, p.x + 0.5);
    if (dist < -pixel_size / 2.0) return r;
    return mix(r, w3, (dist + pixel_size / 2.0) / pixel_size);
  }
  if (P(0xBF,0x8F) || P(0x7E,0x0E)) {
    float dist = p.x + 2.0 * p.y;
    float pixel_size = length(1.0 / (output_resolution / input_resolution)) * sqrt(5.0);
    if (dist > 1.0 + pixel_size / 2.0) return w4;
    vec4 r;
    if (is_different(w0, w1) || is_different(w0, w3)) r = mix(w1, w3, p.y - p.x + 0.5);
    else r = mix(mix(w1 * 0.375 + w0 * 0.25 + w3 * 0.375, w3, p.y * 2.0), w1, p.x * 2.0);
    if (dist < 1.0 - pixel_size / 2.0) return r;
    return mix(r, w4, (dist + pixel_size / 2.0 - 1.0) / pixel_size);
  }
  if (P(0x7E,0x2A) || P(0xEF,0xAB)) {
    float dist = p.y + 2.0 * p.x;
    float pixel_size = length(1.0 / (output_resolution / input_resolution)) * sqrt(5.0);
    if (p.y + 2.0 * p.x > 1.0 + pixel_size / 2.0) return w4;
    vec4 r;
    if (is_different(w0, w1) || is_different(w0, w3)) r = mix(w1, w3, p.y - p.x + 0.5);
    else r = mix(mix(w1 * 0.375 + w0 * 0.25 + w3 * 0.375, w3, p.y * 2.0), w1, p.x * 2.0);
    if (dist < 1.0 - pixel_size / 2.0) return r;
    return mix(r, w4, (dist + pixel_size / 2.0 - 1.0) / pixel_size);
  }
  if (P(0x1B,0x03) || P(0x4F,0x43) || P(0x8B,0x83) || P(0x6B,0x43)) {
    return mix(w4, w3, 0.5 - p.x);
  }
  if (P(0x4B,0x09) || P(0x8B,0x89) || P(0x1F,0x19) || P(0x3B,0x19)) {
    return mix(w4, w1, 0.5 - p.y);
  }
  if (P(0xFB,0x6A) || P(0x6F,0x6E) || P(0x3F,0x3E) || P(0xFB,0xFA) ||
      P(0xDF,0xDE) || P(0xDF,0x1E)) {
    return mix(w4, w0, (1.0 - p.x - p.y) / 2.0);
  }
  if (P(0x4F,0x4B) || P(0x9F,0x1B) || P(0x2F,0x0B) ||
      P(0xBE,0x0A) || P(0xEE,0x0A) || P(0x7E,0x0A) || P(0xEB,0x4B) ||
      P(0x3B,0x1B)) {
    float dist = p.x + p.y;
    float pixel_size = length(1.0 / (output_resolution / input_resolution));
    if (dist > 0.5 + pixel_size / 2.0) return w4;
    vec4 r;
    if (is_different(w0, w1) || is_different(w0, w3)) r = mix(w1, w3, p.y - p.x + 0.5);
    else r = mix(mix(w1 * 0.375 + w0 * 0.25 + w3 * 0.375, w3, p.y * 2.0), w1, p.x * 2.0);
    if (dist < 0.5 - pixel_size / 2.0) return r;
    return mix(r, w4, (dist + pixel_size / 2.0 - 0.5) / pixel_size);
  }
  if (P(0x0B,0x01)) {
    return mix(mix(w4, w3, 0.5 - p.x), mix(w1, (w1 + w3) / 2.0, 0.5 - p.x), 0.5 - p.y);
  }
  if (P(0x0B,0x00)) {
    return mix(mix(w4, w3, 0.5 - p.x), mix(w1, w0, 0.5 - p.x), 0.5 - p.y);
  }

  float dist = p.x + p.y;
  float pixel_size = length(1.0 / (output_resolution / input_resolution));
  if (dist > 0.5 + pixel_size / 2.0) return w4;

  // More samples to solve this diagonal.
  vec4 x0 = texel_at(position, vec2(-o.x * 2.0, -o.y * 2.0));
  vec4 x1 = texel_at(position, vec2(-o.x,       -o.y * 2.0));
  vec4 x2 = texel_at(position, vec2( 0.0,       -o.y * 2.0));
  vec4 x3 = texel_at(position, vec2( o.x,       -o.y * 2.0));
  vec4 x4 = texel_at(position, vec2(-o.x * 2.0, -o.y));
  vec4 x5 = texel_at(position, vec2(-o.x * 2.0,  0.0));
  vec4 x6 = texel_at(position, vec2(-o.x * 2.0,  o.y));
  if (is_different(x0, w4)) pattern |= 1 << 8;
  if (is_different(x1, w4)) pattern |= 1 << 9;
  if (is_different(x2, w4)) pattern |= 1 << 10;
  if (is_different(x3, w4)) pattern |= 1 << 11;
  if (is_different(x4, w4)) pattern |= 1 << 12;
  if (is_different(x5, w4)) pattern |= 1 << 13;
  if (is_different(x6, w4)) pattern |= 1 << 14;
  int diagonal_bias = -7;
  while (pattern != 0) {
    diagonal_bias += pattern & 1;
    pattern >>= 1;
  }
  if (diagonal_bias <= 0) {
    vec4 r = mix(w1, w3, p.y - p.x + 0.5);
    if (dist < 0.5 - pixel_size / 2.0) return r;
    return mix(r, w4, (dist + pixel_size / 2.0 - 0.5) / pixel_size);
  }
  return w4;
}

void main() {
  vec2 position = gl_FragCoord.xy / output_resolution;
  position.y = 1.0 - position.y;
  vec2 input_resolution = vec2(textureSize(image, 0));
  frag_color = pow(scale(position, input_resolution, output_resolution), vec4(1.0 / GAMMA));
}
`;

/* The picture behind a frame of doubled pixels, or null. */
function halve(rgba, w, h) {
  if (w % 2 || h % 2) return null;
  const src = new Uint32Array(rgba.buffer, rgba.byteOffset, w * h);
  const out = new Uint32Array((w / 2) * (h / 2));
  let k = 0;
  for (let y = 0; y < h; y += 2) {
    const a = y * w;
    const b = a + w;
    for (let x = 0; x < w; x += 2) {
      const p = src[a + x];
      if (src[a + x + 1] !== p || src[b + x] !== p || src[b + x + 1] !== p) return null;
      out[k] = p;
      k += 1;
    }
  }
  return new Uint8Array(out.buffer);
}

export function createOmniScale() {
  const canvas = document.createElement('canvas');
  const gl = canvas.getContext('webgl2', { preserveDrawingBuffer: true, antialias: false, alpha: false });
  if (!gl) return null;
  const shader = (type, text) => {
    const s = gl.createShader(type);
    gl.shaderSource(s, text);
    gl.compileShader(s);
    if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw new Error(`OmniScale: ${gl.getShaderInfoLog(s)}`);
    return s;
  };
  const program = gl.createProgram();
  gl.attachShader(program, shader(gl.VERTEX_SHADER, VERTEX));
  gl.attachShader(program, shader(gl.FRAGMENT_SHADER, FRAGMENT));
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) throw new Error(`OmniScale: ${gl.getProgramInfoLog(program)}`);
  gl.useProgram(program);
  const quad = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, quad);
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]), gl.STATIC_DRAW);
  const corner = gl.getAttribLocation(program, 'corner');
  gl.enableVertexAttribArray(corner);
  gl.vertexAttribPointer(corner, 2, gl.FLOAT, false, 0, 0);
  const texture = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, texture);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
  gl.uniform1i(gl.getUniformLocation(program, 'image'), 0);
  const resolution = gl.getUniformLocation(program, 'output_resolution');
  return {
    canvas,
    draw(rgba, w, h, outW, outH) {
      const half = halve(rgba, w, h);
      const [pic, pw, ph] = half ? [half, w / 2, h / 2] : [rgba, w, h];
      if (canvas.width !== outW || canvas.height !== outH) { canvas.width = outW; canvas.height = outH; }
      gl.viewport(0, 0, outW, outH);
      gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, pw, ph, 0, gl.RGBA, gl.UNSIGNED_BYTE, pic);
      gl.uniform2f(resolution, outW, outH);
      gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
    },
    read() {
      const { width: w, height: h } = canvas;
      const px = new Uint8Array(w * h * 4);
      gl.readPixels(0, 0, w, h, gl.RGBA, gl.UNSIGNED_BYTE, px);
      // WebGL's rows start at the bottom.
      const out = new Uint8Array(w * h * 4);
      for (let y = 0; y < h; y += 1) out.set(px.subarray((h - 1 - y) * w * 4, (h - y) * w * 4), y * w * 4);
      return out;
    },
  };
}
