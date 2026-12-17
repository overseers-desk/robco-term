//! The built-in screens and the chassis kits.
//!
//! A screen is everything behind the glass, a chassis is what it stands in,
//! and the two are chosen independently: any screen can sit in any chassis.
//! The config file's `[screen] name` picks the built-in screen its `[screen]`
//! table is a diff against, and `[chassis] shell` picks the kit its
//! `[chassis]` table is a diff against.
//!
//! A screen states only what it changes from the default screen
//! (`ScreenSettings::default()`): moving a value in the default moves it in
//! every screen that does not restate it, deliberately. A field a screen
//! means to pin regardless of the default must be stated in the screen.
//!
//! A chassis kit is everything one shell comes with: its channel indicator,
//! its channel display, its bezel and its bank face.

use crate::schema::{
    ChannelDisplay, ChannelIndicator, ChassisSettings, Rasterization, ScreenSettings, Shell,
};

/// The built-in screen called `name`, if there is one.
pub fn screen_preset(name: &str) -> Option<ScreenSettings> {
    screen_presets().into_iter().find(|p| p.name == name)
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
    pub name: &'static str,
    pub screens: Vec<ScreenSettings>,
}

/// The built-in screens, in list order. Index 0 is the default screen
/// itself, [`ScreenSettings::default`]; the rest follow in the order
/// [`screen_groups`] offers them.
pub fn screen_presets() -> Vec<ScreenSettings> {
    let default_name = ScreenSettings::default().name;
    let mut screens: Vec<ScreenSettings> = screen_groups()
        .into_iter()
        .flat_map(|group| group.screens)
        .collect();
    let at = screens
        .iter()
        .position(|s| s.name == default_name)
        .expect("the default screen is in a group");
    let default = screens.remove(at);
    screens.insert(0, default);
    screens
}

