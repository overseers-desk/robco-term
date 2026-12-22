//! Embeds the bundled font faces described under `faces/`.
//!
//! Each `faces/name.toml` is one face of the catalogue, and the catalogue,
//! with it the Font menu, is in alphabetical order of the faces' labels, the
//! label-less faces last. The file names
//! the face (`name`, which the file name spells in lower case with hyphens),
//! its menu label (`text`), its font file under `assets/fonts/` (`file`), the
//! size it is drawn at (`pixel_size`) and whether it is a pixel face
//! (`low_resolution`); optionally the face that covers its gaps
//! (`fallback_name`), its bold drawing in the same folder (`bold`), and its
//! cell width factor (`base_width`, 1.0 unless stated).
//!
//! A bitmap face published as BDF or PCF names its files as a list, one per
//! pixel size, in `file` and in `bold`. The build reads them as published and
//! writes each list out as one OpenType bitmap font with a strike per size
//! (`bitmap_font::to_otb`), which is what the binary carries.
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

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("cargo sets OUT_DIR"));
    let mut used = Vec::new();
    let mut rows: Vec<(String, String)> = Vec::new();
    for entry in fs::read_dir(&faces).unwrap_or_else(|e| panic!("{}: {e}", faces.display())) {
        let path = entry.expect("read faces/").path();
        if path.extension().is_some_and(|e| e == "toml") {
            rows.push(row(&path, &fonts, &out_dir, &mut used));
        }
    }
    // The label, compared without case; a face with none (one carried only
    // to cover another's gaps) after every labelled one.
    rows.sort_by_key(|(label, row)| (label.is_empty(), label.to_lowercase(), row.clone()));
    let mut out = String::from("[\n");
    for (_, row) in &rows {
        out.push_str(row);
    }
    out.push_str("]\n");
    for folder in fs::read_dir(&fonts).expect("read assets/fonts/") {
        let folder = folder.expect("read assets/fonts/").path();
        for file in fs::read_dir(&folder).unwrap_or_else(|e| panic!("{}: {e}", folder.display())) {
            let file = file.expect("read a font folder").path();
            let font = is_font_file(&file);
            let rel = file.strip_prefix(&fonts).expect("under assets/fonts/");
            let rel = rel.to_string_lossy().replace('\\', "/");
            if font && !used.contains(&rel) {
                panic!("assets/fonts/{rel}: no file under faces/ uses it");
            }
        }
    }

    fs::write(out_dir.join("faces.rs"), out).expect("write faces.rs");
}

fn is_font_file(path: &Path) -> bool {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    [".ttf", ".otf", ".bdf", ".pcf", ".pcf.gz"].iter().any(|ext| name.ends_with(ext))
}

/// A face's `file` or `bold`: one font file, or a bitmap face's files, one
/// per size. Answers the first file, which names the face's source, and the
/// path the binary includes.
fn font_files(
    at: &dyn std::fmt::Display,
    key: &str,
    value: &toml::Value,
    fonts: &Path,
    out: &Path,
    used: &mut Vec<String>,
) -> (String, PathBuf) {
    let files: Vec<String> = match value {
        toml::Value::String(file) => vec![file.clone()],
        toml::Value::Array(list) => list
            .iter()
            .map(|v| {
                v.as_str()
                    .unwrap_or_else(|| panic!("{at}: {key} lists something not a string"))
                    .to_string()
            })
            .collect(),
        _ => panic!("{at}: {key} is neither a file nor a list of them"),
    };
    let Some(first) = files.first().cloned() else {
        panic!("{at}: {key} lists no file");
    };
    for file in &files {
        if !fonts.join(file).is_file() {
            panic!("{at}: assets/fonts/{file} is not there");
        }
        used.push(file.clone());
    }
    if !matches!(value, toml::Value::Array(_)) {
        return (first.clone(), fonts.join(first));
    }
    let faces: Vec<_> = files
        .iter()
        .map(|file| {
            let bytes = fs::read(fonts.join(file)).unwrap_or_else(|e| panic!("{at}: {file}: {e}"));
            bitmap_font::read(&bytes).unwrap_or_else(|e| panic!("{at}: {file}: {e}"))
        })
        .collect();
    let otb = bitmap_font::to_otb(&faces).unwrap_or_else(|e| panic!("{at}: {key}: {e}"));
    let stem = Path::new(&first).file_stem().and_then(|s| s.to_str()).unwrap_or("face");
    let dest = out.join(format!("{stem}.otb"));
    fs::write(&dest, otb).unwrap_or_else(|e| panic!("{}: {e}", dest.display()));
    (first, dest)
}

/// One face file as its label and its `bundled!` call, noting the font files
/// it uses.
fn row(path: &Path, fonts: &Path, out: &Path, used: &mut Vec<String>) -> (String, String) {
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
    let spelled = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
    if spelled != name.to_lowercase().replace('_', "-") {
        panic!("{at}: the file is named {spelled:?} but describes {name:?}");
    }
    let label = required("text");
    let file = table.get("file").unwrap_or_else(|| panic!("{at}: no file"));
    if let toml::Value::String(single) = file {
        if !(single.ends_with(".ttf") || single.ends_with(".otf")) {
            panic!("{at}: file {single:?} is not TrueType or OpenType; a bitmap face lists its files");
        }
    }
    let (first, include) = font_files(&at, "file", file, fonts, out, used);
    let dir = first
        .split_once('/')
        .map(|(dir, _)| dir.to_string())
        .unwrap_or_else(|| panic!("{at}: file {first:?} is not <folder>/<file>"));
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
    let bold = match table.get("bold") {
        None => String::new(),
        Some(bold) => {
            let (bold_first, bold_include) = font_files(&at, "bold", bold, fonts, out, used);
            if !bold_first.starts_with(&format!("{dir}/")) {
                panic!("{at}: bold {bold_first:?} is not in {dir}/, beside the face");
            }
            format!(", bold = {:?}", bold_include.to_string_lossy())
        }
    };
    let source = format!(":/fonts/{first}");
    let include = include.to_string_lossy();
    let call = format!(
        "    bundled!({name:?}, {label:?}, {source:?}, {include:?}, {base_width:?}, {pixel_size}, {low}, {fallback:?}{bold}),\n"
    );
    (label, call)
}
