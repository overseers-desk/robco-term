//! Embeds the built-in screens found under `screens/`.
//!
//! `screens/base.toml` holds the values every screen is written against.
//! Each folder there is a group: its `group.toml` names the heading, and
//! each other `.toml` in it is one screen. A folder's or file's leading
//! number sets its place, compared as a number, so the list is in the
//! same order on every system whatever order it reads the directory in.
//! A screen is embedded with its file name less the number and `.toml`,
//! the name the settings window finds its picture by.
//! Nothing here parses TOML; `src/presets.rs` reads what this embeds.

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
    for group in numbered(&root, true) {
        out.push_str(&format!(
            "    (include_str!({:?}), &[\n",
            path_str(&group.join("group.toml"))
        ));
        for screen in numbered(&group, false) {
            out.push_str(&format!(
                "        ({:?}, include_str!({:?})),\n",
                file_name(&screen),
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

/// The numbered folders (or `.toml` files) directly under `dir`, in number
/// order. A name with no leading number, or a number used twice, stops the
/// build.
fn numbered(dir: &Path, folders: bool) -> Vec<PathBuf> {
    let mut entries: Vec<(u32, PathBuf)> = Vec::new();
    for entry in fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
        let path = entry.expect("read screens/").path();
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_string();
        let wanted = if folders {
            path.is_dir()
        } else {
            name.ends_with(".toml") && name != "group.toml"
        };
        if !wanted {
            continue;
        }
        let number = name
            .split('-')
            .next()
            .and_then(|n| n.parse().ok())
            .unwrap_or_else(|| {
                panic!("{}: no leading number and '-'", path.display())
            });
        if let Some((_, twin)) = entries.iter().find(|(n, _)| *n == number) {
            panic!("{} and {} share number {number}", twin.display(), path.display());
        }
        entries.push((number, path));
    }
    entries.sort();
    entries.into_iter().map(|(_, path)| path).collect()
}

/// `3-apple-ii.toml` -> `apple-ii`.
fn file_name(path: &Path) -> &str {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
    stem.split_once('-').map_or(stem, |(_, rest)| rest)
}

fn path_str(path: &Path) -> &str {
    path.to_str()
        .unwrap_or_else(|| panic!("{}: not UTF-8", path.display()))
}
