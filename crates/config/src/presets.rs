//! The built-in screens and the chassis kits.
//!
//! A screen is everything behind the glass, a chassis is what it stands in,
//! and the two are chosen independently: any screen can sit in any chassis.
//! The config file's `[screen] name` picks the built-in screen its `[screen]`
//! table is a diff against, and `[chassis] shell` picks the kit its
//! `[chassis]` table is a diff against.
//!
//! The screens are the files under `screens/`, embedded by `build.rs`: one
//! folder per group, its `group.toml` naming the heading, and one file per
//! screen, each folder and file numbered for its place. A screen file holds
//! its `name` and what it changes from `screens/base.toml`: moving a value
//! in the base moves it in every screen that does not restate it,
//! deliberately, so a screen pins a value by stating it. The first screen
//! of the first group is the default screen, the one a file with no
//! `[screen] name` wears.
//!
//! A chassis kit is everything one shell comes with: its channel indicator,
//! its channel display, its bezel and its bank face.

use std::sync::OnceLock;

use toml_edit::DocumentMut;

use crate::schema::{ChannelDisplay, ChannelIndicator, ChassisSettings, ScreenSettings, Shell};

mod embedded {
    include!(concat!(env!("OUT_DIR"), "/screens.rs"));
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

/// The kit `shell` comes with.
pub fn chassis_kit(shell: Shell) -> ChassisSettings {
    chassis_kits()
        .into_iter()
        .find(|kit| kit.shell == shell)
        .expect("chassis_kits() carries one kit per shell")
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
    /// window says about the screen it has checked. Not a setting, so it
    /// is no field of [`ScreenSettings`].
    pub descriptions: Vec<String>,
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
        embedded::GROUPS
            .iter()
            .map(|(group, screens)| {
                let (screens, descriptions) =
                    screens.iter().map(|text| screen(text, &base)).unzip();
                ScreenGroup {
                    name: parse(group)["name"]
                        .as_str()
                        .expect("a group.toml names its heading")
                        .to_string(),
                    screens,
                    descriptions,
                }
            })
            .collect()
    })
}

/// One screen file, completed from the base, and its description. The
/// files are this crate's own and its tests load every one, so a fault
/// here fails the tests before it can reach a launch.
fn screen(text: &str, base: &DocumentMut) -> (ScreenSettings, String) {
    let mut doc = parse(text);
    let description = doc
        .remove("description")
        .and_then(|item| item.as_str().map(str::to_string))
        .unwrap_or_else(|| panic!("a screen file describes its screen:\n{text}"));
    crate::toml::fill_missing(doc.as_table_mut(), base.as_table());
    let settings =
        crate::toml::deserialize(doc).unwrap_or_else(|e| panic!("built-in screen: {e}\n{text}"));
    (settings, description)
}

fn parse(text: &str) -> DocumentMut {
    text.parse()
        .unwrap_or_else(|e| panic!("built-in screen file: {e}\n{text}"))
}

/// One kit per shell, Annunciator first.
pub fn chassis_kits() -> Vec<ChassisSettings> {
    vec![
        ChassisSettings {
            shown: true,
            shell: Shell::Annunciator,
            channel_indicator: ChannelIndicator::Glow,
            channel_display: ChannelDisplay::Led,
            frame_size: 0.3,
            screen_radius: 0.2,
            frame_color: "#001735".to_string(),
            frame_shininess: 0.3,
            bank_font_name: "COZETTE_SCALED".to_string(),
        },
        ChassisSettings {
            shown: true,
            shell: Shell::SlideRule,
            channel_indicator: ChannelIndicator::Pointer,
            channel_display: ChannelDisplay::Led,
            frame_size: 0.7,
            screen_radius: 1.0,
            frame_color: "#a77d37".to_string(),
            frame_shininess: 0.15,
            bank_font_name: "COZETTE_SCALED".to_string(),
        },
        ChassisSettings {
            shown: true,
            shell: Shell::Switchboard,
            channel_indicator: ChannelIndicator::Switch,
            channel_display: ChannelDisplay::Tape,
            frame_size: 0.2,
            screen_radius: 0.7,
            frame_color: "#461725".to_string(),
            frame_shininess: 0.2,
            bank_font_name: "DEPARTURE_MONO_SCALED".to_string(),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::Rasterization;
    use std::path::Path;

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
            && g.descriptions.iter().all(|d| !d.is_empty())));
        assert_eq!(screen_presets()[0], default_screen());
    }

    /// The schema reads no key it does not know, so a misspelt key in a
    /// screen file would be dropped silently; this catches it. (A key
    /// missing from `base.toml` fails every screen's load instead.)
    #[test]
    fn a_screen_file_states_only_screen_keys() {
        let base = parse(embedded::BASE);
        for text in embedded::GROUPS.iter().flat_map(|(_, screens)| *screens) {
            for (key, _) in parse(text).iter() {
                assert!(
                    key == "name" || key == "description" || base.contains_key(key),
                    "{key}:\n{text}"
                );
            }
        }
    }

    /// A folder's and a file's name after its number is its heading's or
    /// screen's name in lower case, each run of other characters one `-`,
    /// so a renamed screen cannot leave its old file name behind.
    #[test]
    fn each_file_is_named_for_its_screen() {
        let named_for = |path: &Path, toml: &Path| {
            let name = parse(&std::fs::read_to_string(toml).unwrap())["name"]
                .as_str()
                .expect("names its screen or heading")
                .to_lowercase();
            let slug: Vec<&str> = name.split(|c: char| !c.is_ascii_alphanumeric()).collect();
            let stem = path.file_stem().unwrap().to_str().unwrap();
            let after_number = stem.split_once('-').expect("numbered").1;
            assert_eq!(
                after_number,
                slug.into_iter()
                    .filter(|p| !p.is_empty())
                    .collect::<Vec<_>>()
                    .join("-")
            );
        };
        let listing = |dir: &Path| std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path());
        let mut files = 0;
        for group in listing(&Path::new(env!("CARGO_MANIFEST_DIR")).join("screens")) {
            if group.is_dir() {
                named_for(&group, &group.join("group.toml"));
                for file in listing(&group).filter(|f| !f.ends_with("group.toml")) {
                    named_for(&file, &file);
                    files += 1;
                }
            }
        }
        assert_eq!(
            files,
            screen_presets().len(),
            "every screen file is built in"
        );
    }

    #[test]
    fn the_plain_screens_and_the_sparcstation_are_built_in() {
        let white = screen_preset("Plain White").expect("Plain White is built in");
        assert_eq!(white.background_color, "#ffffff");
        assert_eq!(white.rasterization, Rasterization::ModernRasterization);
        assert!(screen_preset("Plain Black").is_some());
        let sparc = screen_preset("Sun SPARCstation").expect("the SPARCstation is built in");
        assert_eq!(
            (sparc.font_color.as_str(), sparc.background_color.as_str()),
            ("#000000", "#ffffff")
        );
        assert_eq!(sparc.font_name, "GALLANT_SCALED");
        assert!(screen_preset("Boring").is_none());
    }
}
