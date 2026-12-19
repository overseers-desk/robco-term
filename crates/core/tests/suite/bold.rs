//! Bold text drawn from a face's bold drawing.
//!
//! A catalogue row may name a bold file (`FontEntry::bold`); Martian Mono Condensed
//! is one that does. Bold text in such a face shapes to the bold drawing and
//! takes its own atlas slot. Every other face draws bold text in its regular
//! weight, so a bold cell there is the regular glyph, slot and all.

use gpu::harness::GpuLock;
use gpu::Gpu;
use term::atlas::{GlyphAtlas, Rasterization};
use term::fonts::sizing::{self, SizingRequest};
use term::fonts::{font_by_name, FontSource};
use term::{ascii_charset, FontContext};

fn gpu() -> Option<(Gpu, GpuLock)> {
    let lock = GpuLock::acquire().expect("the GPU lock");
    match Gpu::new() {
        Ok(gpu) => Some((gpu, lock)),
        Err(e) if std::env::var("ROBCO_SKIP_GPU_TESTS").is_ok() => {
            eprintln!("skipping: no wgpu adapter ({e}), ROBCO_SKIP_GPU_TESTS set");
            None
        }
        Err(e) => panic!("no wgpu adapter: {e}"),
    }
}

/// Coverage written into the atlas so far: the sum of every byte's value.
fn ink(atlas: &GlyphAtlas) -> u64 {
    atlas
        .value_histogram
        .iter()
        .enumerate()
        .map(|(v, n)| v as u64 * n)
        .sum()
}

#[test]
fn bold_shapes_to_the_bold_drawing_where_the_face_has_one() {
    for (name, own_bold) in [("MARTIAN_MONO_CONDENSED", true), ("CASCADIA_MONO", false)] {
        let entry = font_by_name(name, FontSource::Bundled).unwrap();
        let px = sizing::resolve(entry, &SizingRequest::default()).raster_pixel_size as f32;
        let mut font = FontContext::new(entry);
        let regular = font.covering_glyphs_for("M", px, false)[0].0;
        let bold = font.covering_glyphs_for("M", px, true)[0].0;
        assert_eq!(regular, font.font_id, "{name}: regular M left the face");
        if name == "MARTIAN_MONO_CONDENSED" {
            // Its regular file is ExtraLight, lighter than 400; regular text
            // must still shape from it and not from the bold file.
            let weight = font.font_system.db().face(regular).expect("regular face").weight.0;
            assert!(weight < 400, "{name}: regular M shaped from a face of weight {weight}");
        }
        assert_eq!(
            bold != regular,
            own_bold,
            "{name}: a bold M {} the regular face",
            if own_bold { "came from" } else { "left" }
        );
    }
}

/// Martian Mono Condensed's bold M is its own glyph with more ink than the regular one;
/// Cascadia Mono's bold M is the regular glyph's slot.
#[test]
fn a_bold_cell_draws_the_bold_glyph_or_the_regular_one() {
    let Some((gpu, _lock)) = gpu() else { return };
    let withheld: String = ascii_charset().chars().filter(|c| *c != 'M').collect();
    for name in ["MARTIAN_MONO_CONDENSED", "CASCADIA_MONO"] {
        let entry = font_by_name(name, FontSource::Bundled).unwrap();
        let resolved = sizing::resolve(entry, &SizingRequest::default());
        let mode = Rasterization::for_face(&resolved);
        let mut font = FontContext::new(entry);
        let mut atlas = font.build_atlas(&gpu.device, &gpu.queue, &resolved, &withheld, mode);

        let before = ink(&atlas);
        let regular = atlas.glyph_for(&gpu.device, &gpu.queue, &mut font, 'M', false).unwrap();
        let regular_ink = ink(&atlas) - before;
        let before = ink(&atlas);
        let bold = atlas.glyph_for(&gpu.device, &gpu.queue, &mut font, 'M', true).unwrap();
        let bold_ink = ink(&atlas) - before;

        let same_slot = (regular.atlas_x, regular.atlas_y) == (bold.atlas_x, bold.atlas_y);
        if entry.bold.is_some() {
            assert!(!same_slot, "{name}: bold M shares the regular slot");
            assert!(
                bold_ink > regular_ink,
                "{name}: bold M has {bold_ink} of ink, regular {regular_ink}"
            );
        } else {
            assert!(same_slot, "{name}: bold M took a slot of its own");
            assert_eq!(bold_ink, 0, "{name}: bold M rasterised again");
        }
    }
}
