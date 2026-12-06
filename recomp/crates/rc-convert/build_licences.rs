// SPDX-License-Identifier: MIT
//! The licences of the Rust crates and libraries the games' programs are made of, for the
//! `LICENSES.txt` every package carries (`install::LICENSES`): from `cargo metadata` (every
//! feature, every platform, the normal dependencies of the programs, so a little more than one
//! build links), their texts from the files beside their manifests (`LICENSE*`, `COPYING*`,
//! `NOTICE*`, ...), a library's source a build script compiles in (`sdl3-src`: SDL3) with them.
//! Texts shared by several crates (the Apache licence, say) are written once, with the crates
//! that use them. As WarioLand3Recomp's `recomp licenses` collects them.

use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

/// The programs whose crates are listed: the game's (native) and its browser player.
const ROOTS: &[&str] = &["asterix", "asterix-web"];
/// The licence texts of crates that carry none in their package (from their repositories).
const CRATE_TEXTS: &[(&str, &str)] = &[("rustysynth", "rustysynth.txt")];

/// The crates' part of `LICENSES.txt`, or why it could not be made.
pub fn text(workspace_root: &Path) -> Result<String, String> {
    let out = std::process::Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
        .current_dir(workspace_root)
        .args([
            "metadata",
            "--format-version",
            "1",
            "--all-features",
            "--locked",
        ])
        .output()
        .map_err(|e| format!("cargo metadata: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "cargo metadata: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let meta: Value =
        serde_json::from_slice(&out.stdout).map_err(|e| format!("cargo metadata: {e}"))?;
    let packages: HashMap<&str, &Value> = meta["packages"]
        .as_array()
        .ok_or("cargo metadata: no packages")?
        .iter()
        .filter_map(|p| Some((p["id"].as_str()?, p)))
        .collect();
    let nodes: HashMap<&str, &Value> = meta["resolve"]["nodes"]
        .as_array()
        .ok_or("cargo metadata: no resolve")?
        .iter()
        .filter_map(|n| Some((n["id"].as_str()?, n)))
        .collect();
    let workspace: BTreeSet<&str> = meta["workspace_members"]
        .as_array()
        .ok_or("cargo metadata: no workspace members")?
        .iter()
        .filter_map(Value::as_str)
        .collect();
    // From the programs along normal dependencies (not build scripts' or tests').
    let mut todo: Vec<&str> = packages
        .iter()
        .filter(|(id, p)| {
            workspace.contains(*id) && ROOTS.contains(&p["name"].as_str().unwrap_or(""))
        })
        .map(|(id, _)| *id)
        .collect();
    let mut seen = BTreeSet::new();
    while let Some(id) = todo.pop() {
        if !seen.insert(id) {
            continue;
        }
        for d in nodes
            .get(id)
            .and_then(|n| n["deps"].as_array())
            .into_iter()
            .flatten()
        {
            let normal = d["dep_kinds"]
                .as_array()
                .is_some_and(|k| k.iter().any(|k| k["kind"].is_null()));
            let Some(pkg) = d["pkg"].as_str() else {
                continue;
            };
            if normal {
                todo.push(pkg);
            } else if d["name"].as_str().is_some_and(|n| n.ends_with("_src")) {
                // A library's source a build script compiles in (sdl3-src for SDL3, linked
                // statically): its licence goes with the program.
                seen.insert(pkg);
            }
        }
    }
    let licences_dir = workspace_root.join("LICENSES");
    let mut crates: BTreeMap<String, String> = BTreeMap::new();
    // By the text with its white space made single spaces (copies of one licence differ in
    // it): the first copy's own text, and the crates.
    let mut texts: BTreeMap<String, (String, BTreeSet<String>)> = BTreeMap::new();
    for id in seen.iter().filter(|id| !workspace.contains(*id)) {
        let p = packages[id];
        let crate_name = p["name"].as_str().unwrap_or("");
        let name = format!("{crate_name} {}", p["version"].as_str().unwrap_or("?"));
        let licence = p["license"].as_str().unwrap_or("see its files").to_string();
        let dir = Path::new(p["manifest_path"].as_str().unwrap_or("")).parent();
        // A crate that carries a library's source (`-src`, `-sys`): its folders' licences too.
        let library = crate_name.ends_with("-src") || crate_name.ends_with("-sys");
        let mut files = dir.map(licence_files).unwrap_or_default();
        if library {
            for sub in dir
                .and_then(|d| std::fs::read_dir(d).ok())
                .into_iter()
                .flatten()
                .flatten()
            {
                if sub.path().is_dir() {
                    files.extend(licence_files(&sub.path()));
                }
            }
        }
        if files.is_empty() {
            for (_, file) in CRATE_TEXTS.iter().filter(|(n, _)| *n == crate_name) {
                if let Ok(t) = std::fs::read_to_string(licences_dir.join(file)) {
                    files.push(t);
                }
            }
        }
        let found = !files.is_empty();
        for t in files {
            let key = t.split_whitespace().collect::<Vec<_>>().join(" ");
            texts
                .entry(key)
                .or_insert_with(|| (t, BTreeSet::new()))
                .1
                .insert(name.clone());
        }
        let licence = if found {
            licence
        } else {
            format!("{licence} (no licence file in the crate: the licence's standard text)")
        };
        crates.insert(name, licence);
    }
    let mut s = format!(
        "Rust crates and libraries ({}; SDL3 among them, as sdl3-src)\n{}\n\n",
        crates.len(),
        "-".repeat(60)
    );
    for (name, licence) in &crates {
        s.push_str(&format!("{name}: {licence}\n"));
    }
    for (text, users) in texts.values() {
        s.push_str(&format!(
            "\nUsed by: {}\n{}\n\n{}\n",
            users.iter().cloned().collect::<Vec<_>>().join(", "),
            "-".repeat(60),
            text.trim_end()
        ));
    }
    Ok(s)
}

/// The texts of a crate's licence files, line ends made `\n`.
fn licence_files(dir: &Path) -> Vec<String> {
    let mut names: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_file())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| {
            let u = n.to_ascii_uppercase();
            [
                "LICENSE",
                "LICENCE",
                "COPYING",
                "NOTICE",
                "COPYRIGHT",
                "UNLICENSE",
            ]
            .iter()
            .any(|p| u.starts_with(p))
        })
        .collect();
    names.sort();
    names
        .iter()
        .filter_map(|n| std::fs::read_to_string(dir.join(n)).ok())
        .map(|t| t.replace("\r\n", "\n"))
        .collect()
}
