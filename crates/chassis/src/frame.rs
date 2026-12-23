//! The bank frame: the bezel the screen well is set into, and the chassis metal
//! that continues it leftwards under the bank.
//!
//! Both the bezel and the chassis metal are shaded surfaces over the metals
//! so this module turns a window layout and a profile into the named
//! parameters `shaders/metal/frame_metal.slang` and
//! `shaders/wgsl/chassis_metal.wgsl` take, and whoever owns the device mounts
//! the pass. The two live in different languages because they sit on
//! different sides of the chain: the bezel is inside the curvature and the
//! casting is drawn after it.
//!
//! Two things about the frame are easy to get backwards.
//!
//! **The chassis frame ignores the profile's frame colour.** The bare screen
//! bezel (the one a screen wears when no chassis stands around it) tints
//! itself from the profile's frame colour. The chassis frames do not: their
//! bezel, ridge and chassis colours are the chassis's own casting, because a
//! chassis is one poured piece and its metal is not a per-profile tint. What
//! the profile still moves is the *light* on it: ambient light, shininess,
//! frame size, radius and curvature all come from the settings, as the
//! uniforms `crt::params` pushes for either frame body.
//!
//! **The frame is not chrome over the glass; it is drawn under the curvature.**
//! The frame renders into a texture the dynamic pass samples, feeding the
//! frame-source slot, and the frame shader distorts its own coordinates by
//! the same `distortCoordinates` the glass uses (`frame_metal.frag`, and the
//! `robco-shader-oracle` crate's `distort_coordinates` here). That is how the bezel hugs a
//! curved tube instead of standing square around it. The rule that chassis
//! chrome composites over the glass rather than through the chain is about
//! the *bank column*, which is flat and square and to the left of
//! everything; the bezel is the one piece of chassis that belongs in the
//! frame-source slot. Wiring it there in place of `terminal_frame` when a
//! chassis is drawn is the presentation layer's business, and the two are
//! drop-in alternatives for the same slot.

use crate::layout::WindowLayout;
use crate::metrics::{Rgb, ChassisMetrics};
use crate::params::{ChassisMetalParams, MetalParams};
use config::Config;
use term::distortion::{self, DistortionParams};

/// One named uniform, the same shape `crt::params::Param` uses.
pub type Param = (&'static str, f32);

/// A chassis's bezel: everything fixed about it that is not read from the
/// settings or from the chassis's own metrics.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameStyle {
    /// The plate's own face colour.
    pub bezel_color: Rgb,
    /// The worn bright edge along the moulding.
    pub ridge_color: Rgb,
    /// Bezel plate edge insets in px: left, top, right, bottom.
    pub bezel_margins: [f32; 4],
    pub outer_radius: f32,
    pub well_depth: f32,
    pub well_floor: f32,
    pub ridge_gain: f32,
    pub trough_gain: f32,
    pub grain_amount: f32,
    pub mottle_amount: f32,
    pub scratch_amount: f32,
    pub vignette_strength: f32,
    pub fill_gain: f32,
    /// The face-band law: a plate lit only in a band along its own moulding,
    /// with the rim light standing on the well's wall around the opening.
    /// Zeros switch it off, which is how the annunciator declares it: every
    /// uniform the shader names gets a value, so the block is written whole.
    pub face_band_px: f32,
    pub rim_dist_px: f32,
    pub rim_gain: f32,
}

impl FrameStyle {
    /// How much of the plate, in px in from its edge, has to stay in sight
    /// for its moulding to be drawn whole: the reach of the lines
    /// `frame_metal.slang` strikes there. A standing rim is 3 px either side
    /// of `rim_dist_px`. Without one, the ridge runs to 4.4 px in from the
    /// plate's edge and the lip to 4.5 px out from the glass. A test reads
    /// these numbers off the shader's source, so a change to either side
    /// fails there rather than letting the glass creep over the moulding.
    fn moulding_px(&self) -> f32 {
        if self.rim_gain > 0.001 {
            self.rim_dist_px + 3.0
        } else {
            4.4 + 4.5
        }
    }
}

