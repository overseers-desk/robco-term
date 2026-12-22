//! The settings dump: everything an external settings tool needs that the
//! config file itself does not carry.
//!
//! The config file is a diff against defaults (`docs/config-format.md`), so
//! a tool showing effective values needs the defaults, the built-in screens
//! `[screen] name` selects among, the chassis kits `[chassis] name` selects
//! among, and the value lists for the enum-shaped keys. All of that lives in
//! this crate (and, for the font catalogue, in the running binary), so
//! `robco-term --dump-settings` prints it: the settings window reads this at
//! open and states none of it itself.
//!
//! The output is TOML: `[general]` / `[screen]` / `[chassis]` / `[ssh]` /
//! `[critters]` / `[serial]` hold the fully-resolved defaults, `[ssh_host_defaults]`
//! what a fresh `[[ssh.host]]` row holds (row defaults, not a config table
//! of its own),
//! `[[screen_presets]]` the screens and `[[chassis_kits]]` the kit
//! each chassis comes with, every field resolved (a consumer never redoes the
//! diff-against-default resolution `presets.rs` states them in),
//! `[[screen_groups]]` the headings the screens are offered under, the
//! user's own last, each naming its screens in the order offered and giving
//! a `descriptions` list and a `files` list (each screen's file name, which
//! names its picture; for a user's screen its full path) in the same order,
//! `[chassis_descriptions]` a line for each chassis by its stored name,
//! `drawn_chassis` the stored names of the chassis that are drawn around
//! the tube, each bringing its own frame and bank, `screen_font_chassis`
//! the stored names of the chassis that letter their bank in the screen's
//! own font and so have no face of their own to choose, `[[fonts]]` the bundled
//! font catalogue, and `[values]` the admissible strings for each enum key.
//!
//! What the machine has installed is [`dump_fonts_only`], a `[[fonts]]`
//! document of its own, because that answer costs a walk of the platform's
//! font directories and this one does not: a tool asks for it when the user
//! is choosing a system font and not on every refresh.

use serde::Serialize;

use crate::schema::{
    ChannelDisplay, ChannelIndicator, ChassisSettings, GeneralSettings, Rasterization,
    ScreenSettings, SelectionModel, ChassisName, CritterTiming,
};

/// One font catalogue entry: the key settings persist, the label a menu
/// shows for it, its design size and class, and the sizes the font size row
/// offers: for a bundled pixel face the sizes it is drawn at, for a system
/// family the sizes its embedded bitmap strikes draw it at.
#[derive(Debug, Clone, Serialize)]
pub struct FontListing {
    pub name: String,
    pub text: String,
    pub pixel_size: u32,
    pub low_resolution: bool,
    pub pixel_sizes: Vec<u32>,
}

/// One heading of the screen picker: its name and the built-in screens
/// under it, by name, in the order offered.
#[derive(Serialize)]
struct ScreenGroupListing {
    name: String,
    screens: Vec<String>,
    descriptions: Vec<String>,
    files: Vec<String>,
}

#[derive(Serialize)]
struct Values {
    rasterization: Vec<Rasterization>,
    name: Vec<ChassisName>,
    channel_indicator: Vec<ChannelIndicator>,
    channel_display: Vec<ChannelDisplay>,
    selection_model: Vec<SelectionModel>,
    timing: Vec<CritterTiming>,
}

#[derive(Serialize)]
struct Dump {
    general: GeneralSettings,
    screen: ScreenSettings,
    chassis: ChassisSettings,
    ssh: crate::schema::SshSettings,
    critters: crate::schema::CritterSettings,
    serial: crate::schema::SerialSettings,
    bindings: crate::schema::BindingsSettings,
    /// What a fresh `[[ssh.host]]` row holds before the user types: the
    /// shipped `[ssh]` table has no rows, so the per-row defaults appear
    /// nowhere else in this dump.
    ssh_host_defaults: crate::schema::SshHost,
    screen_presets: Vec<ScreenSettings>,
    screen_groups: Vec<ScreenGroupListing>,
    chassis_kits: Vec<ChassisSettings>,
    chassis_descriptions: std::collections::BTreeMap<String, &'static str>,
    drawn_chassis: Vec<ChassisName>,
    screen_font_chassis: Vec<ChassisName>,
    fonts: Vec<FontListing>,
    values: Values,
}