/// The built-in screens, grouped as the settings window offers them.
pub fn screen_groups() -> Vec<ScreenGroup> {
    vec![
        ScreenGroup {
            name: "Imagination",
            screens: vec![
                ScreenSettings::default(),
                ScreenSettings {
                    name: "RobCo Term".to_string(),
                    font_color: "#21e779".to_string(),
                    chroma_color: 0.0,
                    saturation_color: 0.0,
                    screen_curvature: 0.3,
                    bloom: 0.5,
                    font_name: "EXCELSIOR_SCALED".to_string(),
                    pixel_size: 16,
                    pixel_scale: 1,
                    line_spacing: 0.0,
                    screen_radius: 0.2,
                    frame_color: "#d4d4d4".to_string(),
                    frame_shininess: 0.1,
                    ..ScreenSettings::default()
                },
                ScreenSettings {
                    name: "Neon Cyan".to_string(),
                    background_color: "#001018".to_string(),
                    font_color: "#52f7ff".to_string(),
                    horizontal_sync: 0.0,
                    chroma_color: 1.0,
                    saturation_color: 0.6,
                    screen_curvature: 0.0,
                    burn_in: 0.1,
                    rasterization: Rasterization::ModernRasterization,
                    jitter: 0.1,
                    brightness: 0.6,
                    contrast: 0.9,
                    ambient_light: 0.1,
                    window_opacity: 0.8,
                    font_name: "IOSEVKA".to_string(),
                    margin: 0.1,
                    frame_size: 0.0,
                    screen_radius: 0.0,
                    frame_color: "#c3c3c3".to_string(),
                    frame_shininess: 0.2,
                    ..ScreenSettings::default()
                },
                ScreenSettings {
                    name: "Ghost Terminal".to_string(),
                    background_color: "#0b1014".to_string(),
                    font_color: "#a6b3c0".to_string(),
                    flickering: 0.0,
                    horizontal_sync: 0.0,
                    chroma_color: 0.0,
                    saturation_color: 0.0,
                    screen_curvature: 0.0,
                    glowing_line: 0.1,
                    burn_in: 0.2,
                    bloom: 0.3,
                    rasterization: Rasterization::ModernRasterization,
                    jitter: 0.0,
                    brightness: 0.6,
                    contrast: 0.5,
                    window_opacity: 0.7,
                    font_name: "JETBRAINS_MONO".to_string(),
                    margin: 0.1,
                    frame_size: 0.0,
                    screen_radius: 0.0,
                    frame_color: "#a7a7a7".to_string(),
                    frame_shininess: 0.2,
                    ..ScreenSettings::default()
                },
                ScreenSettings {
                    name: "Plasma".to_string(),
                    background_color: "#070014".to_string(),
                    font_color: "#ff9bd6".to_string(),
                    horizontal_sync: 0.0,
                    chroma_color: 1.0,
                    saturation_color: 0.8,
                    screen_curvature: 0.0,
                    burn_in: 0.1,
                    bloom: 0.7,
                    rasterization: Rasterization::ModernRasterization,
                    jitter: 0.1,
                    rgb_shift: 0.1,
                    brightness: 0.6,
                    ambient_light: 0.1,
                    font_name: "FIRA_CODE".to_string(),
                    margin: 0.1,
                    frame_size: 0.0,
                    screen_radius: 0.0,
                    frame_color: "#d0d0d0".to_string(),
                    frame_shininess: 0.2,
                    ..ScreenSettings::default()
                },
            ],
        },
        ScreenGroup {
            name: "Plain",
            screens: vec![
                ScreenSettings {
                    name: "Plain Black".to_string(),
                    font_color: "#ffffff".to_string(),
                    flickering: 0.0,
                    horizontal_sync: 0.0,
                    static_noise: 0.0,
                    chroma_color: 1.0,
                    saturation_color: 0.0,
                    screen_curvature: 0.0,
                    glowing_line: 0.1,
                    burn_in: 0.05,
                    bloom: 0.5,
                    rasterization: Rasterization::ModernRasterization,
                    jitter: 0.0,
                    ambient_light: 0.1,
                    font_name: "JETBRAINS_MONO".to_string(),
                    margin: 0.0,
                    frame_size: 0.0,
                    screen_radius: 0.0,
                    frame_color: "#c0c0c0".to_string(),
                    frame_shininess: 0.2,
                    ..ScreenSettings::default()
                },
                ScreenSettings {
                    name: "Plain White".to_string(),
                    background_color: "#ffffff".to_string(),
                    font_color: "#1a1a1a".to_string(),
                    flickering: 0.0,
                    horizontal_sync: 0.0,
                    static_noise: 0.0,
                    chroma_color: 1.0,
                    saturation_color: 0.0,
                    screen_curvature: 0.0,
                    glowing_line: 0.0,
                    burn_in: 0.0,
                    bloom: 0.0,
                    rasterization: Rasterization::ModernRasterization,
                    jitter: 0.0,
                    contrast: 1.0,
                    ambient_light: 0.0,
                    font_name: "JETBRAINS_MONO".to_string(),
                    margin: 0.0,
                    frame_size: 0.0,
                    screen_radius: 0.0,
                    frame_color: "#c0c0c0".to_string(),
                    frame_shininess: 0.2,
                    ..ScreenSettings::default()
                },
                ScreenSettings {
                    name: "E-Ink".to_string(),
                    background_color: "#f2f2ec".to_string(),
                    font_color: "#101010".to_string(),
                    flickering: 0.0,
                    horizontal_sync: 0.0,
                    static_noise: 0.0,
                    chroma_color: 0.0,
                    saturation_color: 0.0,
                    screen_curvature: 0.0,
                    glowing_line: 0.0,
                    burn_in: 0.6,
                    bloom: 0.0,
                    rasterization: Rasterization::ModernRasterization,
                    jitter: 0.0,
                    brightness: 1.0,
                    contrast: 0.5,
                    ambient_light: 0.6,
                    font_name: "HACK".to_string(),
                    margin: 0.1,
                    frame_size: 0.0,
                    screen_radius: 0.0,
                    frame_color: "#cdcdcd".to_string(),
                    frame_shininess: 0.2,
                    ..ScreenSettings::default()
                },
            ],
        },
        ScreenGroup {
            name: "Reborn",
            screens: vec![
                ScreenSettings {
                    name: "IBM 3278 Reborn".to_string(),
                    font_color: "#3cff7a".to_string(),
                    flickering: 0.0,
                    horizontal_sync: 0.0,
                    static_noise: 0.0,
                    chroma_color: 0.0,
                    saturation_color: 0.0,
                    screen_curvature: 0.0,
                    glowing_line: 0.0,
                    burn_in: 0.5,
                    bloom: 0.2,
                    rasterization: Rasterization::ModernRasterization,
                    jitter: 0.0,
                    ambient_light: 0.2,
                    font_name: "IBM_3278".to_string(),
                    margin: 0.1,
                    frame_size: 0.0,
                    screen_radius: 0.0,
                    frame_color: "#ffffff".to_string(),
                    frame_shininess: 0.2,
                    ..ScreenSettings::default()
                },
            ],
        },
        ScreenGroup {
            name: "Retro emulation",
            screens: vec![
                ScreenSettings {
                    name: "Commodore 64".to_string(),
                    background_color: "#3b3b8f".to_string(),
                    font_color: "#a9a7ff".to_string(),
                    horizontal_sync: 0.0,
                    chroma_color: 0.0,
                    saturation_color: 0.0,
                    screen_curvature: 0.5,
                    glowing_line: 0.1,
                    burn_in: 0.1,
                    bloom: 0.4,
                    rasterization: Rasterization::ScanlineRasterization,
                    jitter: 0.0,
                    brightness: 0.6,
                    contrast: 0.7,
                    ambient_light: 0.4,
                    font_name: "COMMODORE_64_SCALED".to_string(),
                    frame_size: 0.5,
                    frame_color: "#999999".to_string(),
                    frame_shininess: 0.0,
                    ..ScreenSettings::default()
                },
                ScreenSettings {
                    name: "Commodore PET".to_string(),
                    font_color: "#ffffff".to_string(),
                    flickering: 0.2,
                    horizontal_sync: 0.2,
                    static_noise: 0.2,
                    chroma_color: 0.0,
                    saturation_color: 0.0,
                    screen_curvature: 0.7,
                    glowing_line: 0.3,
                    burn_in: 0.4,
                    bloom: 0.4,
                    rasterization: Rasterization::ScanlineRasterization,
                    jitter: 0.15,
                    ambient_light: 0.0,
                    font_name: "COMMODORE_PET_SCALED".to_string(),
                    font_width: 1.25,
                    margin: 0.2,
                    frame_size: 0.5,
                    screen_radius: 0.3,
                    frame_color: "#000000".to_string(),
                    frame_shininess: 0.6,
                    ..ScreenSettings::default()
                },
                ScreenSettings {
                    name: "Apple ][".to_string(),
                    background_color: "#001100".to_string(),
                    font_color: "#4dff6b".to_string(),
                    flickering: 0.2,
                    horizontal_sync: 0.2,
                    static_noise: 0.2,
                    chroma_color: 0.0,
                    saturation_color: 0.0,
                    screen_curvature: 0.5,
                    glowing_line: 0.3,
                    bloom: 0.3,
                    rasterization: Rasterization::ScanlineRasterization,
                    ambient_light: 1.0,
                    font_name: "APPLE_II_SCALED".to_string(),
                    font_width: 1.25,
                    margin: 0.0,
                    frame_size: 0.2,
                    screen_radius: 0.3,
                    frame_color: "#ffffff".to_string(),
                    frame_shininess: 0.8,
                    ..ScreenSettings::default()
                },
                ScreenSettings {
                    name: "Atari 400".to_string(),
                    background_color: "#0f1f5a".to_string(),
                    font_color: "#8ed6ff".to_string(),
                    horizontal_sync: 0.0,
                    chroma_color: 0.0,
                    saturation_color: 0.0,
                    screen_curvature: 0.4,
                    glowing_line: 0.1,
                    burn_in: 0.2,
                    bloom: 0.1,
                    rasterization: Rasterization::ScanlineRasterization,
                    jitter: 0.0,
                    brightness: 0.6,
                    contrast: 0.9,
                    ambient_light: 0.1,
                    font_name: "ATARI_400_SCALED".to_string(),
                    margin: 0.2,
                    frame_size: 0.4,
                    screen_radius: 0.2,
                    frame_color: "#cccccc".to_string(),
                    ..ScreenSettings::default()
                },
                ScreenSettings {
                    name: "IBM VGA 8x16".to_string(),
                    font_color: "#c0c0c0".to_string(),
                    horizontal_sync: 0.0,
                    static_noise: 0.0,
                    chroma_color: 0.5,
                    saturation_color: 0.0,
                    screen_curvature: 0.3,
                    glowing_line: 0.1,
                    burn_in: 0.1,
                    bloom: 0.2,
                    rasterization: Rasterization::ScanlineRasterization,
                    jitter: 0.0,
                    rgb_shift: 0.1,
                    brightness: 0.6,
                    contrast: 1.0,
                    ambient_light: 0.2,
                    font_name: "IBM_VGA_8x16".to_string(),
                    margin: 0.2,
                    frame_color: "#ffffff".to_string(),
                    ..ScreenSettings::default()
                },
                ScreenSettings {
                    name: "Deep Blue".to_string(),
                    font_color: "#7fb4ff".to_string(),
                    chroma_color: 1.0,
                    screen_curvature: 0.4,
                    ambient_light: 0.0,
                    font_name: "BIGBLUE_TERMINAL_SCALED".to_string(),
                    frame_color: "#ffffff".to_string(),
                    frame_shininess: 0.9,
                    ..ScreenSettings::default()
                },
                // The OpenBoot console of a SPARCstation: black type on white, which
                // is what Sun's own frame-buffer FCode loads into the overlay colour
                // registers (white background, black foreground), in Gallant 12x22
                // at 1152x900 on a nearly flat Trinitron. Nothing moves: no
                // flicker, no noise, no jitter, and no scanlines at that resolution.
                ScreenSettings {
                    name: "Sun SPARCstation".to_string(),
                    background_color: "#ffffff".to_string(),
                    font_color: "#000000".to_string(),
                    flickering: 0.0,
                    horizontal_sync: 0.0,
                    static_noise: 0.0,
                    chroma_color: 0.0,
                    saturation_color: 0.0,
                    screen_curvature: 0.1,
                    glowing_line: 0.0,
                    burn_in: 0.0,
                    bloom: 0.1,
                    jitter: 0.0,
                    contrast: 1.0,
                    ambient_light: 0.1,
                    font_name: "GALLANT_SCALED".to_string(),
                    pixel_scale: 1,
                    line_spacing: 0.0,
                    margin: 0.1,
                    frame_color: "#cfcbc0".to_string(),
                    frame_shininess: 0.2,
                    ..ScreenSettings::default()
                },
            ],
        },
    ]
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

    #[test]
    fn every_built_in_screen_sits_in_one_group_once() {
        let mut names: Vec<String> = screen_groups()
            .into_iter()
            .flat_map(|g| g.screens)
            .map(|s| s.name)
            .collect();
        assert_eq!(names.len(), screen_presets().len());
        names.sort();
        names.dedup();
        assert_eq!(names.len(), screen_presets().len(), "a screen is listed twice");
        let groups: Vec<&str> = screen_groups().iter().map(|g| g.name).collect();
        assert_eq!(groups, ["Imagination", "Plain", "Reborn", "Retro emulation"]);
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
