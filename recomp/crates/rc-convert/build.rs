// SPDX-License-Identifier: MIT
//! Builds the games' manifests (games/*/game.toml) into the crate, for the converter in a browser,
//! which has no games/ directory to read; and the licences of the crates the programs are made
//! of (`build_licences.rs`), for every package's `LICENSES.txt`.

#[path = "build_licences.rs"]
mod build_licences;

use std::fmt::Write as _;
use std::path::PathBuf;

fn main() {
    let games = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../games");
    println!("cargo:rerun-if-changed={}", games.display());
    let mut list: Vec<PathBuf> = std::fs::read_dir(&games)
        .map(|d| {
            d.filter_map(Result::ok)
                .map(|e| e.path().join("game.toml"))
                .filter(|p| p.is_file())
                .collect()
        })
        .unwrap_or_default();
    list.sort();
    let mut out = String::from("[");
    for p in &list {
        println!("cargo:rerun-if-changed={}", p.display());
        let game = p
            .parent()
            .and_then(|d| d.file_name())
            .unwrap_or_default()
            .to_string_lossy();
        let _ = write!(
            out,
            "(\"games/{game}/game.toml\", include_str!({:?})),",
            p.display().to_string()
        );
    }
    out.push(']');
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    std::fs::write(out_dir.join("manifests.rs"), out).expect("manifests.rs");
    // The crates' licences: again when the lock file or the kept texts change.
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..");
    println!(
        "cargo:rerun-if-changed={}",
        root.join("Cargo.lock").display()
    );
    println!("cargo:rerun-if-changed={}", root.join("LICENSES").display());
    let crates = build_licences::text(&root).unwrap_or_else(|e| {
        println!("cargo:warning=the crates' licences are not in LICENSES.txt: {e}");
        format!(
            "Rust crates and libraries\n-------------------------\n\nNot collected when this converter \
             was built ({e}); every crate's licence is in its package, as Cargo.lock lists them.\n"
        )
    });
    std::fs::write(out_dir.join("crate_licences.txt"), crates).expect("crate_licences.txt");
}
