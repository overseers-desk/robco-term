//! Rendering held to golden fixtures, measured rather than asserted by eye.
//!
//! `tests/fixtures/golden-fonts.json` and `tests/fixtures/led/*.png` are
//! golden files: recorded expected output the tests hold the renderer to,
//! not a derivation of anything. The JSON pins every field `font_by_name()`
//! returns for each bundled entry, plus `sizing::resolve()`'s output for five
//! pairs of type size and density; the PNGs pin the raster `led_text_image()`
//! produces for a fixed string, one per bundled font.
//!
//! Re-baselining, for a face added or changed or a renderer whose output
//! moved on purpose, is `ROBCO_BLESS_FONTS=1 cargo test -p robco-core --test
//! suite font_parity`: before any comparison reads them, the JSON is
//! rewritten from the current output, and each PNG the comparison would fail
//! (missing, another size, a pixel face's pixels changed, a scalable face's
//! past the ceiling). A scalable face's PNG within the ceiling is a reference
//! kept as it is. The comparisons then pass against what was written, and
//! `git diff` shows what moved.
//!
//! The parts:
//!   * `metrics_table_matches_golden`: every field `font_by_name()` returns,
//!     for every bundled entry;
//!   * `resolved_font_matches_golden`: the `sizing::resolve()` rows;
//!   * `led_raster_rmse_against_golden`: per-font RMSE of the
//!     `led_text_image()` raster against the golden PNG.

use serde_json::Value;
use std::path::PathBuf;
use term::fonts::{self, led, sizing};

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn golden() -> Value {
    bless_if_asked();
    let path = fixture_dir().join("golden-fonts.json");
    serde_json::from_slice(&std::fs::read(&path).expect("fixture readable"))
        .expect("fixture parses")
}

/// The LED text the golden raster is recorded against.
const LED_TEXT: &str = "CH 01 AMBER 1234567890";

/// The RMSE a scalable face's LED raster may differ from its fixture by; see
/// `led_raster_rmse_against_golden`.
const LED_CEILING: f64 = 0.17;

/// The bundled half of the catalogue.
///
/// Every comparison in this file is against the golden fixture, which only
/// covers the faces the fixture was recorded with: the bundled ones. The
/// system half is whatever the running machine has installed, which the
/// fixture has no way to pin.
fn bundled() -> Vec<&'static fonts::FontEntry> {
    fonts::bundled_fonts().iter().collect()
}

#[test]
fn metrics_table_matches_golden() {
    let g = golden();
    let rows = g["fonts"].as_array().expect("fonts array");
    let ours = bundled();

    println!(
        "\n{:<24} {:>10} {:>4} {:>7} {:<34} {}",
        "name", "baseWidth", "px", "lowRes", "family", "fallback"
    );
    for entry in &ours {
        println!(
            "{:<24} {:>10.6} {:>4} {:>7} {:<34} {}",
            entry.name,
            entry.base_width,
            entry.pixel_size,
            entry.low_resolution,
            entry.family,
            entry.fallback_name
        );
    }
    println!("{} bundled entries\n", ours.len());

    assert_eq!(rows.len(), ours.len(), "catalogue length");

    for (row, entry) in rows.iter().zip(&ours) {
        let ctx = entry.name;
        assert_eq!(
            row["name"].as_str().unwrap(),
            entry.name,
            "{ctx}: name/order"
        );
        assert_eq!(row["text"].as_str().unwrap(), entry.text, "{ctx}: text");
        assert_eq!(
            row["source"].as_str().unwrap(),
            entry.source,
            "{ctx}: source"
        );
        assert_eq!(
            row["pixelSize"].as_u64().unwrap() as u32,
            entry.pixel_size,
            "{ctx}: pixelSize"
        );
        assert_eq!(
            row["lowResolutionFont"].as_bool().unwrap(),
            entry.low_resolution,
            "{ctx}: lowResolutionFont"
        );
        assert_eq!(
            row["isSystemFont"].as_bool().unwrap(),
            entry.is_system,
            "{ctx}: isSystemFont"
        );
        assert_eq!(
            row["family"].as_str().unwrap(),
            entry.family,
            "{ctx}: family"
        );
        assert_eq!(
            row["fallbackName"].as_str().unwrap(),
            entry.fallback_name,
            "{ctx}: fallbackName"
        );
        let want = row["baseWidth"].as_f64().unwrap();
        assert!(
            (want - entry.base_width).abs() < 1e-12,
            "{ctx}: baseWidth {} != {want}",
            entry.base_width
        );
    }
}

