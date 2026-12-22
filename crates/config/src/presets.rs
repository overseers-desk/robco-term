//! The built-in screens, the user's own screens, and the chassis kits.
//!
//! A screen is everything behind the glass, a chassis is what it stands in,
//! and the two are chosen independently: any screen can sit in any chassis.
//! The config file's `[screen] name` picks the screen its `[screen]` table
//! is a diff against, and `[chassis] name` picks the kit its `[chassis]`
//! table is a diff against.
//!
//! A screen file is one `[screen]` table: its `name`, an optional `weight`,
//! its `description`, and what it changes from `screens/base.toml`, so
//! moving a value in the base moves it in every screen that does not state
//! it. The built-in files are embedded by `build.rs`, one folder per group
//! with a `group.toml` naming the heading; a fault in one panics, and the
//! tests load every one. The user's files sit in [`USER_SCREENS`] in the
//! config folder and are read on every load; a fault there is logged and
//! the file skipped. Either kind of file is valid as the other. Lighter
//! `weight` comes first, a file with none after those with one, by file
//! name. The first screen of the first group is the default screen.
//!
//! A chassis kit is everything one chassis comes with: its channel indicator,
//! its channel display, its bezel and its bank face. Each chassis has a
//! description, which the settings window shows where its Chassis row
//! offers it.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use toml_edit::DocumentMut;

use crate::schema::{ChannelDisplay, ChannelIndicator, ChassisSettings, ScreenSettings, ChassisName};

mod embedded {
    include!(concat!(env!("OUT_DIR"), "/screens.rs"));
}

/// The folder in the config folder that holds the user's own screens.
pub const USER_SCREENS: &str = "screens";

/// The heading the user's own screens are offered under, after the
/// built-in groups.
pub const USER_HEADING: &str = "My screens";

/// The built-in screens and then the user's: what `[screen] name` and
/// `--profile` choose among.
pub fn screens_in(config_dir: &Path) -> Vec<ScreenSettings> {
    let mut screens = screen_presets();
    screens.extend(user_screens(config_dir).screens);
    screens
}

/// The user's own screens, read now from `<config_dir>/screens/` in file
/// name order. Each `files` entry is the file's full path less `.toml`, so
/// its picture is that path plus `.png`. A file that is no screen, or whose
/// `name` is already offered by a built-in or an earlier file, is logged and
/// skipped.
pub fn user_screens(config_dir: &Path) -> ScreenGroup {
    let mut group = ScreenGroup {
        name: USER_HEADING.to_string(),
        screens: Vec::new(),
        descriptions: Vec::new(),
        files: Vec::new(),
    };
    let dir = config_dir.join(USER_SCREENS);
    let mut files: Vec<PathBuf> = match std::fs::read_dir(&dir) {
        Ok(entries) => entries
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| path.extension().is_some_and(|e| e == "toml"))
            .collect(),
        Err(err) => {
            if err.kind() != std::io::ErrorKind::NotFound {
                log::warn!("robco-config: {}: {err}", dir.display());
            }
            return group;
        }
    };
    files.sort();
    let base = parse(embedded::BASE);
    let built_in = screen_presets();
    for file in files {
        let read = std::fs::read_to_string(&file).map_err(|e| e.to_string());
        match read.and_then(|text| screen(&text, &base)) {
            Ok((_, settings, _))
                if built_in.iter().chain(&group.screens).any(|s| s.name == settings.name) =>
            {
                skipped(&file, &format!("a screen named {:?} is already offered", settings.name))
            }
            Ok((_, settings, description)) => {
                group.screens.push(settings);
                group.descriptions.push(description);
                group.files.push(file.with_extension("").to_string_lossy().into_owned());
            }
            Err(err) => skipped(&file, &err),
        }
    }
    group
}