/// The chassis metal under the bank. The casting's light and colour are the
/// chassis's, shared with the frame; only the surface amounts are the
/// chassis's own.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChassisStyle {
    pub grain_amount: f32,
    pub mottle_amount: f32,
    pub scratch_amount: f32,
    pub vignette_strength: f32,
}

/// The three chassis' bezels and chassis surfaces.
pub mod styles {
    use super::{ChassisStyle, FrameStyle};
    use crate::metrics::Rgb;

    /// A slim bezel in aged gunmetal, low-key room light from high and
    /// slightly left, meeting the bank flush on its left edge.
    pub fn annunciator_frame() -> FrameStyle {
        FrameStyle {
            bezel_color: Rgb::from_hex_literal("#26211c"),
            ridge_color: Rgb::from_hex_literal("#6e5c48"),
            bezel_margins: [0.0, 12.0, 10.0, 9.0],
            outer_radius: 60.0,
            well_depth: 9.0,
            well_floor: 0.4,
            ridge_gain: 0.7,
            trough_gain: 0.35,
            grain_amount: 0.16,
            mottle_amount: 0.5,
            scratch_amount: 0.15,
            vignette_strength: 0.42,
            fill_gain: 0.95,
            // The face-band law, switched off for this chassis.
            face_band_px: 0.0,
            rim_dist_px: 0.0,
            rim_gain: 0.0,
        }
    }

    pub fn annunciator_chassis() -> ChassisStyle {
        ChassisStyle {
            grain_amount: 0.16,
            mottle_amount: 0.4,
            scratch_amount: 0.08,
            vignette_strength: 0.42,
        }
    }

    /// A deep barrel-mouthed bezel in aged dark bronze, a bright ridge along
    /// the outer moulding, a 45px well dropping to the glass.
    pub fn slide_rule_frame() -> FrameStyle {
        FrameStyle {
            bezel_color: Rgb::from_hex_literal("#2e2820"),
            ridge_color: Rgb::from_hex_literal("#8c8068"),
            bezel_margins: [6.0, 10.0, 14.0, 12.0],
            outer_radius: 45.0,
            well_depth: 45.0,
            well_floor: 0.16,
            ridge_gain: 0.45,
            trough_gain: 0.0,
            grain_amount: 0.35,
            mottle_amount: 1.0,
            scratch_amount: 0.55,
            vignette_strength: 0.35,
            fill_gain: 0.35,
            face_band_px: 12.0,
            rim_dist_px: 14.0,
            rim_gain: 1.6,
        }
    }

    pub fn slide_rule_chassis() -> ChassisStyle {
        ChassisStyle {
            grain_amount: 0.4,
            mottle_amount: 1.35,
            scratch_amount: 0.7,
            vignette_strength: 0.3,
        }
    }

    /// A slim band of the chassis's own near-neutral gunmetal, dropping
    /// through a shallow dark well to a big round-cornered glass.
    pub fn switchboard_frame() -> FrameStyle {
        FrameStyle {
            bezel_color: Rgb::from_hex_literal("#20242b"),
            ridge_color: Rgb::from_hex_literal("#737a83"),
            bezel_margins: [0.0, 6.0, 10.0, 10.0],
            outer_radius: 26.0,
            well_depth: 30.0,
            well_floor: 0.18,
            ridge_gain: 0.4,
            trough_gain: 0.0,
            grain_amount: 0.35,
            mottle_amount: 0.8,
            scratch_amount: 0.45,
            vignette_strength: 0.4,
            fill_gain: 0.35,
            face_band_px: 10.0,
            rim_dist_px: 12.0,
            rim_gain: 1.3,
        }
    }

    pub fn switchboard_chassis() -> ChassisStyle {
        ChassisStyle {
            grain_amount: 0.45,
            mottle_amount: 0.7,
            scratch_amount: 0.45,
            vignette_strength: 0.22,
        }
    }
}