#[test]
fn scaled_metrics_match_golden() {
    let g = golden();
    for row in g["fonts"].as_array().unwrap() {
        let name = row["name"].as_str().unwrap();
        let entry = fonts::font_by_name(name, fonts::FontSource::Bundled).unwrap();
        let sm = fonts::metrics::scaled_metrics(entry.data(), entry.pixel_size).unwrap();
        assert!(
            (sm.ascent() - row["ascent"].as_f64().unwrap()).abs() < 1e-12,
            "{name}: ascent {} != {}",
            sm.ascent(),
            row["ascent"]
        );
        assert!(
            (sm.descent() - row["descent"].as_f64().unwrap()).abs() < 1e-12,
            "{name}: descent"
        );
        assert!(
            (sm.height() - row["metricHeight"].as_f64().unwrap()).abs() < 1e-12,
            "{name}: height"
        );
        assert_eq!(
            sm.height_int() as i64,
            row["intHeight"].as_i64().unwrap(),
            "{name}: integer height"
        );
        assert_eq!(
            sm.ascent_int() as i64,
            row["intAscent"].as_i64().unwrap(),
            "{name}: integer ascent"
        );
    }
}

#[test]
fn resolved_font_matches_golden() {
    let g = golden();
    for row in g["fonts"].as_array().unwrap() {
        let name = row["name"].as_str().unwrap();
        let entry = fonts::font_by_name(name, fonts::FontSource::Bundled).unwrap();
        for c in row["computed"].as_array().unwrap() {
            let req = sizing::SizingRequest {
                font_size: c["in_fontSize"].as_u64().unwrap() as u32,
                pixel_size: c["in_pixelSize"].as_u64().unwrap() as u32,
                pixel_scale: c["in_pixelScale"].as_u64().unwrap() as u32,
                outline_only: false,
                device_pixel_ratio: c["in_dpr"].as_f64().unwrap(),
                line_spacing: c["in_lineSpacing"].as_f64().unwrap(),
                font_width: c["in_fontWidth"].as_f64().unwrap(),
            };
            let got = sizing::resolve(entry, &req);
            let ctx = format!("{name} @ {} x {}", c["in_fontSize"], c["in_dpr"]);
            assert_eq!(got.family, c["family"].as_str().unwrap(), "{ctx}: family");
            assert_eq!(
                got.raster_pixel_size as i64,
                c["rasterPixelSize"].as_i64().unwrap(),
                "{ctx}: rasterPixelSize"
            );
            assert_eq!(
                got.integer_scale as i64,
                c["integerScale"].as_i64().unwrap(),
                "{ctx}: integerScale"
            );
            assert_eq!(
                got.line_spacing as i64,
                c["lineSpacing"].as_i64().unwrap(),
                "{ctx}: lineSpacing"
            );
            assert_eq!(
                got.fallback_family,
                c["fallbackFontFamily"].as_str().unwrap(),
                "{ctx}: fallbackFontFamily"
            );
            assert_eq!(
                got.antialias,
                c["antialias"].as_bool().unwrap(),
                "{ctx}: antialias"
            );
            assert!(
                (got.font_width - c["fontWidth"].as_f64().unwrap()).abs() < 1e-12,
                "{ctx}: fontWidth"
            );
        }
    }
}

/// The golden PNG, as an alpha raster.
fn golden_led(name: &str) -> (u32, u32, Vec<u8>) {
    bless_if_asked();
    read_led(&fixture_dir().join("led").join(format!("{name}.png")))
}

fn read_led(path: &std::path::Path) -> (u32, u32, Vec<u8>) {
    let decoder = png::Decoder::new(std::io::BufReader::new(
        std::fs::File::open(path).expect("led png"),
    ));
    let mut reader = decoder.read_info().expect("png info");
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).expect("png frame");
    let bpp = info.color_type.samples();
    // The alpha channel is the raster; the fixture was written premultiplied
    // white, so any channel would do, but alpha is the one that carries the
    // coverage.
    let alpha: Vec<u8> = buf[..info.buffer_size()]
        .chunks(bpp)
        .map(|px| *px.last().unwrap())
        .collect();
    (info.width, info.height, alpha)
}

