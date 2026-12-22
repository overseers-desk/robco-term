//! `crt::preset::Structure` decides for itself, from a `Config`, what the
//! filter chain's shape is; `config::structural::STRUCTURAL` names the keys
//! whose change forces a rebuild. The relation that has to hold: every
//! config field `Structure::from_config` reads is a structural key, or a
//! change the render layer treats as structural would classify as a live
//! parameter push. The test below holds it by perturbation rather than by
//! a second field list: it moves every serialized leaf of the config and
//! checks that whenever `Structure` moves, the key is structural.

#[test]
fn structure_reads_only_structural_keys() {
    let base = config::Config::default();
    let base_structure = crt::preset::Structure::from_config(&base);
    // Word-enum fields need a valid variant differing from the default;
    // everything else perturbs generically by type.
    let alternates: &[(&str, &str)] = &[
        ("name", "switchboard"),
        ("channel_indicator", "switch"),
        ("channel_display", "tape"),
        ("rasterization", "scanline_rasterization"),
        ("font_source", "system_fonts"),
        ("selection_model", "rio"),
        ("timing", "random"),
    ];
    let document = serde_json::to_value(&base).expect("config serializes");
    for (section, object) in document.as_object().expect("config is an object") {
        for (key, leaf) in object.as_object().expect("section is an object") {
            let mut moved_doc = document.clone();
            let perturbed = match leaf {
                serde_json::Value::Number(n) if n.is_f64() => {
                    serde_json::Value::from(n.as_f64().unwrap() + 0.5)
                }
                serde_json::Value::Number(n) => serde_json::Value::from(n.as_i64().unwrap() + 1),
                serde_json::Value::Bool(b) => serde_json::Value::from(!b),
                serde_json::Value::String(s) => match alternates.iter().find(|(k, _)| k == key) {
                    Some((_, alternate)) => serde_json::Value::from(*alternate),
                    None => serde_json::Value::from(format!("{s}x")),
                },
                // A list-shaped leaf (`[[ssh.host]]`) has no generic
                // perturbation, and the filter chain reads no list; the
                // day `Structure` reads one, its scalar neighbours still
                // hold the relation this test pins.
                serde_json::Value::Array(_) => continue,
                other => panic!("unexpected leaf shape at {section}.{key}: {other:?}"),
            };
            moved_doc[section][key] = perturbed;
            let moved: config::Config =
                serde_json::from_value(moved_doc).unwrap_or_else(|e| panic!("{section}.{key}: {e}"));
            if crt::preset::Structure::from_config(&moved) != base_structure {
                let dotted = format!("{section}.{key}");
                assert!(
                    config::structural::STRUCTURAL.contains(&dotted.as_str()),
                    "`Structure::from_config` reads `{dotted}`, but it is not a structural key"
                );
            }
        }
    }
}

