//! The shipped profiles and the cabinet kits they are built from.
//!
//! A profile is a screen in a cabinet ([`crate::Profile`]). The shipped
//! ones are the built-in screens below, each in the Annunciator cabinet;
//! [`shipped_profiles`] is where that pairing is made, and the only place.
//! The config file's `[profile] name` picks one of them as the base its
//! `[screen]` and `[chassis]` tables are a diff against.
//!
//! A screen states only what it changes from the default screen
//! (`ScreenSettings::default()`): moving a value in the default moves it in
//! every screen that does not restate it, deliberately. A field a screen
//! means to pin regardless of the default must be stated in the screen.
//!
//! A cabinet kit is everything one shell comes with: its channel indicator,
//! its channel display, its bezel and its bank face. Choosing a shell in the
//! settings window brings its kit.

use crate::schema::{
    ChannelDisplay, ChannelIndicator, ChassisSettings, Rasterization, ScreenSettings, Shell,
};
use crate::Profile;

/// The name of the profile a file with no `[profile] name` stands on.
pub const DEFAULT_PROFILE: &str = "Default Amber";

/// The shipped profiles, in list order, each under the name the file and
/// `--profile` choose it by. Every one stands in the Annunciator cabinet.
pub fn shipped_profiles() -> Vec<(&'static str, Profile)> {
    let cabinet = cabinet_kit(Shell::Annunciator);
    screens()
        .into_iter()
        .map(|(name, screen)| {
            (
                name,
                Profile {
                    screen,
                    chassis: cabinet.clone(),
                },
            )
        })
        .collect()
}

/// The shipped profile called `name`, if there is one.
pub fn shipped_profile(name: &str) -> Option<Profile> {
    shipped_profiles()
        .into_iter()
        .find(|(n, _)| *n == name)
        .map(|(_, profile)| profile)
}

/// The kit `shell` comes with.
pub fn cabinet_kit(shell: Shell) -> ChassisSettings {
    cabinet_kits()
        .into_iter()
        .find(|kit| kit.shell == shell)
        .expect("cabinet_kits() carries one kit per shell")
}

/// The built-in screens, in list order. Index 0 is the default screen
/// itself, [`ScreenSettings::default`].
fn screens() -> Vec<(&'static str, ScreenSettings)> {
    vec![
        (DEFAULT_PROFILE, ScreenSettings::default()),
        (
            "Monochrome Green",
            ScreenSettings {
                font_color: "#0ccc68".to_string(),
                chroma_color: 0.0,
                saturation_color: 0.0,
                screen_curvature: 0.3,
                bloom: 0.5,
                font_name: "DEPARTURE_MONO_SCALED".to_string(),
                screen_radius: 0.2,
                frame_color: "#d4d4d4".to_string(),
                frame_shininess: 0.1,
                ..ScreenSettings::default()
            },
        ),
        (
            "Deep Blue",
            ScreenSettings {
                font_color: "#7fb4ff".to_string(),
                chroma_color: 1.0,
                screen_curvature: 0.4,
                ambient_light: 0.0,
                font_name: "BIGBLUE_TERMINAL_SCALED".to_string(),
                frame_color: "#ffffff".to_string(),
                frame_shininess: 0.9,
                ..ScreenSettings::default()
            },
        ),
        (
            "Commodore 64",
            ScreenSettings {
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
        ),
        (
            "Commodore PET",
            ScreenSettings {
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
        ),
        (
            "Apple ][",
            ScreenSettings {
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
        ),
        (
            "Atari 400",
            ScreenSettings {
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
        ),
        (
            "IBM VGA 8x16",
            ScreenSettings {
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
        ),
        (
            "IBM 3278 Reborn",
            ScreenSettings {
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
        ),
        (
            "Neon Cyan",
            ScreenSettings {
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
        ),
        (
            "Ghost Terminal",
            ScreenSettings {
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
        ),
        (
            "Plasma",
            ScreenSettings {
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
        ),
        (
            "Boring",
            ScreenSettings {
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
        ),
        (
            "E-Ink",
            ScreenSettings {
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
        ),
    ]
}

/// One kit per shell, Annunciator first.
pub fn cabinet_kits() -> Vec<ChassisSettings> {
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
