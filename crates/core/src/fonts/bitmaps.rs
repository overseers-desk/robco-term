//! The machine's bitmap fonts: BDF and PCF families, offered as pixel faces.
//!
//! `fontdb` loads only `.ttf`, `.ttc`, `.otf` and `.otc`, so the X11 bitmap
//! fonts a machine carries (`/usr/share/fonts/X11/misc/*.pcf.gz`, a user's
//! own `.bdf`) and the OpenType bitmap fonts distributions now package them
//! as (`.otb`) never reach it. This walks the same font directories for
//! them. An `.otb` is OpenType and goes into the database like any other
//! face. A BDF or PCF file is described here, from its header, and
//! converted to an OTB only when the face is drawn
//! ([`bitmap_data`]); past that, it is a pixel face like the bundled ones.
//!
//! A family is published as one file per size and weight, and as more than
//! one drawing at one size: X11's Fixed carries 13 px at 6, 7 and 8 pixels
//! wide. A menu entry is the family with its set width and added style
//! (`Fixed SemiCondensed`, `Fixed ja`), monospaced, upright and regular,
//! with one drawing per pixel size, the first file in path order.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use cosmic_text::fontdb;

/// One bitmap family as the font menu offers it.
#[derive(Clone, Debug, PartialEq)]
pub struct BitmapFamily {
    /// The family, with its set width and added style where it states them.
    pub label: String,
    /// The file that draws each size, smallest first.
    pub sizes: Vec<(u32, PathBuf)>,
    /// The smallest size's rows above and below the baseline and its cell
    /// width, for the cell's aspect.
    pub ascent: i32,
    pub descent: i32,
    pub advance: u32,
}

/// The font directories, as the platform lists them.
#[cfg(all(unix, not(target_os = "macos")))]
pub fn font_dirs() -> Vec<PathBuf> {
    let mut config = fontconfig_parser::FontConfig::default();
    for file in super::subpixel::default_config_files() {
        let _ = config.merge_config(&file);
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let mut dirs: Vec<PathBuf> = config
        .dirs
        .into_iter()
        .filter_map(|d| match d.path.strip_prefix("~") {
            Ok(rest) => home.as_ref().map(|h| h.join(rest)),
            Err(_) => Some(d.path),
        })
        .collect();
    if dirs.is_empty() {
        // No fontconfig: the directories it would have named.
        dirs = vec!["/usr/share/fonts".into(), "/usr/local/share/fonts".into()];
        if let Some(home) = home {
            dirs.push(home.join(".fonts"));
            dirs.push(home.join(".local/share/fonts"));
        }
    }
    dirs
}

#[cfg(target_os = "macos")]
pub fn font_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = vec!["/Library/Fonts".into(), "/System/Library/Fonts".into()];
    if let Some(home) = std::env::var_os("HOME") {
        dirs.push(Path::new(&home).join("Library/Fonts"));
    }
    dirs
}

#[cfg(windows)]
pub fn font_dirs() -> Vec<PathBuf> {
    let root = std::env::var_os("SYSTEMROOT").unwrap_or_else(|| "C:\\Windows".into());
    let mut dirs = vec![Path::new(&root).join("Fonts")];
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(Path::new(&local).join("Microsoft\\Windows\\Fonts"));
    }
    dirs
}

#[cfg(not(any(unix, windows)))]
pub fn font_dirs() -> Vec<PathBuf> {
    Vec::new()
}

enum Kind {
    OpenTypeBitmap,
    Bitmap,
}

fn kind(path: &Path) -> Option<Kind> {
    let name = path.file_name()?.to_str()?.to_ascii_lowercase();
    if name.ends_with(".otb") {
        Some(Kind::OpenTypeBitmap)
    } else if [".bdf", ".pcf", ".pcf.gz", ".bdf.gz"].iter().any(|e| name.ends_with(e)) {
        Some(Kind::Bitmap)
    } else {
        None
    }
}

/// Walk `dirs` for bitmap fonts: each `.otb` into `db`, and the BDF and PCF
/// families, minus those whose label a face in `db` already carries.
pub fn scan(dirs: &[PathBuf], db: &mut fontdb::Database) -> Vec<BitmapFamily> {
    let mut files = Vec::new();
    let mut seen = Vec::new();
    for dir in dirs {
        collect(dir, &mut seen, &mut files);
    }
    files.sort();
    let mut described = Vec::new();
    for path in files {
        match kind(&path) {
            Some(Kind::OpenTypeBitmap) => {
                if let Err(e) = db.load_font_file(&path) {
                    log::warn!("cannot load the system font {}: {e}", path.display());
                }
            }
            Some(Kind::Bitmap) => match std::fs::read(&path).map_err(|e| e.to_string()).and_then(|bytes| {
                bitmap_font::describe(&bytes).map_err(|e| e.to_string())
            }) {
                Ok(d) => described.push((path, d)),
                // Most bitmap fonts on a machine are in an encoding other
                // than Unicode, so a refusal is ordinary and not a warning.
                Err(e) => log::debug!("skipping the bitmap font {}: {e}", path.display()),
            },
            None => {}
        }
    }
    let taken: Vec<String> = db
        .faces()
        .filter_map(|f| f.families.first().map(|(n, _)| n.clone()))
        .collect();
    families(described, &taken)
}