/// `crt::params` bends the picture by the frame's size and the curvature,
/// and `app::settings` un-bends a pointer position by them (through
/// `term::distortion`), each from its own measure of the well. If they ever
/// disagree, a click lands somewhere other than where the character under
/// the cursor is drawn, and nothing about the picture looks wrong -- which
/// is why this is a test and not a comment.
///
/// The two sides have disagreed before. The render side once had neither
/// the `* 0.05` scale nor the chassis-or-screen split the formula requires,
/// and drew a moulding four and a half times too deep while the pointer
/// inverted the right one. Later the pointer normalised over the well's
/// physical size while the shader normalised over its logical size, which
/// agree only at a scale factor of 1, the scale a restated formula had been
/// checked at. So the scale here is 5/3, and the pointer's side is the
/// app's own derivation rather than a restatement of it.
#[test]
fn both_crates_bend_by_the_same_frame_and_curvature() {
    use config::Config;
    use crt::{DegaussState, Geometry, Params};
    use std::time::{Duration, Instant};
    use term::{CellSize, Well};

    // One well, as each side measures it: the pointer in physical pixels,
    // the chain in logical ones. The size is the glass the disagreement
    // first showed on, a 2880-wide panel at 5/3 less its bank; the virtual
    // size and the font scaling feed no uniform checked here.
    let scale = 5.0 / 3.0;
    let well = Well::new(2462, 1800, scale, CellSize::new(9.0, 18.0));
    let geom = Geometry {
        output_width: (2462.0 / scale) as f32,
        output_height: (1800.0 / scale) as f32,
        virtual_width: 724.0,
        virtual_height: 543.0,
        total_font_scaling: 0.75,
        device_pixel_ratio: scale as f32,
    };

    // Both the shipped default (a chassis stands) and the bare tube, since the
    // key the two sides read is not the same key in the two cases; and in the
    // chassis a flat screen too, whose frame is sized by the plate in pixels
    // and not by the setting.
    for (chassis, curvature) in [
        (config::ChassisName::Annunciator, 0.2),
        (config::ChassisName::Annunciator, 0.0),
        (config::ChassisName::Multisync, 0.2),
    ] {
        let mut cfg = Config::default();
        cfg.chassis.name = chassis;
        cfg.chassis.frame_size = 0.45;
        cfg.screen.frame_size = 0.1;
        cfg.screen.screen_curvature = curvature;

        let mut pacing = crt::Pacing::new(Instant::now());
        let time = pacing.tick_by(Duration::from_millis(16));
        let uniforms = Params::build(&cfg, &geom, time, DegaussState::IDLE);
        let pointer = app::settings::distortion_params(&cfg, &well, well.term_size());

        for (name, un_bent) in [
            ("FrameSize", pointer.frame_size),
            (
                "ScreenCurvature",
                pointer.screen_curvature
                    * pointer.screen_curvature_size
                    * pointer.normalized_screen_scale,
            ),
        ] {
            let bent = uniforms
                .get(name)
                .unwrap_or_else(|| panic!("the {name} uniform"));
            assert!(
                (f64::from(bent) - un_bent).abs() < 1e-6,
                "with chassis {chassis:?}, curvature {curvature}, the shader bends {name} by {bent} \
                 and the pointer un-bends by {un_bent}"
            );
        }
    }
}

