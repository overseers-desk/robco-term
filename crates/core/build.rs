//! Embeds the bundled font faces described under `faces/`.
//!
//! Each `faces/NN-name.toml` is one face of the catalogue, and its leading
//! number is its place in the Font menu, compared as a number. The file names
//! the face (`name`, which the file name spells in lower case with hyphens),
//! its menu label (`text`), its font file under `assets/fonts/` (`file`), the
//! size it is drawn at (`pixel_size`) and whether it is a pixel face
//! (`low_resolution`); optionally the face that covers its gaps
//! (`fallback_name`), its bold drawing in the same folder (`bold`), and its
//! cell width factor (`base_width`, 1.0 unless stated).
//!
//! What this writes is the catalogue's rows, `bundled!(...)` calls that
//! `src/fonts/mod.rs` includes, so every face's bytes are `include_bytes!`
//! and every string is `'static`. A face file that breaks a rule stops the
//! build and names itself, as does a font file under `assets/fonts/` that no
//! face uses, which would otherwise ship nothing but its licence.

use std::fs;
use std::path::{Path, PathBuf};

const KEYS: &[&str] = &[
    "name",
    "text",
    "file",
    "pixel_size",
    "low_resolution",
    "fallback_name",
    "bold",
    "base_width",
];

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let faces = root.join("faces");
    let fonts = root.join("assets").join("fonts");
    println!("cargo:rerun-if-changed=faces");
    println!("cargo:rerun-if-changed=assets/fonts");

    let mut out = String::from("[\n");
    let mut used = Vec::new();
    for path in numbered(&faces) {
        out.push_str(&row(&path, &fonts, &mut used));
    }
    out.push_str("]\n");
    for folder in fs::read_dir(&fonts).expect("read assets/fonts/") {
        let folder = folder.expect("read assets/fonts/").path();
        for file in fs::read_dir(&folder).unwrap_or_else(|e| panic!("{}: {e}", folder.display())) {
            let file = file.expect("read a font folder").path();
            let font = file.extension().is_some_and(|e| e == "ttf" || e == "otf");
            let rel = file.strip_prefix(&fonts).expect("under assets/fonts/");
            let rel = rel.to_string_lossy().replace('\\', "/");
            if font && !used.contains(&rel) {
                panic!("assets/fonts/{rel}: no file under faces/ uses it");
            }
        }
    }

    let dest = PathBuf::from(std::env::var("OUT_DIR").expect("cargo sets OUT_DIR")).join("faces.rs");
    fs::write(dest, out).expect("write faces.rs");
}

/// One face file as a `bundled!` call, noting the font files it uses.
fn row(path: &Path, fonts: &Path, used: &mut Vec<String>) -> String {
    let at = path.display();
    let text = fs::read_to_string(path).unwrap_or_else(|e| panic!("{at}: {e}"));
    let table: toml::Table = text.parse().unwrap_or_else(|e| panic!("{at}: {e}"));
    if let Some(key) = table.keys().find(|k| !KEYS.contains(&k.as_str())) {
        panic!("{at}: unknown key {key:?}");
    }
    let string = |key: &str| -> Option<String> {
        table.get(key).map(|v| {
            v.as_str()
                .unwrap_or_else(|| panic!("{at}: {key} is not a string"))
                .to_string()
        })
    };
    let required = |key: &str| string(key).unwrap_or_else(|| panic!("{at}: no {key}"));

    let name = required("name");
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
    let spelled = stem.split_once('-').map(|(_, rest)| rest).unwrap_or_default();
    if spelled != name.to_lowercase().replace('_', "-") {
        panic!("{at}: the file is named {spelled:?} but describes {name:?}");
    }
    let label = required("text");
    let file = required("file");
    let (dir, font) = file
        .split_once('/')
        .unwrap_or_else(|| panic!("{at}: file {file:?} is not <folder>/<file>"));
    let exists = |rel: &str| {
        if !fonts.join(rel).is_file() {
            panic!("{at}: assets/fonts/{rel} is not there");
        }
    };
    exists(&file);
    used.push(file.clone());
    let pixel_size = table
        .get("pixel_size")
        .and_then(|v| v.as_integer())
        .unwrap_or_else(|| panic!("{at}: no whole-number pixel_size"));
    let low = table
        .get("low_resolution")
        .and_then(|v| v.as_bool())
        .unwrap_or_else(|| panic!("{at}: no true/false low_resolution"));
    let base_width = match table.get("base_width") {
        None => 1.0,
        Some(v) => v
            .as_float()
            .unwrap_or_else(|| panic!("{at}: base_width is not a number like 0.5")),
    };
    let fallback = string("fallback_name").unwrap_or_default();
    let bold = match string("bold") {
        None => String::new(),
        Some(bold) => {
            let (bold_dir, bold_font) = bold
                .split_once('/')
                .unwrap_or_else(|| panic!("{at}: bold {bold:?} is not <folder>/<file>"));
            if bold_dir != dir {
                panic!("{at}: bold {bold:?} is not in {dir}/, beside the face");
            }
            exists(&bold);
            used.push(bold.clone());
            format!(", bold = {bold_font:?}")
        }
    };
    format!(
        "    bundled!({name:?}, {label:?}, {dir:?}, {font:?}, {base_width:?}, {pixel_size}, {low}, {fallback:?}{bold}),\n"
    )
}

/// The `.toml` files directly under `dir`, in number order. A name with no
/// leading number, or a number used twice, stops the build.
fn numbered(dir: &Path) -> Vec<PathBuf> {
    let mut entries: Vec<(u32, PathBuf)> = Vec::new();
    for entry in fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
        let path = entry.expect("read faces/").path();
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_string();
        if !name.ends_with(".toml") {
            continue;
        }
        let number = name
            .split('-')
            .next()
            .and_then(|n| n.parse().ok())
            .unwrap_or_else(|| {
                panic!(
                    "{}: the name must start with its number and a '-'",
                    path.display()
                )
            });
        if let Some((_, twin)) = entries.iter().find(|(n, _)| *n == number) {
            panic!(
                "{} and {} share the number {number}",
                twin.display(),
                path.display()
            );
        }
        entries.push((number, path));
    }
    entries.sort();
    entries.into_iter().map(|(_, path)| path).collect()
}