/// The `frameSize` the glass, its frame, the pointer and the grid all take
/// for a well of this size in logical pixels: how far the frame stands over
/// the well's edge on each side, as a fraction of the glass's own width. The
/// well is then `1 + 2 * frameSize` times as wide as the glass, and the frame
/// covers `frameSize / (1 + 2 * frameSize)` of the well on each side.
///
/// It is the frame-size setting times 0.05, times the screen scale, and in a
/// chassis never less than it takes to keep the glass inside the moulding.
/// The plate is cast in pixels while the setting is a fraction of the well,
/// and curvature draws the glass in further, so a setting that suits a
/// curved screen would lay a flat one over the plate's edge.
pub fn frame_size(cfg: &Config, well_width: f64, well_height: f64) -> f64 {
    let (w, h) = (well_width.max(1.0), well_height.max(1.0));
    let normalized = distortion::normalized_screen_scale(w, h);
    let asked = cfg.raw_frame_size() * 0.05 * normalized;
    let Some(kind) = cfg.chassis.name.drawn() else {
        return asked;
    };

    let line = moulding_line(&crate::frame_style(kind), w, h);
    let radius = cfg.screen_radius_px();
    let clears = |frame_size: f64| {
        let warp = DistortionParams {
            width: w,
            height: h,
            frame_size,
            screen_curvature: cfg.screen.screen_curvature,
            screen_curvature_size: distortion::SCREEN_CURVATURE_SIZE,
            normalized_screen_scale: normalized,
            grid_left: 0.0,
            grid_top: 0.0,
            total_width: w,
            total_height: h,
        };
        line.iter().all(|&(x, y)| {
            let p = distortion::glass_point(x, y, &warp);
            outside_rounded_rect(p.x, p.y, w, h, radius)
        })
    };
    if clears(asked) {
        return asked;
    }
    // Bisected, the warp having no closed inverse. The ceiling leaves the
    // glass two thirds of the well, for a window too small to hold both.
    let (mut short, mut enough) = (asked, asked.max(0.25));
    for _ in 0..24 {
        let mid = 0.5 * (short + enough);
        if clears(mid) {
            enough = mid;
        } else {
            short = mid;
        }
    }
    enough
}

/// Points along the moulding's inner line, in logical px of the well: the
/// middle of each side, where a curved glass comes nearest, and the corner
/// arcs, where a flat one does.
fn moulding_line(style: &FrameStyle, w: f64, h: f64) -> Vec<(f64, f64)> {
    let moulding = style.moulding_px();
    let [left, top, right, bottom] = style.bezel_margins.map(|m| f64::from(m + moulding));
    let (right, bottom) = (w - right, h - bottom);
    let radius = f64::from((style.outer_radius - moulding).max(0.0));

    let (mid_x, mid_y) = (0.5 * (left + right), 0.5 * (top + bottom));
    let mut line = vec![(mid_x, top), (mid_x, bottom), (left, mid_y), (right, mid_y)];
    for step in 0..=6 {
        let (sin, cos) = (f64::from(step) * std::f64::consts::FRAC_PI_2 / 6.0).sin_cos();
        let (dx, dy) = (radius * (1.0 - cos), radius * (1.0 - sin));
        line.extend([
            (left + dx, top + dy),
            (right - dx, top + dy),
            (left + dx, bottom - dy),
            (right - dx, bottom - dy),
        ]);
    }
    line
}

/// Whether a point stands outside the `w` by `h` rectangle at the origin
/// with corners of `radius`.
fn outside_rounded_rect(x: f64, y: f64, w: f64, h: f64, radius: f64) -> bool {
    let dx = (x - 0.5 * w).abs() - (0.5 * w - radius);
    let dy = (y - 0.5 * h).abs() - (0.5 * h - radius);
    dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) >= radius
}