/// The kernel the glass places the text by and the one a click is pushed back
/// through agree point for point, not only in the two factors the test above
/// holds equal.
///
/// The glass's side is `pictureCoordinates`, where the static pass reads the
/// text and the dynamic pass its ghost and raster mask, the same text in both;
/// it is built on `bend`, which the frame bodies' `distortCoordinates` share
/// under their own uniform names, and `crt-render`'s `terminal_frame.rs`
/// measures that body on the GPU against the oracle. So
/// `oracle::picture_coordinates` fed the uniforms `crt::params` pushes is the
/// shader. The pointer's side is `term::distortion::correct_distortion` under
/// the app's own parameters, on the grid the app counts from the glass, so the
/// grid's origin in the well is in play.
#[test]
fn a_click_lands_where_the_glass_drew_the_text() {
    use config::Config;
    use crt::{DegaussState, Geometry, Params};
    use std::time::{Duration, Instant};
    use term::{CellSize, Well};

    let pass = |file: &str| -> &'static str {
        crt::preset::PASSES
            .iter()
            .find(|pass| pass.file == file)
            .unwrap_or_else(|| panic!("no pass {file}"))
            .source
    };
    // One function's text out of a body, under the chain's uniform names.
    let function = |source: &str, head: &str| -> String {
        let start = source.find(head).unwrap_or_else(|| panic!("no {head}"));
        let end = start + source[start..].find("\n}").expect("the body's end") + 2;
        source[start..end]
            .replace("params.frameSize", "global.FrameSize")
            .replace("params.screenCurvature", "global.ScreenCurvature")
    };
    let bodies = [
        pass("terminal_static.slang"),
        pass("terminal_dynamic.slang"),
        pass("terminal_frame.slang"),
        chassis::shaders::FRAME_METAL_SLANG,
    ];
    let bend = "vec2 bend(vec2 paddedCoords) {";
    let distort = "vec2 distortCoordinates(vec2 coords) {";
    let picture = "vec2 pictureCoordinates(vec2 coords) {";
    for body in &bodies[1..] {
        assert_eq!(function(body, bend), function(bodies[0], bend));
    }
    for body in [bodies[2], bodies[3]] {
        assert_eq!(function(body, distort), function(bodies[0], distort));
    }
    assert_eq!(function(bodies[1], picture), function(bodies[0], picture));

    // 15 x 30 physical cells at 5/3, in a well the frame and the margin are
    // taken off before the cells are counted.
    let scale = 5.0 / 3.0;
    let (w, h) = (2460.0, 1800.0);
    let geom = Geometry {
        output_width: (w / scale) as f32,
        output_height: (h / scale) as f32,
        device_pixel_ratio: scale as f32,
        ..Geometry::default()
    };

    for (chassis, curvature) in [
        (config::ChassisName::Annunciator, 0.2),
        (config::ChassisName::Annunciator, 0.0),
        (config::ChassisName::Multisync, 0.2),
        (config::ChassisName::Annunciator, 0.7),
    ] {
        let mut cfg = Config::default();
        cfg.chassis.name = chassis;
        cfg.screen.screen_curvature = curvature;

        let mut well = Well::new(w as u32, h as u32, scale, CellSize::new(9.0, 18.0));
        well.margin = app::settings::distortion_margin(&cfg);
        well.frame_size = app::settings::frame_size(&cfg, &well);
        let grid = well.term_size();
        let (grid_w, grid_h) = grid.pixel_size();
        let origin = (
            ((w - f64::from(grid_w)) / 2.0).floor(),
            ((h - f64::from(grid_h)) / 2.0).floor(),
        );

        let mut pacing = crt::Pacing::new(Instant::now());
        let time = pacing.tick_by(Duration::from_millis(16));
        let uniforms = Params::build(&cfg, &geom, time, DegaussState::IDLE);
        let frame_size = uniforms.get("FrameSize").expect("the FrameSize uniform");
        let bent = uniforms.get("ScreenCurvature").expect("the ScreenCurvature uniform");
        assert!(frame_size > 0.0, "with chassis {chassis:?} a frame stands over the well");
        let pointer = app::settings::distortion_params(&cfg, &well, grid);

        for i in 0..=8 {
            for j in 0..=8 {
                let (x, y) = (w * f64::from(i) / 8.0, h * f64::from(j) / 8.0);
                let uv = [(x / w) as f32, (y / h) as f32];
                let looked = oracle::picture_coordinates(uv, frame_size, bent);
                let click = term::distortion::correct_distortion(x, y, &pointer);
                let (gx, gy) = (
                    f64::from(looked[0]) * w - origin.0,
                    f64::from(looked[1]) * h - origin.1,
                );
                assert!(
                    (click.x - gx).abs() < 0.01 && (click.y - gy).abs() < 0.01,
                    "with chassis {chassis:?}, curvature {curvature}, the glass draws \
                     the grid's ({gx:.3}, {gy:.3}) at ({x}, {y}) and a click there lands on \
                     ({:.3}, {:.3})",
                    click.x,
                    click.y
                );
                // Flat glass, under a frame all the same: the glass reads the
                // pixel's own texel and the pointer gives the pixel back, both
                // exactly.
                if curvature == 0.0 {
                    assert_eq!(looked, uv, "the flat glass at ({x}, {y})");
                    assert_eq!(
                        (click.x, click.y),
                        (x - origin.0, y - origin.1),
                        "a click on flat glass at ({x}, {y})"
                    );
                }
            }
        }
    }
}
