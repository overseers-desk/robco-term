//! Embeds the built-in screens found under `screens/`.
//!
//! `screens/base.toml` holds the values every screen is written against.
//! Each folder there is a group: its `group.toml` names the heading, and
//! each other `.toml` in it is one screen, embedded with its file name less
//! `.toml`, the name the settings window finds its picture by. The order
//! the screens are offered in is each file's `weight`, which
//! `src/presets.rs` reads; nothing here parses TOML, and the files are
//! listed in name order only so the generated code is the same on every
//! system.

use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("screens");
    println!("cargo:rerun-if-changed=screens");

    let mut out = format!(
        "pub const BASE: &str = include_str!({:?});\n",
        path_str(&root.join("base.toml"))
    );
    out.push_str("pub const GROUPS: &[(&str, &[(&str, &str)])] = &[\n");
    for group in listed(&root, true) {
        out.push_str(&format!(
            "    (include_str!({:?}), &[\n",
            path_str(&group.join("group.toml"))
        ));
        for screen in listed(&group, false) {
            let name = screen.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
            out.push_str(&format!(
                "        ({name:?}, include_str!({:?})),\n",
                path_str(&screen)
            ));
        }
        out.push_str("    ]),\n");
    }
    out.push_str("];\n");

    let dest =
        PathBuf::from(std::env::var("OUT_DIR").expect("cargo sets OUT_DIR")).join("screens.rs");
    fs::write(dest, out).expect("write screens.rs");
}

/// The folders (or screen `.toml` files) directly under `dir`, by name.
fn listed(dir: &Path, folders: bool) -> Vec<PathBuf> {
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|entry| entry.expect("read screens/").path())
        .filter(|path| {
            if folders {
                path.is_dir()
            } else {
                path.extension().is_some_and(|e| e == "toml") && !path.ends_with("group.toml")
            }
        })
        .collect();
    entries.sort();
    entries
}

fn path_str(path: &Path) -> &str {
    path.to_str()
        .unwrap_or_else(|| panic!("{}: not UTF-8", path.display()))
}