/// The chassis's half of the uniform set for `shaders/metal/frame_metal.slangp`:
/// every uniform the shader names but the five it shares by name with
/// `terminal_frame` (`screenCurvature`, `frameSize`, `screenRadius`,
/// `ambientLight`, `frameShininess`). Those are the settings' half, and
/// `crt::params` pushes them for whichever frame body holds the slot; this
/// set completes them when the body is the chassis's.
pub fn frame_params(style: &FrameStyle, chassis: &ChassisMetrics) -> Vec<Param> {
    let light = chassis.casting_light_dir;
    let chassis = chassis.casting_color;
    vec![
        ("lightDirX", light[0]),
        ("lightDirY", light[1]),
        ("bezelColorR", style.bezel_color.r),
        ("bezelColorG", style.bezel_color.g),
        ("bezelColorB", style.bezel_color.b),
        ("bezelColorA", 1.0),
        ("chassisColorR", chassis.r),
        ("chassisColorG", chassis.g),
        ("chassisColorB", chassis.b),
        ("chassisColorA", 1.0),
        ("ridgeColorR", style.ridge_color.r),
        ("ridgeColorG", style.ridge_color.g),
        ("ridgeColorB", style.ridge_color.b),
        ("ridgeColorA", 1.0),
        ("bezelMarginsX", style.bezel_margins[0]),
        ("bezelMarginsY", style.bezel_margins[1]),
        ("bezelMarginsZ", style.bezel_margins[2]),
        ("bezelMarginsW", style.bezel_margins[3]),
        ("outerRadius", style.outer_radius),
        ("wellDepth", style.well_depth),
        ("wellFloor", style.well_floor),
        ("ridgeGain", style.ridge_gain),
        ("grainAmount", style.grain_amount),
        ("mottleAmount", style.mottle_amount),
        ("scratchAmount", style.scratch_amount),
        ("vignetteStrength", style.vignette_strength),
        ("fillGain", style.fill_gain),
        ("troughGain", style.trough_gain),
        ("faceBandPx", style.face_band_px),
        ("rimDistPx", style.rim_dist_px),
        ("rimGain", style.rim_gain),
    ]
}