/// The whole dump as a TOML document. `fonts` comes from the caller because
/// the catalogue lives in the binary, not in this crate; `config_dir` is
/// where the user's own screens are read from, `None` for none.
pub fn dump(fonts: Vec<FontListing>, config_dir: Option<&std::path::Path>) -> String {
    let mut groups = crate::presets::screen_groups();
    groups.extend(config_dir.map(crate::presets::user_screens).filter(|g| !g.screens.is_empty()));
    let dump = Dump {
        general: GeneralSettings::default(),
        screen: ScreenSettings::default(),
        chassis: ChassisSettings::default(),
        ssh: crate::schema::SshSettings::default(),
        critters: crate::schema::CritterSettings::default(),
        serial: crate::schema::SerialSettings::default(),
        bindings: crate::schema::BindingsSettings::default(),
        ssh_host_defaults: crate::schema::SshHost::default(),
        screen_presets: groups.iter().flat_map(|g| g.screens.clone()).collect(),
        screen_groups: groups
            .into_iter()
            .map(|group| ScreenGroupListing {
                name: group.name,
                screens: group.screens.into_iter().map(|s| s.name).collect(),
                descriptions: group.descriptions,
                files: group.files,
            })
            .collect(),
        chassis_kits: crate::presets::chassis_kits(),
        chassis_descriptions: CHASSIS_NAMES
            .iter()
            .map(|&chassis| {
                let name = serde_json::to_value(chassis).expect("a chassis serializes");
                (
                    name.as_str().expect("a chassis is a string").to_string(),
                    crate::presets::chassis_description(chassis),
                )
            })
            .collect(),
        drawn_chassis: CHASSIS_NAMES.iter().copied().filter(|name| name.drawn().is_some()).collect(),
        screen_font_chassis: vec![ChassisName::Sidebar],
        fonts,
        values: Values {
            rasterization: RASTERIZATIONS.to_vec(),
            name: CHASSIS_NAMES.to_vec(),
            channel_indicator: CHANNEL_INDICATORS.to_vec(),
            channel_display: CHANNEL_DISPLAYS.to_vec(),
            selection_model: SELECTION_MODELS.to_vec(),
            timing: CRITTER_TIMINGS.to_vec(),
        },
    };
    toml_edit::ser::to_string_pretty(&dump).expect("settings dump serializes")
}

/// A `[[fonts]]` table and nothing else.
///
/// The catalogue half of the dump asked for on its own, because the two
/// halves cost different things: the defaults, screens, kits and value lists are
/// this crate's own constants, while the machine's monospace families are a
/// walk of the platform's font directories. A tool that wants the second
/// half says so, and a tool that wants the settings does not pay for it.
#[derive(Serialize)]
struct FontsOnly {
    fonts: Vec<FontListing>,
}

pub fn dump_fonts_only(fonts: Vec<FontListing>) -> String {
    toml_edit::ser::to_string_pretty(&FontsOnly { fonts }).expect("font dump serializes")
}

// Every variant of each enum-shaped key, in declared order. The exhaustive
// matches in `all_variants_are_listed` are what keep these lists honest: a
// new variant fails to compile there until it is added here.
const RASTERIZATIONS: [Rasterization; 5] = [
    Rasterization::NoRasterization,
    Rasterization::ScanlineRasterization,
    Rasterization::PixelRasterization,
    Rasterization::SubpixelRasterization,
    Rasterization::ModernRasterization,
];
const CHASSIS_NAMES: [ChassisName; 7] = [
    ChassisName::Annunciator,
    ChassisName::SlideRule,
    ChassisName::Switchboard,
    ChassisName::Multisync,
    ChassisName::Trinitron,
    ChassisName::Ceefax,
    ChassisName::Sidebar,
];
const CHANNEL_INDICATORS: [ChannelIndicator; 3] = [
    ChannelIndicator::Glow,
    ChannelIndicator::Pointer,
    ChannelIndicator::Switch,
];
const CHANNEL_DISPLAYS: [ChannelDisplay; 2] = [ChannelDisplay::Led, ChannelDisplay::Tape];
const SELECTION_MODELS: [SelectionModel; 2] = [SelectionModel::Konsole, SelectionModel::Rio];
const CRITTER_TIMINGS: [CritterTiming; 2] = [CritterTiming::Clock, CritterTiming::Random];