#[test]
fn led_raster_rmse_against_golden() {
    let mut worst = 0.0f64;
    let mut worst_name = "";
    println!(
        "\n{:<24} {:>12} {:>10} {:>8}",
        "font", "size", "differing", "RMSE"
    );
    for entry in bundled() {
        let (mw, mh, mpix) = golden_led(entry.name);
        let ours = led::led_text_image(entry.data(), entry.pixel_size, LED_TEXT)
            .unwrap_or_else(|| panic!("{}: no raster", entry.name));
        assert_eq!(
            (ours.width, ours.height),
            (mw, mh),
            "{}: raster size {}x{} != golden {mw}x{mh}",
            entry.name,
            ours.width,
            ours.height
        );
        let differing = ours.alpha.iter().zip(&mpix).filter(|(a, b)| a != b).count();
        let sse: f64 = ours
            .alpha
            .iter()
            .zip(&mpix)
            .map(|(a, b)| {
                let d = (*a as f64 - *b as f64) / 255.0;
                d * d
            })
            .sum();
        let rmse = (sse / mpix.len() as f64).sqrt();
        println!(
            "{:<24} {:>12} {:>10} {:>8.5}",
            entry.name,
            format!("{mw}x{mh}"),
            differing,
            rmse
        );
        if rmse > worst {
            worst = rmse;
            worst_name = entry.name;
        }
    }
    println!("worst: {worst_name} at {worst:.5}\n");

    // The faces the LED strip and tape label actually letter themselves with
    // are the low-resolution ones (the settings default is UNSCII_8_SCALED),
    // and those have to be exact: a lamp the font never inked is the bug this
    // whole CPU raster exists to prevent.
    for entry in fonts::low_resolution_fonts() {
        let (_, _, mpix) = golden_led(entry.name);
        let ours = led::led_text_image(entry.data(), entry.pixel_size, LED_TEXT).unwrap();
        let differing = ours.alpha.iter().zip(&mpix).filter(|(a, b)| a != b).count();
        assert_eq!(differing, 0, "{}: {differing} differing pixels", entry.name);
    }

    // The scalable faces are the antialiasing-on path and the LED strip never
    // letters itself with one (its font list is the low-resolution one), so
    // they are held to a ceiling rather than to exactness: their remaining
    // difference is FreeType's autohinted monochrome rasterisation thickening
    // stems that our threshold leaves thin. The ceiling exists to catch a
    // regression, not to bless the gap.
    assert!(worst < LED_CEILING, "worst RMSE {worst} on {worst_name}");
}

#[test]
fn empty_text_has_no_raster() {
    let entry = fonts::font_by_name("UNSCII_8_SCALED", fonts::FontSource::Bundled).unwrap();
    assert!(led::led_text_image(entry.data(), entry.pixel_size, "").is_none());
}

/// The five sizing requests each fixture row records, as (type size, density,
/// line spacing, font width, pixel size, pixel scale).
const REQUESTS: [(u32, f64, f64, f64, u32, u32); 5] = [
    (24, 1.0, 0.1, 1.0, 0, 2),
    (32, 1.0, 0.0, 1.0, 0, 1),
    (48, 1.0, 0.1, 1.0, 16, 2),
    (12, 1.0, 0.1, 0.8, 0, 1),
    (24, 2.0, 0.25, 1.0, 0, 1),
];

/// Bless once per test run, and only when asked.
fn bless_if_asked() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    if std::env::var_os("ROBCO_BLESS_FONTS").is_some() {
        ONCE.call_once(bless);
    }
}

