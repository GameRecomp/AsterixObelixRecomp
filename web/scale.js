// SPDX-License-Identifier: MIT
// The pixel art scalers on WebGL2 (`scale = omniscale`, `superxbr`, `mmpx`, `crt` in the
// browser): the game's picture redrawn at the size it is shown in, on the GPU, as the native
// window's renderers do. The player gives the shaders (`player.scalerShader(i)`:
// platform/shaders/, the native GPU renderers' bodies; OmniScale: SameBoy's, Expat licence,
// LICENSES/OmniScale.txt; Super-xBR: Hyllian's, MIT licence, LICENSES/Super-xBR.txt; MMPX:
// McGuire's and Gagiu's, MIT licence, LICENSES/MMPX.txt; CRT-Lottes: Timothy Lottes', public
// domain, LICENSES/CRT-Lottes.txt) and each scaler's passes (`player.scalePlan`:
// rc_platform::chain::plan): passes into framebuffers, the last step into the canvas.
//
//   const s = createScaler(player);           // null without WebGL2
//   s.draw(rgba, w, h, outW, outH, scale);    // the frame (false: not a scaler's); s.canvas holds it
//   s.read();                                 // its pixels (RGBA, top row first), for tests
//
// A frame whose pixels are the game's picture doubled (every 2×2 block one colour: this game's
// 320×200 picture shown as 640×400) is scaled from the picture itself.

const VERTEX = `#version 300 es
in vec2 corner;
void main() { gl_Position = vec4(corner, 0.0, 1.0); }
`;

// A shader: this head, its body (with `scaler_run`, from the player), then MAIN. Into the
// canvas (`flip`) the picture's top row is at the top; into a framebuffer it is the
// framebuffer's first row, as an uploaded picture has it.
const HEAD = `#version 300 es
precision highp float;
precision highp int;
uniform sampler2D image;
uniform vec2 output_resolution;
uniform float flip;
out vec4 frag_color;
#define IMAGE image
`;

const MAIN = `
void main() {
  vec2 position = gl_FragCoord.xy / output_resolution;
  if (flip > 0.5) position.y = 1.0 - position.y;
  frag_color = scaler_run(position, output_resolution);
}
`;

// The last pass's picture enlarged linearly into the canvas.
const LINEAR = `
vec4 scaler_run(vec2 position, vec2 output_resolution) {
  return texture(image, position);
}
`;

/* The picture behind a frame of doubled pixels, or null. */
export function halve(rgba, w, h) {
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

export function createScaler(player) {
  const canvas = document.createElement('canvas');
  const gl = canvas.getContext('webgl2', { preserveDrawingBuffer: true, antialias: false, alpha: false });
  if (!gl) return null;
  const quad = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, quad);
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]), gl.STATIC_DRAW);
  const compile = (body) => {
    const shader = (type, text) => {
      const s = gl.createShader(type);
      gl.shaderSource(s, text);
      gl.compileShader(s);
      if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw new Error(`scaler: ${gl.getShaderInfoLog(s)}`);
      return s;
    };
    const program = gl.createProgram();
    gl.attachShader(program, shader(gl.VERTEX_SHADER, VERTEX));
    gl.attachShader(program, shader(gl.FRAGMENT_SHADER, HEAD + body + MAIN));
    gl.bindAttribLocation(program, 0, 'corner');
    gl.linkProgram(program);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) throw new Error(`scaler: ${gl.getProgramInfoLog(program)}`);
    return {
      program,
      image: gl.getUniformLocation(program, 'image'),
      resolution: gl.getUniformLocation(program, 'output_resolution'),
      flip: gl.getUniformLocation(program, 'flip'),
    };
  };
  gl.enableVertexAttribArray(0);
  gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
  const linear = compile(LINEAR);
  // The scalers' shaders by number, compiled when first needed.
  const programs = [];
  const program = (i) => {
    if (!programs[i]) programs[i] = compile(player.scalerShader(i));
    return programs[i];
  };
  const texture = () => {
    const t = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, t);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    return t;
  };
  const picture = texture();
  // The passes' framebuffers, one a pass: { fb, tex, w, h }.
  const targets = [];
  const target = (i, w, h) => {
    let t = targets[i];
    if (t && t.w === w && t.h === h) return t;
    if (t) { gl.deleteFramebuffer(t.fb); gl.deleteTexture(t.tex); }
    const tex = texture();
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, w, h, 0, gl.RGBA, gl.UNSIGNED_BYTE, null);
    const fb = gl.createFramebuffer();
    gl.bindFramebuffer(gl.FRAMEBUFFER, fb);
    gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, tex, 0);
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    t = { fb, tex, w, h };
    targets[i] = t;
    return t;
  };
  const run = (p, src, filter, w, h, flip) => {
    gl.useProgram(p.program);
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, src);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, filter);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, filter);
    gl.uniform1i(p.image, 0);
    gl.uniform2f(p.resolution, w, h);
    gl.uniform1f(p.flip, flip ? 1 : 0);
    gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
  };
  return {
    canvas,
    draw(rgba, w, h, outW, outH, scale) {
      const half = halve(rgba, w, h);
      const [pic, pw, ph] = half ? [half, w / 2, h / 2] : [rgba, w, h];
      const plan = player.scalePlan(scale, pw, ph, outW, outH);
      if (!plan) return false;
      if (canvas.width !== outW || canvas.height !== outH) { canvas.width = outW; canvas.height = outH; }
      gl.bindBuffer(gl.ARRAY_BUFFER, quad);
      gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
      gl.bindTexture(gl.TEXTURE_2D, picture);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, pw, ph, 0, gl.RGBA, gl.UNSIGNED_BYTE, pic);
      let src = picture;
      plan.passes.forEach((pass, i) => {
        const t = target(i, pass.w, pass.h);
        gl.bindFramebuffer(gl.FRAMEBUFFER, t.fb);
        gl.viewport(0, 0, pass.w, pass.h);
        run(program(pass.shader), src, gl.NEAREST, pass.w, pass.h, false);
        src = t.tex;
      });
      gl.bindFramebuffer(gl.FRAMEBUFFER, null);
      gl.viewport(0, 0, outW, outH);
      if (plan.last === null) run(linear, src, gl.LINEAR, outW, outH, true);
      else run(program(plan.last), src, gl.NEAREST, outW, outH, true);
      return true;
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
