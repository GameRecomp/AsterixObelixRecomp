# Development

## Setup

- Rust stable (`rust-toolchain.toml`), CMake and a C compiler for the SDL3 build from source (the `sdl3` crate
  does it on the first build; nothing to install otherwise).
- `git config core.hooksPath tools/hooks` once per clone.
- Your copy of the CD as `orig/Asterix.iso` (or `cargo run -p rc-cli --release -- download asterix multi --dest orig`).

## Build and run

```sh
cargo run -p rc-cli --release -- identify orig/Asterix.iso    # which medium, which binaries
cargo run -p rc-cli --release -- extract orig/Asterix.iso     # orig/asterix/cd-multi/
cargo run -p rc-cli --release -- discover orig/asterix/cd-multi/obelixw.exe   # the coverage report
cargo run -p rc-cli --release -- lift orig/asterix/cd-multi   # generated/asterix/
cargo build --release -p asterix
target/release/asterix --game-dir orig/asterix/cd-multi
target/release/asterix --game-dir orig/asterix/cd-multi --check   # the imports the HLE layer lacks
```

Without `generated/` the shell still builds (it then needs a converter package's native code). The build stops
when `generated/` was lifted with other discovery hints than the manifest has now: lift again.

SDL3: the shell's default feature `sdl-static` builds SDL3 from source and links it statically. To link the
system's SDL3 instead: `cargo build -p asterix --no-default-features --features window`. Headless (no SDL at
all): `--no-default-features`, or `--headless` at run time.

## Run-time options

| Variable | Effect |
|----------|--------|
| `RC_GAME_DIR` | the install, as `--game-dir` |
| `RC_USER_DIR` | where settings and saves go (default `$XDG_DATA_HOME/asterixobelixrecomp`, `%APPDATA%\asterixobelixrecomp`) |
| `RC_HEADLESS` | no window, as `--headless` |
| `RC_TRACE` | comma-separated: `imports` (every import call), `files`, `debug` (`OutputDebugString`), `fps`, `profile` |
| `RC_PROFILE` | the profile's CSV file (`RC_TRACE=profile`) |
| `RC_CLOCK=virtual` | a virtual clock that moves one frame per flip (repeatable scripted runs) |
| `RC_FRAMES=n` | end after `n` frames |
| `RC_INPUT` | scripted input by frame: `150:esc 400:enter 450-500:right 520:click@320,240 600:pad-south` |
| `RC_SCREENSHOT=file.ppm`, `RC_SCREENSHOT_FRAME=n` | frame `n` as a PPM picture |

## Tests and checks

```sh
cargo test --workspace --exclude asterix
cargo clippy --workspace --all-targets
cargo fmt --all --check
tools/audit.sh
cargo test -p rc-cli -- --ignored    # tests that read the media in orig/
```