#[cfg(test)]
mod tests {
    use super::*;

    /// Compile-time drift guard for the `[values]` lists: adding an enum
    /// variant breaks one of these matches until the list above grows too.
    #[allow(dead_code)]
    fn all_variants_are_listed(
        r: Rasterization,
        s: ChassisName,
        i: ChannelIndicator,
        d: ChannelDisplay,
        m: SelectionModel,
        t: CritterTiming,
    ) {
        match r {
            Rasterization::NoRasterization
            | Rasterization::ScanlineRasterization
            | Rasterization::PixelRasterization
            | Rasterization::SubpixelRasterization
            | Rasterization::ModernRasterization => {}
        }
        match s {
            ChassisName::Annunciator
            | ChassisName::SlideRule
            | ChassisName::Switchboard
            | ChassisName::Multisync
            | ChassisName::Trinitron
            | ChassisName::Ceefax
            | ChassisName::Sidebar => {}
        }
        match i {
            ChannelIndicator::Glow | ChannelIndicator::Pointer | ChannelIndicator::Switch => {}
        }
        match d {
            ChannelDisplay::Led | ChannelDisplay::Tape => {}
        }
        match m {
            SelectionModel::Konsole | SelectionModel::Rio => {}
        }
        match t {
            CritterTiming::Clock | CritterTiming::Random => {}
        }
    }

    #[test]
    fn dump_parses_back_and_carries_the_screens_and_the_kits() {
        let text = dump(vec![FontListing {
            name: "TERMINESS_SCALED".into(),
            text: "Terminess".into(),
            pixel_size: 12,
            low_resolution: true,
            pixel_sizes: vec![12, 14],
        }], None);
        let doc: toml_edit::DocumentMut = text.parse().expect("dump is valid TOML");

        let screens = doc["screen_presets"].as_array_of_tables().unwrap();
        assert_eq!(screens.len(), crate::presets::screen_presets().len());
        // Fully resolved: a screen's row carries every screen key, not just
        // the diff presets.rs states it as.
        let deep_blue = screens
            .iter()
            .find(|t| t["name"].as_str() == Some("Deep Blue"))
            .expect("Deep Blue is a built-in screen");
        assert!(deep_blue.contains_key("brightness"));
        assert!(deep_blue.contains_key("font_name"));

        // Every built-in screen is offered under exactly one heading, with
        // one description and one file name each.
        let groups = doc["screen_groups"].as_array_of_tables().unwrap();
        for g in groups.iter() {
            let count = |key: &str| g[key].as_array().unwrap().len();
            assert_eq!(count("descriptions"), count("screens"));
            assert_eq!(count("files"), count("screens"));
        }
        let mut offered: Vec<&str> = groups
            .iter()
            .flat_map(|g| g["screens"].as_array().unwrap().iter())
            .map(|s| s.as_str().unwrap())
            .collect();
        assert_eq!(
            groups
                .iter()
                .map(|g| g["name"].as_str().unwrap())
                .collect::<Vec<_>>(),
            crate::presets::screen_groups()
                .iter()
                .map(|g| g.name.as_str())
                .collect::<Vec<_>>()
        );
        let shipped = crate::presets::default_screen().name;
        assert_eq!(offered[0], shipped);
        offered.sort_unstable();
        let mut built_in: Vec<String> = screens
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_string())
            .collect();
        built_in.sort_unstable();
        assert_eq!(offered, built_in);

        let kits = doc["chassis_kits"].as_array_of_tables().unwrap();
        assert_eq!(kits.len(), crate::presets::chassis_kits().len());

