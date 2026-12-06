# web/

The converter page and the player (M8), taken over from TechnoMageRecomp's `web/`:

- `index.html`, `app.js`: the CD (one multilingual image, marked by the European flag) is downloaded from
  its **fixed archive.org URL** (`games.js`, through archive.org's `/cors/` path) or taken from the user's own
  copy, checked by SHA-256 and converted in a Web Worker (`worker.js`, the `rc-web` crate as wasm-bindgen
  module), which reads the ISO and its InstallShield cabinet itself. A checked download is kept in the
  browser's storage (`downloads/`, named by its SHA-256): converting again, or for another system, takes it
  from there; removing the game removes it too.
- `play.html`, `play.js`: the player: the Rust runtime (`rc-runtime`, `rc-hle`, `rc-platform` for
  `wasm32-unknown-unknown`, built as `games/asterix-web`) plus the game's code as a second WebAssembly module
  (`rc-emit-wasm`), frames on a 2D canvas, Web Audio (effects and the MIDI music), the game's files from the
  browser's storage (OPFS). `gl.js` (TechnoMage's WebGL2 renderer) is not used by this game.

`games.js` must match `games/asterix/game.toml`: a test in `rc-manifest` checks every medium's SHA-256.