/// The parameter block for `shaders/wgsl/chassis_metal.wgsl`, which the host
/// completes with the well's logical size
/// ([`ChassisMetalParams::record`]) and writes into its own buffer.
///
/// The three field uniforms are what make the bank's metal and the bezel's one
/// casting rather than two: the chassis is drawn in the frame's coordinates,
/// scaled and offset into them, so grain, mottling and vignette run
/// continuously across the boundary.
pub fn chassis_params(
    style: &ChassisStyle,
    chassis: &ChassisMetrics,
    layout: &WindowLayout,
) -> ChassisMetalParams {
    let (_viewport, field_scale, field_offset) = layout.chassis_field();
    let light = chassis.casting_light_dir;
    let color = chassis.casting_color;
    ChassisMetalParams {
        field_scale,
        field_offset,
        light_dir: light,
        chassis_color: [color.r, color.g, color.b],
        metal: MetalParams {
            grain_amount: style.grain_amount,
            mottle_amount: style.mottle_amount,
            scratch_amount: style.scratch_amount,
        },
        vignette_strength: style.vignette_strength,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metrics::chassis;

    fn param(params: &[Param], name: &str) -> f32 {
        params
            .iter()
            .find(|(n, _)| *n == name)
            .unwrap_or_else(|| panic!("no uniform named {name}"))
            .1
    }

    #[test]
    fn the_frame_size_derives_from_the_stored_value() {
        let cfg = Config::default();
        // The stock chassis profile, as `robco-config` stores it.
        assert_eq!(cfg.chassis.frame_size, 0.3);
        // A well of exactly 1024x1024 normalises to 1.0, so the scale factor
        // drops out and the derivation stands alone: 0.3 * 0.05.
        assert_eq!(WindowLayout::new(1024.0, 1024.0, 0.0).normalized_screen_scale(), 1.0);
        assert!((frame_size(&cfg, 1024.0, 1024.0) - 0.015).abs() < 1e-6);
    }

    /// The rest of the line of `frame_metal.slang` that starts with `start`.
    fn shader_line(start: &str) -> &'static str {
        let src = crate::shaders::FRAME_METAL_SLANG;
        let at = src
            .find(start)
            .unwrap_or_else(|| panic!("frame_metal.slang no longer has {start:?}"));
        let rest = &src[at + start.len()..];
        &rest[..rest.find('\n').unwrap_or(rest.len())]
    }

    fn number(text: &str) -> f32 {
        let text = text.trim().trim_end_matches([';', ')']);
        text.parse()
            .unwrap_or_else(|_| panic!("frame_metal.slang has {text:?} where a number stood"))
    }

    #[test]
    fn the_moulding_reaches_as_far_as_the_shader_strikes_it() {
        // `bool standingRim = params.rimGain > 0.001;`
        let gate = number(shader_line("bool standingRim = params.rimGain > "));
        // `float rimW = standingRim ? 3.0 : 2.5;`, the half widths of the rim
        // and of the glass's lip.
        let (rim_w, lip_w) = shader_line("float rimW = standingRim ? ")
            .split_once(':')
            .expect("the rim's two widths");
        let (rim_w, lip_w) = (number(rim_w), number(lip_w));
        // `... : abs(distPixels - 2.0);`, where the lip stands out from the glass.
        let lip_at = number(shader_line("abs(-dOuter - params.rimDistPx) : abs(distPixels - "));
        // `float ridgeLine = 1.0 - smoothstep(0.5, 2.4, abs(dOuter + 2.0));`,
        // where the ridge stands in from the plate's edge and how far it runs.
        let ridge = shader_line("float ridgeLine = 1.0 - smoothstep(");
        let ridge_w = number(ridge.split(',').nth(1).expect("the ridge's reach"));
        let ridge_at = number(
            ridge
                .split_once("abs(dOuter + ")
                .expect("the ridge's place")
                .1
                .trim_end_matches([';', ')']),
        );

        let mut style = styles::slide_rule_frame();
        let rim = style.rim_dist_px + rim_w;
        let bare = ridge_at + ridge_w + lip_at + lip_w;
        style.rim_gain = gate * 2.0;
        assert!((style.moulding_px() - rim).abs() < 1e-5);
        style.rim_gain = gate;
        assert!((style.moulding_px() - bare).abs() < 1e-5);
    }

    #[test]
    fn the_setting_governs_until_the_glass_would_cover_the_moulding() {
        let setting = |cfg: &Config, w, h| {
            cfg.raw_frame_size() * 0.05 * distortion::normalized_screen_scale(w, h)
        };
        // The stock screen's curvature holds it clear at the setting's own
        // value, in the default window and on a widescreen desktop.
        let mut cfg = Config::default();
        for (w, h) in [(840.0, 768.0), (1736.0, 1040.0)] {
            assert_eq!(frame_size(&cfg, w, h), setting(&cfg, w, h));
        }
        // Flat, it opens just far enough to clear. The plate's top edge is
        // 12 px down and its moulding 8.9 px wide, so 20.9 px at the least,
        // and the corners ask for little more.
        cfg.screen.screen_curvature = 0.0;
        let flat = frame_size(&cfg, 1736.0, 1040.0);
        let top = flat / (1.0 + 2.0 * flat) * 1040.0;
        assert!((20.9..24.0).contains(&top), "the glass opens {top} px down");
        // A bare tube has no plate to clear.
        cfg.chassis.name = config::ChassisName::Multisync;
        assert_eq!(
            frame_size(&cfg, 1736.0, 1040.0),
            setting(&cfg, 1736.0, 1040.0)
        );
        // No size at all, which a window manager can hand a window.
        cfg.chassis.name = config::ChassisName::Annunciator;
        assert!(frame_size(&cfg, 0.0, 0.0).is_finite());
    }

    #[test]
    fn the_frame_size_follows_the_well_not_the_window() {
        let cfg = Config::default();
        // The same window, once bare and once with the stock 184px bank. The
        // bank narrows the well, which raises the screen scale, which is what
        // keeps the moulding the same visible thickness rather than the same
        // pixel count.
        let bare = WindowLayout::new(1024.0, 768.0, 0.0).crt;
        let banked = WindowLayout::new(1024.0, 768.0, 184.0).crt;
        assert!(
            frame_size(&cfg, banked.width, banked.height)
                > frame_size(&cfg, bare.width, bare.height)
        );
    }

    #[test]
    fn frame_params_carry_the_chassis_casting_not_the_profiles_colour() {
        let cfg = Config::default();
        let p = frame_params(&styles::annunciator_frame(), &chassis::annunciator());

        // #16130f, the chassis's own casting colour, by way of the frame's
        // chassis-colour uniform. The profile's own frame colour (#001735 in
        // the stock chassis) reaches nothing here. The casting colour is a
        // hex-literal colour, parsed at /255 (`rgb`'s own doc,
        // `chassis::color`'s module doc), not the /256 runtime parser.
        assert_eq!(cfg.chassis.frame_color, "#001735");
        assert_eq!(param(&p, "chassisColorR"), 0x16 as f32 / 255.0);
        assert_eq!(param(&p, "chassisColorG"), 0x13 as f32 / 255.0);
        assert_eq!(param(&p, "chassisColorB"), 0x0f as f32 / 255.0);
        // The plate meets the bank flush on the left, so the left inset is
        // zero and the other three are not.
        assert_eq!(param(&p, "bezelMarginsX"), 0.0);
        assert_eq!(param(&p, "bezelMarginsY"), 12.0);
        // This chassis switches the face-band law off, in full.
        assert_eq!(param(&p, "faceBandPx"), 0.0);
        assert_eq!(param(&p, "rimDistPx"), 0.0);
        assert_eq!(param(&p, "rimGain"), 0.0);
        // Every uniform the shader names but the five the chain pushes for
        // either frame body gets exactly one value.
        assert_eq!(p.len(), 31);
        for shared in [
            "screenCurvature",
            "frameSize",
            "screenRadius",
            "ambientLight",
            "frameShininess",
        ] {
            assert!(p.iter().all(|(n, _)| *n != shared), "{shared} is the chain's");
        }
        let mut names: Vec<_> = p.iter().map(|(n, _)| *n).collect();
        names.sort_unstable();
        let before = names.len();
        names.dedup();
        assert_eq!(names.len(), before, "duplicate uniform in the frame set");
    }

    #[test]
    fn the_two_chassis_with_a_lit_face_band_declare_it_whole() {
        // The slide rule and the switchboard both light only a band along the
        // moulding; all three of the law's uniforms have to be non-zero
        // together or the shader lights a band of nothing.
        for style in [styles::slide_rule_frame(), styles::switchboard_frame()] {
            assert!(style.face_band_px > 0.0);
            assert!(style.rim_dist_px > 0.0);
            assert!(style.rim_gain > 0.0);
        }
    }

    #[test]
    fn the_chassis_metal_is_drawn_in_the_frames_coordinates() {
        let layout = WindowLayout::new(1024.0, 768.0, 184.0);
        let p = chassis_params(
            &styles::annunciator_chassis(),
            &chassis::annunciator(),
            &layout,
        );
        // The bank stands left of the frame's origin, covering 184/840 of
        // its field.
        assert_eq!(p.field_scale, [184.0 / 840.0, 1.0]);
        assert_eq!(p.field_offset, [-(184.0 / 840.0), 0.0]);
        // The same casting the frame reads, so the metal is continuous
        // across the boundary rather than two pieces that happen to meet.
        let frame = frame_params(&styles::annunciator_frame(), &chassis::annunciator());
        for (i, c) in ["chassisColorR", "chassisColorG", "chassisColorB"]
            .iter()
            .enumerate()
        {
            assert_eq!(p.chassis_color[i], param(&frame, c));
        }
        assert_eq!(p.light_dir[0], param(&frame, "lightDirX"));
        assert_eq!(p.light_dir[1], param(&frame, "lightDirY"));

        // The block the mount writes is the WGSL struct's own field order,
        // with the well's logical size in the slot the shader reads it from.
        let record = p.record([840.0, 768.0]);
        assert_eq!(record[6], 840.0);
        assert_eq!(record[7], 768.0);
        assert_eq!(record[11], 1.0);
        assert_eq!(record[15], p.vignette_strength);
    }
}