        // A description for each chassis, under its stored name.
        let described = doc["chassis_descriptions"].as_table().unwrap();
        let mut names: Vec<&str> = described.iter().map(|(name, _)| name).collect();
        names.sort_unstable();
        assert_eq!(names, ["annunciator", "ceefax", "multisync", "sidebar", "slide-rule", "switchboard", "trinitron"]);
        assert!(described.iter().all(|(_, d)| !d.as_str().unwrap().is_empty()));
        let drawn: Vec<&str> = doc["drawn_chassis"]
            .as_array()
            .unwrap()
            .iter()
            .map(|name| name.as_str().unwrap())
            .collect();
        assert_eq!(drawn, ["annunciator", "slide-rule", "switchboard"]);
        assert_eq!(doc["screen_font_chassis"].as_array().unwrap().len(), 1);
        assert_eq!(doc["screen_font_chassis"][0].as_str(), Some("sidebar"));

        assert_eq!(doc["screen"]["name"].as_str(), Some(shipped.as_str()));
        assert_eq!(
            doc["fonts"].as_array_of_tables().unwrap().iter().next().unwrap()["name"].as_str(),
            Some("TERMINESS_SCALED")
        );
        let rasterizations = doc["values"]["rasterization"].as_array().unwrap();
        assert_eq!(rasterizations.len(), RASTERIZATIONS.len());
        assert_eq!(
            rasterizations.iter().next().unwrap().as_str(),
            Some("no_rasterization")
        );
        assert_eq!(
            doc["values"]["name"]
                .as_array()
                .unwrap()
                .iter()
                .nth(1)
                .unwrap()
                .as_str(),
            Some("slide-rule")
        );
    }

    #[test]
    fn the_font_dump_is_the_catalogue_and_nothing_else() {
        let text = dump_fonts_only(vec![FontListing {
            name: "DejaVu Sans Mono".into(),
            text: "DejaVu Sans Mono".into(),
            pixel_size: 32,
            low_resolution: false,
            pixel_sizes: Vec::new(),
        }]);
        let doc: toml_edit::DocumentMut = text.parse().expect("dump is valid TOML");
        let fonts = doc["fonts"].as_array_of_tables().unwrap();
        assert_eq!(fonts.len(), 1);
        assert_eq!(
            fonts.iter().next().unwrap()["text"].as_str(),
            Some("DejaVu Sans Mono")
        );
        // Nothing of the settings dump rides along: this is the answer to a
        // different question, not that answer with a font list appended.
        assert!(!doc.contains_key("screen"));
        assert!(!doc.contains_key("screen_presets"));
        assert!(!doc.contains_key("values"));
    }

    /// The user's screens follow the built-in groups under their own
    /// heading, each file given by its full path less `.toml`, and are
    /// offered among the screens a name can pick.
    #[test]
    fn dump_lists_the_users_screens_last() {
        let dir = tempfile::tempdir().unwrap();
        let screens = dir.path().join(crate::presets::USER_SCREENS);
        std::fs::create_dir(&screens).unwrap();
        std::fs::write(
            screens.join("night.toml"),
            "[screen]\nname = \"Night\"\ndescription = \"Dark.\"\n",
        )
        .unwrap();
        let doc: toml_edit::DocumentMut = dump(Vec::new(), Some(dir.path())).parse().unwrap();
        let groups = doc["screen_groups"].as_array_of_tables().unwrap();
        let last = groups.iter().last().unwrap();
        assert_eq!(last["name"].as_str(), Some(crate::presets::USER_HEADING));
        assert_eq!(last["screens"].as_array().unwrap().get(0).unwrap().as_str(), Some("Night"));
        let file = screens.join("night").to_string_lossy().into_owned();
        assert_eq!(last["files"].as_array().unwrap().get(0).unwrap().as_str(), Some(file.as_str()));
        let presets = doc["screen_presets"].as_array_of_tables().unwrap();
        assert_eq!(presets.iter().last().unwrap()["name"].as_str(), Some("Night"));
        let empty = tempfile::tempdir().unwrap();
        assert_eq!(dump(Vec::new(), Some(empty.path())), dump(Vec::new(), None));
    }
}