/// Say once per process why `file` was skipped: every load reads the
/// folder again, and one fault would otherwise be told on each.
fn skipped(file: &Path, why: &str) {
    static TOLD: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    let line = format!("robco-config: {}: skipped: {why}", file.display());
    let mut told = TOLD.lock().unwrap_or_else(|e| e.into_inner());
    if !told.contains(&line) {
        log::warn!("{line}");
        told.push(line);
    }
}

/// The built-in screen called `name`, if there is one.
pub fn screen_preset(name: &str) -> Option<ScreenSettings> {
    groups()
        .iter()
        .flat_map(|g| &g.screens)
        .find(|s| s.name == name)
        .cloned()
}

/// The screen a file with no `[screen] name` wears.
pub fn default_screen() -> ScreenSettings {
    groups()[0].screens[0].clone()
}

/// The kit `chassis` comes with.
pub fn chassis_kit(chassis: ChassisName) -> ChassisSettings {
    chassis_kits()
        .into_iter()
        .find(|kit| kit.name == chassis)
        .expect("chassis_kits() carries one kit per chassis")
}

/// A heading the built-in screens are offered under, and its screens in
/// the order offered. The group belongs to the built-in list and not to a
/// screen: it is no config key, and a screen a user has changed is still
/// the screen its name says, under whatever group that one sits.
#[derive(Debug, Clone)]
pub struct ScreenGroup {
    pub name: String,
    pub screens: Vec<ScreenSettings>,
    /// Each screen's `description`, in the same order: what the settings
    /// window shows for a checked screen it has no picture of. Not a
    /// setting, so it is no field of [`ScreenSettings`].
    pub descriptions: Vec<String>,
    /// Each screen's file name less `.toml`, in the same order: the name
    /// the settings window finds its picture by.
    pub files: Vec<String>,
}

/// The built-in screens, in list order, the default screen first.
pub fn screen_presets() -> Vec<ScreenSettings> {
    groups().iter().flat_map(|g| g.screens.clone()).collect()
}

/// The built-in screens, grouped as the settings window offers them.
pub fn screen_groups() -> Vec<ScreenGroup> {
    groups().to_vec()
}

fn groups() -> &'static [ScreenGroup] {
    static GROUPS: OnceLock<Vec<ScreenGroup>> = OnceLock::new();
    GROUPS.get_or_init(|| {
        let base = parse(embedded::BASE);
        let mut groups: Vec<(i64, ScreenGroup)> = embedded::GROUPS
            .iter()
            .map(|(group, files)| {
                let mut entries: Vec<(Option<i64>, &str, ScreenSettings, String)> = files
                    .iter()
                    .map(|(file, text)| {
                        let (weight, settings, description) = screen(text, &base)
                            .unwrap_or_else(|e| panic!("built-in screen {file}: {e}\n{text}"));
                        (weight, *file, settings, description)
                    })
                    .collect();
                in_weight_order(&mut entries, |(weight, file, ..)| (*weight, file.to_string()));
                let mut doc = parse(group);
                let weight = doc
                    .remove("weight")
                    .and_then(|item| item.as_integer())
                    .unwrap_or_else(|| panic!("a group.toml states its weight:\n{group}"));
                let name = doc["name"]
                    .as_str()
                    .expect("a group.toml names its heading")
                    .to_string();
                let mut screens = Vec::new();
                let mut descriptions = Vec::new();
                let mut files = Vec::new();
                for (_, file, settings, description) in entries {
                    screens.push(settings);
                    descriptions.push(description);
                    files.push(file.to_string());
                }
                (weight, ScreenGroup { name, screens, descriptions, files })
            })
            .collect();
        in_weight_order(&mut groups, |(weight, group)| (Some(*weight), group.name.clone()));
        groups.into_iter().map(|(_, group)| group).collect()
    })
}

/// Lighter weight first, then those with none by name. Two that share a
/// weight would be offered in an order nobody chose, so that stops, naming
/// both.
fn in_weight_order<T>(items: &mut [T], key: impl Fn(&T) -> (Option<i64>, String)) {
    items.sort_by_key(|item| {
        let (weight, name) = key(item);
        (weight.is_none(), weight, name)
    });
    for pair in items.windows(2) {
        let (a, b) = (key(&pair[0]), key(&pair[1]));
        assert!(a.0.is_none() || a.0 != b.0, "{} and {} share weight {:?}", a.1, b.1, a.0);
    }
}