/// Write the fixtures from the current output: every catalogue row into the
/// JSON, and each LED raster as a PNG where the one there would fail its
/// comparison, so a face whose raster still passes keeps its file.
fn bless() {
    let dir = fixture_dir();
    let rows: Vec<Value> = bundled().into_iter().map(|e| record(e, &dir)).collect();
    let text = serde_json::to_string_pretty(&whole_numbers(serde_json::json!({ "fonts": rows })))
        .expect("the fixture serialises");
    // One space per level, as the fixture has always been indented.
    let mut out: String = text
        .lines()
        .map(|line| {
            let depth = line.len() - line.trim_start().len();
            format!("{}{}\n", " ".repeat(depth / 2), line.trim_start())
        })
        .collect();
    out.truncate(out.trim_end().len());
    out.push('\n');
    std::fs::write(dir.join("golden-fonts.json"), out).expect("write golden-fonts.json");
}

fn record(e: &fonts::FontEntry, dir: &std::path::Path) -> Value {
    let sm = fonts::metrics::scaled_metrics(e.data(), e.pixel_size).expect("metrics");
    let adv = fonts::metrics::char_advance_px(e.data(), 'M', e.pixel_size).expect("advance");
    let computed: Vec<Value> = REQUESTS
        .iter()
        .map(|&(s, d, l, w, ps, sc)| {
            let r = sizing::resolve(
                e,
                &sizing::SizingRequest {
                    font_size: s,
                    pixel_size: ps,
                    pixel_scale: sc,
                    outline_only: false,
                    device_pixel_ratio: d,
                    line_spacing: l,
                    font_width: w,
                },
            );
            serde_json::json!({
                "antialias": r.antialias, "fallbackFontFamily": r.fallback_family,
                "family": r.family, "fontWidth": r.font_width, "in_dpr": d, "in_fontSize": s,
                "in_fontWidth": w, "in_lineSpacing": l, "in_pixelScale": sc, "in_pixelSize": ps,
                "integerScale": r.integer_scale, "lineSpacing": r.line_spacing,
                "rasterPixelSize": r.raster_pixel_size,
            })
        })
        .collect();

    let png = dir.join("led").join(format!("{}.png", e.name));
    let img = led::led_text_image(e.data(), e.pixel_size, LED_TEXT).expect("an LED raster");
    let passes = png.is_file() && {
        let (w, h, alpha) = read_led(&png);
        (w, h) == (img.width, img.height)
            && if e.low_resolution {
                alpha == img.alpha
            } else {
                rmse(&alpha, &img.alpha) < LED_CEILING
            }
    };
    if !passes {
        let file = std::fs::File::create(&png).expect("write an LED raster");
        let mut enc = png::Encoder::new(file, img.width, img.height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let px: Vec<u8> = img.alpha.iter().flat_map(|a| [*a; 4]).collect();
        enc.write_header().unwrap().write_image_data(&px).unwrap();
    }
    serde_json::json!({
        "advanceM": adv, "ascent": sm.ascent(), "baseWidth": e.base_width,
        "computed": computed, "descent": sm.descent(), "fallbackName": e.fallback_name,
        "family": e.family, "intAdvanceM": adv.round() as i64, "intAscent": sm.ascent_int(),
        "intDescent": sm.height_int() - sm.ascent_int(), "intHeight": sm.height_int(),
        "isSystemFont": e.is_system,
        "ledTextImageFile": format!("{}.png", e.name), "lowResolutionFont": e.low_resolution,
        "metricHeight": sm.height(), "name": e.name, "pixelSize": e.pixel_size,
        "source": e.source, "text": e.text,
    })
}

/// Whole numbers written as integers (`1`, not `1.0`), as the fixture has
/// them.
fn whole_numbers(v: Value) -> Value {
    match v {
        Value::Number(n) => match n.as_f64() {
            Some(f) if n.is_f64() && f.fract() == 0.0 && f.abs() < 1e15 => Value::from(f as i64),
            _ => Value::Number(n),
        },
        Value::Array(a) => Value::Array(a.into_iter().map(whole_numbers).collect()),
        Value::Object(o) => Value::Object(o.into_iter().map(|(k, v)| (k, whole_numbers(v))).collect()),
        other => other,
    }
}

fn rmse(a: &[u8], b: &[u8]) -> f64 {
    let sse: f64 = a
        .iter()
        .zip(b)
        .map(|(x, y)| ((*x as f64 - *y as f64) / 255.0).powi(2))
        .sum();
    (sse / a.len().max(1) as f64).sqrt()
}
