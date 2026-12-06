// SPDX-License-Identifier: MIT
//! Includes the lifted code when `generated/asterix/set.rs` exists (`recomp lift`), so the shell
//! also builds without it (CI, a fresh clone).

use std::path::PathBuf;

include!("build_info.rs");
include!("build_res.rs");

fn main() {
    build_info(&["src"]);
    let svg = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tools/icons/asterix.svg");
    println!("cargo:rerun-if-changed={}", svg.display());
    let svg = std::fs::read(&svg).expect("tools/icons/asterix.svg");
    // The window's icon (64 pixels, RGBA), on every system.
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    std::fs::write(out_dir.join("icon64.rgba"), icon_rgba(&svg, 64)).expect("icon");
    // Windows: the program's icon and file information.
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows") {
        let out = out_dir.join("resources.o");
        windows_resources(
            &svg,
            &FileInfo {
                version: env!("CARGO_PKG_VERSION"),
                description: "Astérix & Obélix",
                product: "AsterixObelixRecomp",
                file_name: "asterix.exe",
                comments: "Astérix & Obélix, recompiled from your own copy",
                copyright: "AsterixObelixRecomp contributors, MIT License",
            },
            &out,
        );
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../generated/asterix");
    let set = root.join("set.rs");
    println!("cargo:rerun-if-changed={}", set.display());
    // A converter shell template (RC_NO_GENERATED): no lifted code, the packaged native code
    // instead.
    println!("cargo:rerun-if-env-changed=RC_NO_GENERATED");
    let skip = std::env::var_os("RC_NO_GENERATED").is_some();
    println!("cargo:rustc-check-cfg=cfg(rc_have_generated)");
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR")).join("generated.rs");
    let text = if set.is_file() && !skip {
        check_lift(&root);
        println!("cargo:rustc-cfg=rc_have_generated");
        let set = set.canonicalize().expect("set.rs");
        format!("#[path = {:?}]\npub mod set;\n", set.display().to_string())
    } else {
        String::new()
    };
    if std::fs::read(&out).is_ok_and(|old| old == text.as_bytes()) {
        return;
    }
    std::fs::write(out, text).expect("generated.rs");
}

/// Stops the build when the lifted code is older than the manifest's discovery hints or
/// patches (`[binary.patch]`): hooks added since would be left out without a word.
fn check_lift(root: &std::path::Path) {
    let toml = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("game.toml");
    println!("cargo:rerun-if-changed={}", toml.display());
    let text = std::fs::read_to_string(&toml).expect("game.toml");
    let m = rc_manifest::parse_str(&text, &toml).expect("game.toml");
    for b in &m.binaries {
        let dir = root.join(b.output_dir_name());
        if dir.is_dir() {
            println!(
                "cargo:rerun-if-changed={}",
                dir.join(rc_manifest::LIFT_RECORD).display()
            );
        }
    }
    let stale = rc_manifest::stale_lifts(&m, root);
    if !stale.is_empty() {
        eprintln!(
            "error: generated/asterix/ ({}) was lifted with other patches or discovery hints \
             than games/asterix/game.toml has now; lift again \
             (cargo run -p rc-cli --release -- lift orig/asterix/<variant>)",
            stale.join(", ")
        );
        std::process::exit(1);
    }
}