/// One screen file's weight, its settings completed from the base, and
/// its description; or why it is no screen.
fn screen(
    text: &str,
    base: &DocumentMut,
) -> Result<(Option<i64>, ScreenSettings, String), String> {
    let mut doc: DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| e.to_string())?;
    if let Some((key, _)) = doc.iter().find(|(key, _)| *key != "screen") {
        return Err(format!("`{key}` sits outside the [screen] table"));
    }
    let mut table = doc
        .remove("screen")
        .and_then(|item| item.into_table().ok())
        .ok_or("no [screen] table")?;
    if table.get("name").and_then(|item| item.as_str()).is_none() {
        return Err("the screen states no `name`".into());
    }
    let weight = match table.remove("weight") {
        None => None,
        Some(item) => Some(item.as_integer().ok_or("`weight` is not a whole number")?),
    };
    let description = table
        .remove("description")
        .and_then(|item| item.as_str().map(str::to_string))
        .ok_or("the screen states no `description`")?;
    crate::toml::fill_missing(&mut table, base.as_table());
    let mut doc = DocumentMut::new();
    *doc.as_table_mut() = table;
    let settings = crate::toml::deserialize(doc).map_err(|e| e.to_string())?;
    Ok((weight, settings, description))
}

fn parse(text: &str) -> DocumentMut {
    text.parse()
        .unwrap_or_else(|e| panic!("built-in screen file: {e}\n{text}"))
}

/// One kit per chassis, Annunciator first.
///
/// An OSD chassis draws nothing around the tube, so it reads only
/// `bank_font_name` of its kit, the face it letters in. Its other keys are
/// the Annunciator's, there for a complete table and read by nothing. The
/// sidebar letters in the screen's own font and reads nothing of its kit, so
/// its kit is the Annunciator's with only the name changed.
pub fn chassis_kits() -> Vec<ChassisSettings> {
    let annunciator = ChassisSettings {
        name: ChassisName::Annunciator,
        channel_indicator: ChannelIndicator::Glow,
        channel_display: ChannelDisplay::Led,
        frame_size: 0.3,
        screen_radius: 0.2,
        frame_color: "#001735".to_string(),
        frame_shininess: 0.3,
        bank_font_name: "COZETTE_SCALED".to_string(),
    };
    vec![
        annunciator.clone(),
        ChassisSettings {
            name: ChassisName::SlideRule,
            channel_indicator: ChannelIndicator::Pointer,
            channel_display: ChannelDisplay::Led,
            frame_size: 0.7,
            screen_radius: 1.0,
            frame_color: "#a77d37".to_string(),
            frame_shininess: 0.15,
            bank_font_name: "COZETTE_SCALED".to_string(),
        },
        ChassisSettings {
            name: ChassisName::Switchboard,
            channel_indicator: ChannelIndicator::Switch,
            channel_display: ChannelDisplay::Tape,
            frame_size: 0.2,
            screen_radius: 0.7,
            frame_color: "#461725".to_string(),
            frame_shininess: 0.2,
            bank_font_name: "DEPARTURE_MONO_SCALED".to_string(),
        },
        // Unifont, a 16-pixel bitmap that carries Japanese among much else,
        // with `UNIFONT_UPPER` behind it as the catalogue chains them.
        ChassisSettings {
            name: ChassisName::Multisync,
            bank_font_name: "UNIFONT".to_string(),
            ..annunciator.clone()
        },
        // The IBM EGA's 8x8 cell, the chunky blocks a TV's own lettering
        // was built from.
        ChassisSettings {
            name: ChassisName::Trinitron,
            bank_font_name: "IBM_EGA_8x8".to_string(),
            ..annunciator.clone()
        },
        // Unscii's 8x8, the bundled face nearest a Teletext set's
        // blocky capitals.
        ChassisSettings {
            name: ChassisName::Ceefax,
            bank_font_name: "UNSCII_8_SCALED".to_string(),
            ..annunciator.clone()
        },
        ChassisSettings {
            name: ChassisName::Sidebar,
            ..annunciator
        },
    ]
}