fn collect(dir: &Path, seen: &mut Vec<PathBuf>, files: &mut Vec<PathBuf>) {
    let Ok(canonical) = dir.canonicalize() else {
        return;
    };
    if seen.contains(&canonical) {
        return;
    }
    seen.push(canonical);
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, seen, files);
        } else if kind(&path).is_some() {
            files.push(path);
        }
    }
}

/// The described files as menu families, in label order.
fn families(described: Vec<(PathBuf, bitmap_font::Description)>, taken: &[String]) -> Vec<BitmapFamily> {
    let mut out: Vec<BitmapFamily> = Vec::new();
    for (path, d) in described {
        if !d.style.monospace || d.style.bold || d.style.italic {
            continue;
        }
        let mut label = d.style.family.clone();
        for part in [&d.set_width, &d.add_style] {
            if !part.is_empty() && !part.eq_ignore_ascii_case("normal") {
                label = format!("{label} {part}");
            }
        }
        if taken.contains(&label) {
            continue;
        }
        match out.iter_mut().find(|f| f.label == label) {
            Some(family) => {
                if family.sizes.iter().all(|(size, _)| *size != d.pixel_size) {
                    family.sizes.push((d.pixel_size, path));
                    if d.pixel_size < family.sizes[0].0 {
                        (family.ascent, family.descent, family.advance) = (d.ascent, d.descent, d.advance);
                    }
                }
            }
            None => out.push(BitmapFamily {
                label,
                sizes: vec![(d.pixel_size, path)],
                ascent: d.ascent,
                descent: d.descent,
                advance: d.advance,
            }),
        }
    }
    for family in &mut out {
        family.sizes.sort_by_key(|(size, _)| *size);
    }
    out.sort_by(|a, b| a.label.cmp(&b.label));
    out
}

/// A bitmap family's faces as one OpenType bitmap font, built on first use
/// and kept, as a system face's file is ([`super::system::face_data`]).
/// A file that no longer reads comes back empty.
pub fn bitmap_data(label: &str, sizes: &[(u32, PathBuf)]) -> &'static [u8] {
    static CACHE: OnceLock<Mutex<HashMap<Vec<PathBuf>, &'static [u8]>>> = OnceLock::new();
    let key: Vec<PathBuf> = sizes.iter().map(|(_, p)| p.clone()).collect();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut cache = cache.lock().expect("the bitmap-face cache is never poisoned");
    if let Some(data) = cache.get(&key) {
        return data;
    }
    let built = key
        .iter()
        .map(|path| {
            let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
            let mut face = bitmap_font::read(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
            face.style.family = label.to_string();
            Ok(face)
        })
        .collect::<Result<Vec<_>, String>>()
        .and_then(|faces| bitmap_font::to_otb(&faces).map_err(|e| e.to_string()));
    match built {
        Ok(otb) => {
            let data: &'static [u8] = Box::leak(otb.into_boxed_slice());
            cache.insert(key, data);
            data
        }
        Err(e) => {
            log::warn!("cannot read the bitmap font {label}: {e}");
            &[]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn description(family: &str, set_width: &str, size: u32, bold: bool) -> bitmap_font::Description {
        bitmap_font::Description {
            style: bitmap_font::Style {
                family: family.into(),
                bold,
                italic: false,
                monospace: true,
            },
            set_width: set_width.into(),
            add_style: String::new(),
            pixel_size: size,
            ascent: size as i32 - 2,
            descent: 2,
            advance: size / 2,
        }
    }

    #[test]
    fn one_family_one_entry_one_drawing_a_size() {
        let described = vec![
            ("a/6x13.pcf.gz".into(), description("Fixed", "SemiCondensed", 13, false)),
            ("a/7x13.pcf.gz".into(), description("Fixed", "Normal", 13, false)),
            ("a/8x13.pcf.gz".into(), description("Fixed", "Normal", 13, false)),
            ("a/9x15.pcf.gz".into(), description("Fixed", "Normal", 15, false)),
            ("a/6x10.pcf.gz".into(), description("Fixed", "Normal", 10, false)),
            ("a/7x13B.pcf.gz".into(), description("Fixed", "Normal", 13, true)),
            ("b/ter-u14n.pcf.gz".into(), description("Terminus", "Normal", 14, false)),
        ];
        let families = families(described, &["Terminus".to_string()]);
        let summary: Vec<_> = families
            .iter()
            .map(|f| (f.label.as_str(), f.sizes.iter().map(|(s, p)| (*s, p.to_str().unwrap())).collect::<Vec<_>>()))
            .collect();
        assert_eq!(
            summary,
            [
                ("Fixed", vec![(10, "a/6x10.pcf.gz"), (13, "a/7x13.pcf.gz"), (15, "a/9x15.pcf.gz")]),
                ("Fixed SemiCondensed", vec![(13, "a/6x13.pcf.gz")]),
            ]
        );
        assert_eq!((families[0].ascent, families[0].advance), (8, 5), "the smallest size's cell");
    }
}
