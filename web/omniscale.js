// SPDX-License-Identifier: MIT
// OmniScale on WebGL2 (`scale = omniscale` in the browser): the game's picture redrawn at the size
// it is shown in, on the GPU. The fragment shader's body is the one the native window's GPU
// renderer runs too: platform/shaders/omniscale.glsl (SameBoy's OmniScale, Expat licence:
// LICENSES/OmniScale.txt), handed over by the player (`player.omniscaleShader()`).
//
//   const omni = createOmniScale(body);   // null without WebGL2
//   omni.draw(rgba, w, h, outW, outH);    // the frame; omni.canvas holds the picture
//   omni.read();                          // its pixels (RGBA, top row first), for tests
//
// A frame whose pixels are the game's picture doubled (every 2×2 block one colour: this game's
// 320×200 picture shown as 640×400) is scaled from the picture itself.

const VERTEX = `#version 300 es
in vec2 corner;
void main() { gl_Position = vec4(corner, 0.0, 1.0); }
`;

// The fragment shader: the shared body (`body`: platform/shaders/omniscale.glsl, from the
// player's rc_omniscale_glsl) between this head and main.
const HEAD = `#version 300 es
precision highp float;
precision highp int;
uniform sampler2D image;
uniform vec2 output_resolution;
out vec4 frag_color;
#define IMAGE image
`;

const MAIN = `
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

export function createOmniScale(body) {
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
  gl.attachShader(program, shader(gl.FRAGMENT_SHADER, HEAD + body + MAIN));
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