/// What the settings window says of a chassis where its Chassis row offers
/// it. An OSD chassis's says what it was modelled on and names the chord that
/// raises it, `Ctrl+Shift+B`, the shipped `fold_bank` chord on every
/// platform.
pub fn chassis_description(chassis: ChassisName) -> &'static str {
    match chassis {
        ChassisName::Annunciator => {
            "A patinated plate of LED windows; the channel on screen glows hotter than the rest."
        }
        ChassisName::SlideRule => {
            "Bare gunmetal with LED windows; a selector rides a rail to the channel on screen."
        }
        ChassisName::Switchboard => {
            "Dark gunmetal with a toggle switch and a tape title per channel; the channel on screen has its switch thrown."
        }
        ChassisName::Multisync => {
            "The on-screen menu of a 90s NEC MultiSync monitor: no chassis, the tube bare in its own moulding; Ctrl+Shift+B raises the channels as a column on a dark plate over the glass."
        }
        ChassisName::Trinitron => {
            "A 90s Sony Trinitron TV: no chassis, the tube bare in its own moulding; Ctrl+Shift+B raises its programme table, the channels listed by number with the time in the header; choosing one shows its number large in the corner."
        }
        ChassisName::Ceefax => {
            "BBC Ceefax teletext of the 80s: no chassis, the tube bare in its own moulding; Ctrl+Shift+B raises a channel index page across the glass, its clock ticking in the header; choosing a channel shows its number in the corner."
        }
        ChassisName::Sidebar => {
            "No chassis, the tube bare in its own moulding; the channels stand as a list down the left of the glass in the screen's own font, the channel on screen in inverse; Ctrl+Shift+B folds the list away."
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::Rasterization;
    use std::path::Path;

    /// An OSD chassis draws nothing until its chord is pressed, so the
    /// Chassis row's description is where a user learns the chord.
    #[test]
    fn every_osd_chassis_description_names_its_chord() {
        let osd: Vec<ChassisName> =
            chassis_kits().into_iter().map(|kit| kit.name).filter(|name| name.osd().is_some()).collect();
        assert!(!osd.is_empty());
        for name in osd {
            assert!(
                chassis_description(name).contains("Ctrl+Shift+B"),
                "{name:?}'s description does not name Ctrl+Shift+B"
            );
        }
    }

    #[test]
    fn every_built_in_screen_sits_in_one_group_once() {
        let names: std::collections::HashSet<String> =
            screen_presets().into_iter().map(|s| s.name).collect();
        assert_eq!(
            names.len(),
            screen_presets().len(),
            "a screen is listed twice"
        );
        assert!(screen_groups().iter().all(|g| !g.screens.is_empty()
            && g.descriptions.len() == g.screens.len()
            && g.files.len() == g.screens.len()
            && g.descriptions.iter().all(|d| !d.is_empty())));
        assert_eq!(screen_presets()[0], default_screen());
    }

    /// The schema reads no key it does not know, so a misspelt key in a
    /// screen file would be dropped silently; this catches it. (A key
    /// missing from `base.toml` fails every screen's load instead.)
    #[test]
    fn a_screen_file_states_only_screen_keys() {
        let base = parse(embedded::BASE);
        for text in embedded::GROUPS
            .iter()
            .flat_map(|(_, files)| files.iter().map(|(_, text)| text))
        {
            let doc = parse(text);
            let screen = doc["screen"].as_table().expect("a [screen] table");
            for (key, _) in screen.iter() {
                assert!(
                    key == "name"
                        || key == "weight"
                        || key == "description"
                        || base.contains_key(key),
                    "{key}:\n{text}"
                );
            }
        }
    }

    /// `build.rs` embeds only `.toml` files, so a screen file with another
    /// ending would be left out silently; this catches it.
    #[test]
    fn every_screen_file_is_built_in() {
        let listing = |dir: &Path| std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path());
        let mut files = 0;
        for group in listing(&Path::new(env!("CARGO_MANIFEST_DIR")).join("screens")) {
            if group.is_dir() {
                files += listing(&group).filter(|f| !f.ends_with("group.toml")).count();
            }
        }
        assert_eq!(
            files,
            screen_presets().len(),
            "every screen file is built in"
        );
    }

    #[test]
    fn the_modern_screens_and_the_sparcstation_are_built_in() {
        let white = screen_preset("Light Mode").expect("Light Mode is built in");
        assert_eq!(white.background_color, "#ffffff");
        assert_eq!(white.rasterization, Rasterization::ModernRasterization);
        assert!(screen_preset("Dark Mode").is_some());
        let sparc = screen_preset("Sun SPARCstation").expect("the SPARCstation is built in");
        assert_eq!(
            (sparc.font_color.as_str(), sparc.background_color.as_str()),
            ("#000000", "#ffffff")
        );
        assert_eq!(sparc.font_name, "GALLANT_SCALED");
        assert!(screen_preset("Boring").is_none());
    }

    fn user_screens(files: &[(&str, &str)]) -> Vec<String> {
        let dir = tempfile::tempdir().unwrap();
        let screens = dir.path().join(USER_SCREENS);
        std::fs::create_dir(&screens).unwrap();
        for (file, text) in files {
            std::fs::write(screens.join(file), text).unwrap();
        }
        let all = screens_in(dir.path());
        all[screen_presets().len()..].iter().map(|s| s.name.clone()).collect()
    }

    fn file(name: &str) -> String {
        format!("[screen]\nname = \"{name}\"\ndescription = \"d\"\nbloom = 0.5\n")
    }

    /// Good files load in file-name order; a malformed file, one with no
    /// name, one outside `[screen]`, and one whose name is already offered
    /// are each skipped without costing the others.
    #[test]
    fn the_users_screens_load_and_bad_files_are_skipped() {
        assert_eq!(
            user_screens(&[
                ("b.toml", &file("Bee")),
                ("a.toml", &file("Ay")),
                ("broken.toml", "[screen\nname = 1"),
                ("nameless.toml", "[screen]\ndescription = \"d\"\n"),
                ("bare.toml", "name = \"Bare\"\ndescription = \"d\"\n"),
                ("clash.toml", &file("Deep Blue")),
                ("c.toml", &file("Bee")),
                ("notes.txt", &file("Text")),
            ]),
            ["Ay", "Bee"]
        );
        assert!(user_screens(&[]).is_empty());
        let none = tempfile::tempdir().unwrap();
        assert_eq!(screens_in(none.path()), screen_presets());
    }

    /// A built-in file renamed is a user's screen, and a user's file with no
    /// weight would be valid built in: the two formats are one.
    #[test]
    fn a_built_in_file_is_a_valid_user_screen() {
        let (_, text) = embedded::GROUPS[0].1[0];
        let renamed = text.replacen("name = ", "name = \"Copied\" # ", 1);
        assert_eq!(user_screens(&[("copied.toml", &renamed)]), ["Copied"]);
        let (weight, ..) = screen(&file("Unweighted"), &parse(embedded::BASE)).unwrap();
        assert_eq!(weight, None);
    }

    #[test]
    fn a_screen_with_no_weight_follows_those_with_one_by_name() {
        let mut items = vec![(None, "b"), (Some(20), "z"), (None, "a"), (Some(10), "y")];
        in_weight_order(&mut items, |(w, n)| (*w, n.to_string()));
        assert_eq!(items.iter().map(|(_, n)| *n).collect::<Vec<_>>(), ["y", "z", "a", "b"]);
    }
}
