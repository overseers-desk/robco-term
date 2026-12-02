//! The settings dump: everything an external settings tool needs that the
//! config file itself does not carry.
//!
//! The config file is a diff against defaults (`docs/config-format.md`), so
//! a tool showing effective values needs the defaults, the shipped profiles
//! `[profile] name` selects among, the cabinet kits, and the value lists for
//! the enum-shaped keys. All of that lives in this crate (and, for the font catalogue, in
//! the running binary), so `robco-term --dump-settings` prints it: the
//! settings window reads this at open and states none of it itself.
//!
//! The output is TOML: `[profile]` / `[general]` / `[screen]` / `[chassis]` /
//! `[ssh]` / `[critters]` / `[serial]` hold the fully-resolved defaults,
//! `[ssh_host_defaults]`
//! what a fresh `[[ssh.host]]` row holds (row defaults, not a config table
//! of its own),
//! `[[profile_screens]]` and `[[profile_chassis]]` the shipped profiles'
//! two tables, each row its profile's `name` beside that table's keys, and
//! `[[cabinet_kits]]` the kit each shell comes with, every field resolved (a
//! consumer never redoes the diff-against-default resolution `presets.rs`
//! states them in), `[[fonts]]` the bundled font catalogue, and `[values]`
//! the admissible strings for each enum key. A profile is spelled as two
//! flat rows rather than one row with two sub-tables because the settings
//! window's TOML reader reads an array of tables as flat rows.
//!
//! What the machine has installed is [`dump_fonts_only`], a `[[fonts]]`
//! document of its own, because that answer costs a walk of the platform's
//! font directories and this one does not: a tool asks for it when the user
//! is choosing a system font and not on every refresh.

use serde::Serialize;

use crate::schema::{
    ChannelDisplay, ChannelIndicator, ChassisSettings, GeneralSettings, Rasterization,
    ScreenSettings, SelectionModel, Shell, CritterTiming,
};

/// One font catalogue entry: the key settings persist, the label a menu
/// shows for it, and the native size and class the size readout needs.
#[derive(Debug, Clone, Serialize)]
pub struct FontListing {
    pub name: String,
    pub text: String,
    pub pixel_size: u32,
    pub low_resolution: bool,
}

#[derive(Serialize)]
struct Values {
    rasterization: Vec<Rasterization>,
    shell: Vec<Shell>,
    channel_indicator: Vec<ChannelIndicator>,
    channel_display: Vec<ChannelDisplay>,
    selection_model: Vec<SelectionModel>,
    timing: Vec<CritterTiming>,
}

/// One table of a shipped profile, under the profile's name.
#[derive(Serialize)]
struct Named<T> {
    name: &'static str,
    #[serde(flatten)]
    table: T,
}

#[derive(Serialize)]
struct Dump {
    profile: crate::schema::ProfileSettings,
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
    profile_screens: Vec<Named<ScreenSettings>>,
    profile_chassis: Vec<Named<ChassisSettings>>,
    cabinet_kits: Vec<ChassisSettings>,
    fonts: Vec<FontListing>,
    values: Values,
}

/// The whole dump as a TOML document. `fonts` comes from the caller because
/// the catalogue lives in the binary, not in this crate.
pub fn dump(fonts: Vec<FontListing>) -> String {
    let dump = Dump {
        profile: crate::schema::ProfileSettings::default(),
        general: GeneralSettings::default(),
        screen: ScreenSettings::default(),
        chassis: ChassisSettings::default(),
        ssh: crate::schema::SshSettings::default(),
        critters: crate::schema::CritterSettings::default(),
        serial: crate::schema::SerialSettings::default(),
        bindings: crate::schema::BindingsSettings::default(),
        ssh_host_defaults: crate::schema::SshHost::default(),
        profile_screens: crate::presets::shipped_profiles()
            .into_iter()
            .map(|(name, p)| Named {
                name,
                table: p.screen,
            })
            .collect(),
        profile_chassis: crate::presets::shipped_profiles()
            .into_iter()
            .map(|(name, p)| Named {
                name,
                table: p.chassis,
            })
            .collect(),
        cabinet_kits: crate::presets::cabinet_kits(),
        fonts,
        values: Values {
            rasterization: RASTERIZATIONS.to_vec(),
            shell: SHELLS.to_vec(),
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
/// halves cost different things: the defaults, shipped profiles and value lists are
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
const SHELLS: [Shell; 3] = [Shell::Annunciator, Shell::SlideRule, Shell::Switchboard];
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
        s: Shell,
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
            Shell::Annunciator | Shell::SlideRule | Shell::Switchboard => {}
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
    fn dump_parses_back_and_carries_the_profile_lists() {
        let text = dump(vec![FontListing {
            name: "TERMINESS_SCALED".into(),
            text: "Terminess".into(),
            pixel_size: 12,
            low_resolution: true,
        }]);
        let doc: toml_edit::DocumentMut = text.parse().expect("dump is valid TOML");

        // Fully resolved: a profile's rows carry every screen and chassis
        // key, not just the diff presets.rs states it as.
        for (rows, key) in [
            ("profile_screens", "brightness"),
            ("profile_chassis", "shell"),
        ] {
            let rows = doc[rows].as_array_of_tables().unwrap();
            assert_eq!(rows.len(), crate::presets::shipped_profiles().len());
            let deep_blue = rows
                .iter()
                .find(|t| t["name"].as_str() == Some("Deep Blue"))
                .expect("Deep Blue is a shipped profile");
            assert!(deep_blue.contains_key(key));
        }

        let kits = doc["cabinet_kits"].as_array_of_tables().unwrap();
        assert_eq!(kits.len(), crate::presets::cabinet_kits().len());

        assert_eq!(
            doc["profile"]["name"].as_str(),
            Some(crate::presets::DEFAULT_PROFILE)
        );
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
            doc["values"]["shell"]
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
        assert!(!doc.contains_key("profile_screens"));
        assert!(!doc.contains_key("values"));
    }
}
