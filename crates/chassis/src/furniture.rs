//! What stands on the casting: the chassis's plate, and one channel display per
//! row.
//!
//! [`bank`](crate::bank) and [`layout`](crate::layout) divide the window and measure the
//! bank's footprint; this module is the next question, which is what goes
//! *inside* that footprint: one chassis's plate and rows of `ChannelRow`s,
//! reduced to what a host with a device needs and nothing more: a rectangle,
//! the uniforms of the pass to run over it, and, for the two display kits,
//! the glyph raster that pass samples.
//!
//! It draws nothing and owns no device, like the rest of the crate. The mount
//! is `app::chrome`.
//!
//! # What is here
//!
//! The bank furniture is two kinds of thing, and only one of them is a
//! shader. The plates, rails and channel displays are drawn by the three
//! procedural metals and the two display passes. The numerals (two stacked
//! text items in Iosevka at 34 px), the window mouldings around each strip
//! (gradient rectangles), the pager, the selector carriage, the screw heads
//! and the tape kit's well chrome are vector painting instead.
//!
//! Both kinds are here now, and they meet at [`Piece`]: a shaded piece names a
//! pass and carries its uniforms, a painted one carries a
//! [`crate::paint::Painting`] and names [`Pass::Painted`]. The mount treats
//! them the same way (scratch, then premultiplied blit), which is what
//! keeps the composition order fixed across the join, and it is the reason
//! the two kinds are one list rather than two.
//!
//! The switchboard's lever is painted at rest; its throw, the swing from
//! rest to thrown with its easing overshoot, is not animated. The cap itself
//! is painted: drop shadow, front face, chamfer and lit top sliver over the
//! well's left, alongside the riveted plate, stamped numeral, well, glow and
//! bevel.
//!
//! # The channel seam
//!
//! A strip's content is channel state, and the channel state machines live in
//! `app::{channels,bank}`. [`crate::BankStrips`] is the seam between them:
//! the whole of what the furniture asks the channel model, built by the app
//! window from the pager's page (`app::bank::BankPager::page`) and read here. This
//! module reads channel state nowhere else, and holds none. Beside the rows
//! it carries the page, the indicator, where the selector rides, and the band
//! a managed bank heads its page with.

use crate::bank::BankGeometry;
use crate::chassis::Display;
use crate::color::{self, Rgba};
use crate::displays::{led, raster, tape};
use crate::layout::Rect;
use crate::metrics::{LedMetrics, ChassisMetrics, TapeMetrics};
use crate::params::{LedMetalParams, PlateMetalParams, TapeMetalParams};
use crate::strip::{BankStrips, StripRow};

use config::Config;

/// Which pass draws a piece. The first three bodies are
/// [`crate::shaders`]'s constants of the same names; the fourth is not a pass
/// at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pass {
    /// `plate_metal.wgsl`.
    Plate,
    /// `led_matrix.wgsl`.
    LedMatrix,
    /// `tape_label.wgsl`.
    TapeLabel,
    /// Not a shader: a [`crate::paint::Painting`], rasterised by the mount at
    /// the window's own ratio and blitted like the rest. This is the vector
    /// half (the numerals, the window mouldings, the pager, the selector
    /// carriage, the screw heads and the tape kit's well chrome), and the
    /// piece carries its description in [`Piece::paint`] rather than uniforms
    /// in [`Piece::params`].
    Painted,
}

/// One shaded piece's uniforms, in the shape the pass that reads them wants.
///
/// The variants stand one to one with the three shader arms of [`Pass`], and
/// a piece's pass is struck from the variant it carries
/// ([`Piece::shaded`]), so the block a mount writes cannot name one body and
/// be filled for another.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PieceParams {
    Plate(PlateMetalParams),
    Led(LedMetalParams),
    Tape(TapeMetalParams),
}

impl PieceParams {
    /// Which pass reads these uniforms.
    pub fn pass(&self) -> Pass {
        match self {
            PieceParams::Plate(_) => Pass::Plate,
            PieceParams::Led(_) => Pass::LedMatrix,
            PieceParams::Tape(_) => Pass::TapeLabel,
        }
    }
}

/// A glyph raster, widened to the RGBA8 a texture upload wants
/// ([`crate::displays::raster::to_rgba8`]'s convention: `[a, a, a, a]`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Raster {
    pub width: u32,
    pub height: u32,
    /// Shared rather than owned: the bank hands the same pieces back frame
    /// after frame (`Chassis::furniture` remembers them), and a consumer that
    /// holds one from an earlier frame can ask whether these are the very
    /// bytes it already has rather than compare them.
    pub rgba: std::sync::Arc<[u8]>,
}

/// One thing to draw on the casting.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub pass: Pass,
    /// Where it goes, in the bank column's own coordinates, logical pixels
    /// (see [`crate::chassis`]'s module doc on which pixel). A host on a
    /// scaled display multiplies by the window's factor.
    pub rect: Rect,
    /// The pass's uniforms, or `None` for a [`Pass::Painted`] piece.
    pub params: Option<PieceParams>,
    /// The texture the pass samples as `Source`, for the two display passes.
    /// `None` for the plate, which is procedural and samples nothing.
    pub source: Option<Raster>,
    /// What to paint, for a [`Pass::Painted`] piece and nothing else.
    ///
    /// It is a description and not an image on purpose: the mount rasterises
    /// it at the window's ratio, so the antialiasing lands on the device grid
    /// (see [`crate::paint`]'s module doc), and it re-rasterises only when the
    /// description changes, which on a bank standing still is never.
    pub paint: Option<crate::paint::Painting>,
}

impl Piece {
    /// A piece drawn by one of the three procedural passes, the pass being
    /// the one the uniforms are for.
    pub fn shaded(rect: Rect, params: PieceParams, source: Option<Raster>) -> Self {
        Self {
            pass: params.pass(),
            rect,
            params: Some(params),
            source,
            paint: None,
        }
    }

    /// A piece of painted furniture, at its rectangle in the bank column's
    /// own coordinates.
    pub fn painted(rect: Rect, painting: crate::paint::Painting) -> Self {
        Self {
            pass: Pass::Painted,
            rect,
            params: None,
            source: None,
            paint: Some(painting),
        }
    }
}

/// The derived font colour, which is what every pass of the glass chain is
/// given and what the bank's lamps are struck from ([`lamp_color`]), not the
/// stored hex.
/// With [`background_color`] it is the pair the profile's two stored colours
/// become:
///
/// ```text
/// saturated  = mix(fontColor, white,      saturationColor * 0.5)
/// font       = mix(backgroundColor, saturated, 0.7 + contrast * 0.3)
/// background = mix(saturated, backgroundColor, 0.7 + contrast * 0.3)
/// ```
///
/// `fontColor`/`backgroundColor` on the right are the stored strings
/// (`screen.font_color`, `screen.background_color`). Using those instead is
/// not a rounding error: it leaves `contrast` and `saturationColor` moving
/// nothing at all, and it sends the font colour a fifth too bright at the
/// shipped contrast of 0.8.
///
/// The divisor is 256, not 255: [`color::str_to_color`] is the parser every
/// colour setting goes through, where the chassis' casting colours are hex
/// literals read at /255. The arithmetic stays in float through both mixes
/// rather than round-tripping `saturated` through an 8-bit hex string, which
/// would quantise it; the shipped calibration figures were computed against
/// the float path.
///
/// `crt::params` calls this for the glass: the chain depends on the chassis,
/// and the chassis on no part of the chain.
pub fn font_color(cfg: &Config) -> Rgba {
    let saturated = color::mix(
        color::str_to_color(&cfg.screen.font_color),
        color::str_to_color("#FFFFFF"),
        cfg.screen.saturation_color as f32 * 0.5,
    );
    let background = color::str_to_color(&cfg.screen.background_color);
    color::mix(
        background,
        saturated,
        0.7 + cfg.screen.contrast as f32 * 0.3,
    )
}

/// `led_matrix.wgsl`'s parameters for one window.
///
/// `spill` is the margin in pixels the drawn rectangle stands proud of the
/// strip on each side; the shader wants it as a fraction of that grown
/// rectangle, which is why this takes the grown size too.
pub fn led_params(
    grid: (u32, u32),
    colors: led::Colors,
    glow: f32,
    spill_strength: f32,
    spill: (f64, f64),
    grown: (f64, f64),
) -> LedMetalParams {
    let frac = |margin: f64, size: f64| {
        if size > 0.0 {
            (margin / size) as f32
        } else {
            0.0
        }
    };
    let rgba = |c: Rgba| [c.r, c.g, c.b, c.a];
    LedMetalParams {
        grid_size: [grid.0 as f32, grid.1 as f32],
        spill_margin: [frac(spill.0, grown.0), frac(spill.1, grown.1)],
        spill_dead: [led::SPILL_DEAD.0, led::SPILL_DEAD.1],
        lit_color: rgba(colors.lit),
        dim_color: rgba(colors.dim),
        panel_color: rgba(colors.panel),
        dot_radius: led::DOT_RADIUS,
        threshold: led::THRESHOLD,
        glow,
        spill_strength,
    }
}

/// `tape_label.wgsl`'s parameters for one label of `size` pixels whose glyph
/// box is `glyph_rect`.
pub fn tape_params(size: (f64, f64), glyph_rect: (f32, f32, f32, f32)) -> TapeMetalParams {
    let tape_color = tape::tape_color();
    let letter_color = tape::letter_color();
    TapeMetalParams {
        size_px: [size.0 as f32, size.1 as f32],
        light_dir: [tape::DISPLAY_LIGHT_DIR.0, tape::DISPLAY_LIGHT_DIR.1],
        glyph_rect_px: [glyph_rect.0, glyph_rect.1, glyph_rect.2, glyph_rect.3],
        tape_color: [
            tape_color.r,
            tape_color.g,
            tape_color.b,
            tape_color.a,
        ],
        letter_color: [
            letter_color.r,
            letter_color.g,
            letter_color.b,
            letter_color.a,
        ],
        bevel_px: tape::BEVEL_PX,
        dilate_px: tape::DILATE_PX,
        sheen_amount: tape::SHEEN_AMOUNT,
        grain_amount: tape::GRAIN_AMOUNT,
        seed: tape::SEED,
    }
}

/// The lamp grid one strip's window samples, one texel per lamp.
///
/// The strip's own raster is `term::fonts::led::led_text_image`'s (the
/// proven glyph-raster path), laid into a `grid_w` x `grid_h` field of unlit
/// lamps at an offset: in by `left_pad_cells` (in *cells*, hence the
/// multiply by the cell width -- a bank strip's own window passes its kit's
/// `side_pad_cells` as its left pad; a fixture with no side pad
/// of its own, the slide rule's page counter, passes zero) and down by
/// `top_pad_cells`. Empty text is a field of unlit lamps, which is exactly
/// what a dark slot shows.
pub fn led_grid(
    font_data: &[u8],
    pixel_size: u32,
    text: &str,
    lamp_cell_width: u32,
    grid: (u32, u32),
    left_pad_cells: u32,
    top_pad_cells: u32,
) -> Raster {
    let (grid_w, grid_h) = (grid.0.max(1), grid.1.max(1));
    let mut alpha = vec![0u8; (grid_w * grid_h) as usize];
    if !text.is_empty() {
        if let Some(r) = term::fonts::led::led_text_image(font_data, pixel_size, text) {
            let x0 = left_pad_cells * lamp_cell_width;
            let y0 = top_pad_cells;
            for y in 0..r.height.min(grid_h.saturating_sub(y0)) {
                for x in 0..r.width.min(grid_w.saturating_sub(x0)) {
                    alpha[((y + y0) * grid_w + (x + x0)) as usize] =
                        r.alpha[(y * r.width + x) as usize];
                }
            }
        }
    }
    let widened = raster::to_rgba8(&term::fonts::led::LedRaster {
        width: grid_w,
        height: grid_h,
        alpha,
    });
    Raster {
        width: grid_w,
        height: grid_h,
        rgba: widened.into(),
    }
}

/// Where one row's display window stands, in the bank column's own
/// coordinates.
///
/// The strip stands in [`BankGeometry::row_rect`] (a band's page starts its
/// numbered rows at 1), past the numeral lane and its gap, vertically
/// centred.
///
/// Shared by the drawing and the hit test on purpose: the window *is* the
/// key -- pressing it reaches the channel, so the row carries no separate
/// button -- so the rectangle a press is tested against has to be the
/// rectangle that was drawn.
pub fn strip_rect(geometry: &BankGeometry, chassis: &ChassisMetrics, row: usize) -> Rect {
    let row = geometry.row_rect(row);
    let strip_h = geometry.strip_height as f64;
    Rect::new(
        row.x + (chassis.numeral_width + chassis.column_gap) as f64,
        row.y + (row.height - strip_h) / 2.0,
        geometry.strip_width as f64,
        strip_h,
    )
}

/// Which window of a page a press landed in: the band, or a numbered row
/// counted from the top of the page's `rows`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StripHit {
    Band,
    Row(usize),
}

/// Which window a press at `(x, y)` landed in, both in the bank column's own
/// coordinates. Under a band the numbered rows stand one pitch lower.
///
/// `None` for a press on the bare plate between or beside the windows: the
/// row's press area is the display item and not the row.
pub fn strip_at(
    geometry: &BankGeometry,
    chassis: &ChassisMetrics,
    strips: &BankStrips,
    x: f64,
    y: f64,
) -> Option<StripHit> {
    let first = usize::from(strips.band.is_some());
    if first == 1 && within(strip_rect(geometry, chassis, 0), x, y) {
        return Some(StripHit::Band);
    }
    (0..strips.rows.len())
        .find(|&row| within(strip_rect(geometry, chassis, row + first), x, y))
        .map(StripHit::Row)
}

/// Where the pager stands, in the bank column's own coordinates.
///
/// It fills the content lane at the bank's foot, its own natural height above
/// the chassis's bottom padding. Measured here and not only drawn here for the
/// same reason [`strip_rect`] is: [`pager_at`] tests the rectangle that was
/// drawn. The selector parks at its middle.
pub fn pager_rect(geometry: &BankGeometry, chassis: &ChassisMetrics, bank: (f64, f64)) -> Rect {
    let content_width = geometry.content_width(bank.0 as i32);
    let pager_h = chassis.pager_height(content_width) as f64;
    Rect::new(
        geometry.content_x as f64,
        bank.1 - geometry.bottom_padding as f64 - pager_h,
        content_width as f64,
        pager_h,
    )
}

/// Which way a press at `(x, y)` walks the pages, both in the bank column's
/// own coordinates: `-1` in the pager's left end, `1` in its right end, each
/// the chassis's `pager_key_share` of its width.
///
/// Every chassis puts PREV on the left, NEXT on the right and a counter or
/// plate between, so the ends catch every aimed press without per-chassis
/// geometry, and what lies between them stays dead.
pub fn pager_at(
    geometry: &BankGeometry,
    chassis: &ChassisMetrics,
    bank: (f64, f64),
    x: f64,
    y: f64,
) -> Option<i32> {
    let rect = pager_rect(geometry, chassis, bank);
    if !within(rect, x, y) {
        return None;
    }
    let along = (x - rect.x) / rect.width;
    if along < chassis.pager_key_share {
        Some(-1)
    } else if along >= 1.0 - chassis.pager_key_share {
        Some(1)
    } else {
        None
    }
}

/// A point inside a rectangle, top and left edges included and the far ones
/// not: one answer for both of this file's hit tests.
fn within(r: Rect, x: f64, y: f64) -> bool {
    x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height
}

/// The whole plan: the chassis's plate, then one display per row.
///
/// `bank` is the column's rectangle, logical pixels; every returned rect is in
/// its coordinates with the origin at its top-left corner. The order is the
/// order to draw in: the plate goes down first and the rows stand on it.
pub fn bank_pieces(
    kind: config::DrawnChassis,
    cfg: &Config,
    chassis: &ChassisMetrics,
    display: &Display,
    geometry: &BankGeometry,
    bank: (f64, f64),
    strips: &BankStrips,
) -> Vec<Piece> {
    let mut pieces = Vec::new();
    if bank.0 <= 0.0 || bank.1 <= 0.0 {
        return pieces;
    }

    if let Some((rect, params)) = crate::chassis::plate_region(kind, bank) {
        if rect.width > 0.0 && rect.height > 0.0 {
            pieces.push(Piece::shaded(
                Rect::new(rect.x, rect.y, rect.width, rect.height),
                PieceParams::Plate(params),
                None,
            ));
        }
    }

    // The chassis's screws are drawn after its plate, so they sit on the
    // plate and under everything the bank draws.
    pieces.extend(crate::chassis::screws(kind, bank));

    if geometry.strip_width <= 0 || geometry.strip_height <= 0 {
        return pieces;
    }

    let plastic = plastic(cfg);

    let pager_rect = pager_rect(geometry, chassis, bank);
    let first = usize::from(strips.band.is_some());

    // The selector sits at the track's lane, inset by the bank's padding
    // top and bottom, and it is drawn before the rows: the carriage stands
    // beside a window, never over one.
    if strips.indicator == crate::ChannelIndicator::Pointer && strips.pointer_shown {
        let track = Rect::new(
            geometry.track_x as f64,
            geometry.bank_padding as f64,
            geometry.track_width as f64,
            (bank.1 - 2.0 * geometry.bank_padding as f64).max(0.0),
        );
        if track.width > 0.0 && track.height > 0.0 {
            let pager_mid = pager_rect.y + pager_rect.height / 2.0;
            let target = geometry.pointer_y(strips.current_row, first, pager_mid);
            let painting = crate::chassis::selector_track(
                kind,
                plastic,
                (track.width, track.height),
                target,
            );
            if !painting.is_empty() {
                pieces.push(Piece::painted(track, painting));
            }
        }
    }

    // The band first, at the first pitch, then the numbered rows under it.
    let rows = strips.band_row().into_iter().chain(strips.rows.iter().cloned());
    for (pitch, row) in rows.enumerate() {
        let strip = strip_rect(geometry, chassis, pitch);
        // The row's furniture fills it, to the column the window gave the
        // bank, which is narrower than the bank only in a window too narrow
        // for it.
        let row_rect = geometry.row_rect(pitch);
        let row_rect = Rect {
            width: (bank.0 - row_rect.x).max(0.0),
            ..row_rect
        };
        let display_rect = Rect::new(
            strip.x - row_rect.x,
            (row_rect.height - strip.height) / 2.0,
            strip.width,
            strip.height,
        );
        for mut piece in crate::chassis::row_furniture(
            kind,
            plastic,
            &row.numeral,
            (row_rect.width, row_rect.height),
            display_rect,
            row.current,
            lamp_color(cfg),
        ) {
            piece.rect.x += row_rect.x;
            piece.rect.y += row_rect.y;
            pieces.push(piece);
        }
        // Already decided by whoever built the page: the glow law lights
        // only the channel on the air, and the other two light every open
        // window because the mark is the selector's or the lever's.
        let bright = row.bright;
        match display {
            Display::Led(kit) => pieces.extend(led_piece(cfg, kit, geometry, strip, &row, bright)),
            Display::Tape(kit) => {
                // The well is fixed furniture and is drawn always; the tape
                // is only there when a channel is. So the chrome goes down
                // whatever the slot holds, and the label, when there is
                // one, lies in it.
                pieces.push(Piece::painted(strip, tape::well_chrome(strip)));
                pieces.extend(tape_piece(cfg, kit, strip, &row, bright));
            }
        }
    }

    // Last, and over everything: the pager is drawn as the final piece of
    // the bank.
    if pager_rect.width > 0.0 && pager_rect.height > 0.0 {
        for mut piece in crate::chassis::pager(
            kind,
            plastic,
            (pager_rect.width, pager_rect.height),
            strips.page_index,
            strips.page_count,
            cfg,
        ) {
            // The chassis build the pager in its own coordinates; the bank
            // is where it stands.
            piece.rect.x += pager_rect.x;
            piece.rect.y += pager_rect.y;
            pieces.push(piece);
        }
    }
    pieces
}

/// The colour the bank's lamps are lit in: the LED windows, the slide rule's
/// page window and the switchboard's lit well. It is [`font_color`], except
/// where that colour carries no light at all: black type gives white lamps.
/// A dark grey already lights its windows near-white once
/// [`led::window_colors`] normalises it to its peak, and black has no peak to
/// normalise, so without this the whole window -- lit, dim and panel --
/// would be black and an open channel's title unreadable.
pub fn lamp_color(cfg: &Config) -> Rgba {
    let font = font_color(cfg);
    if font.r.max(font.g).max(font.b) > 0.0 {
        font
    } else {
        Rgba::new(1.0, 1.0, 1.0, font.a)
    }
}

/// The appliance's plastic, which every piece of painted furniture takes its
/// shade from.
///
/// Three derived colours go in, not the profile's stored hex: the frame
/// colour through the shared hex parser, and the *mixed* font and background
/// colours that [`font_color`] and [`background_color`] compute.
/// `crt::params` tints the screen's own moulding with it.
pub fn plastic(cfg: &Config) -> Rgba {
    color::frame_base_color(
        color::str_to_color(cfg.raw_frame_color()),
        font_color(cfg),
        background_color(cfg),
        cfg.screen.ambient_light as f32,
    )
}

/// The derived background colour, the other half of the pair [`font_color`]
/// computes; see that function's doc for the whole derivation.
pub fn background_color(cfg: &Config) -> Rgba {
    let saturated = color::mix(
        color::str_to_color(&cfg.screen.font_color),
        color::str_to_color("#FFFFFF"),
        cfg.screen.saturation_color as f32 * 0.5,
    );
    let background = color::str_to_color(&cfg.screen.background_color);
    color::mix(
        saturated,
        background,
        0.7 + cfg.screen.contrast as f32 * 0.3,
    )
}

/// Whether the screen draws its type as ink on paper rather than as light
/// on a dark tube: its glass lighter than its type, with colour kept
/// (`chroma_color` above zero). Such a screen shows a program's colours as
/// themselves on its own paper, as a light terminal does; a light screen
/// with no chroma, like E-Ink, keeps to one ink.
pub fn ink_on_paper(cfg: &Config) -> bool {
    let grey = |c: Rgba| term::color::grey([c.r, c.g, c.b, c.a]);
    cfg.screen.chroma_color > 0.0 && grey(background_color(cfg)) > grey(font_color(cfg))
}

/// One LED window, glyph raster through shader uniforms, end to end.
fn led_piece(
    cfg: &Config,
    kit: &LedMetrics,
    geometry: &BankGeometry,
    strip: Rect,
    row: &StripRow,
    bright: bool,
) -> Option<Piece> {
    // The count the strip was measured at, not the count the settings ask
    // for: in a window too narrow for the configured bank the two part
    // company, and the lamps belong to the width beside them.
    let characters = geometry.characters.max(0) as u32;
    let lamp_cell_width = kit.lamp_cell_width.max(1) as u32;
    let lamp_cell_height = kit.lamp_cell_height.max(1) as u32;
    let pad_cells_y = geometry.pad_cells_y.max(0) as u32;
    // The kit's own side pad, which the strip's width was measured with.
    let side_pad_cells = kit.side_pad_cells.max(0) as u32;
    let grid = led::grid_size(
        lamp_cell_width,
        lamp_cell_height,
        characters,
        side_pad_cells,
        side_pad_cells,
        pad_cells_y,
    );

    let entry = term::fonts::font_by_name_or(
        &cfg.chassis.bank_font_name,
        crate::font_source(cfg),
        led::DEFAULT_LED_FONT_NAME,
    )?;
    let shown = led::visible_text(
        &row.title,
        row.open,
        characters as usize,
        row.marquee as usize,
    );
    // The top band splits the vertical pad in half, rounded down.
    let source = led_grid(
        entry.data(),
        entry.pixel_size,
        shown,
        lamp_cell_width,
        grid,
        side_pad_cells,
        pad_cells_y / 2,
    );

    // Both margins are struck from the strip's *height*, and the drawn
    // rectangle stands proud of the strip by them on every side.
    let (spill_x, spill_y) = led::spill_margins(strip.height);
    let (spill_x, spill_y) = (spill_x as f64, spill_y as f64);
    let grown = Rect::new(
        strip.x - spill_x,
        strip.y - spill_y,
        strip.width + 2.0 * spill_x,
        strip.height + 2.0 * spill_y,
    );

    let colors = if row.ghost {
        led::ghost_colors(lamp_color(cfg))
    } else {
        led::window_colors(lamp_color(cfg), row.open, bright)
    };
    Some(Piece::shaded(
        grown,
        PieceParams::Led(led_params(
            grid,
            colors,
            led::glow(bright),
            led::spill_strength(row.open && !row.ghost, bright),
            (spill_x, spill_y),
            (grown.width, grown.height),
        )),
        Some(source),
    ))
}

/// One tape label: the well plus the stamped label inside it.
///
/// The well's gradient floor around the label is a vector rectangle, not a
/// pass; see this module's doc on where that line runs.
fn tape_piece(
    cfg: &Config,
    kit: &TapeMetrics,
    strip: Rect,
    row: &StripRow,
    _bright: bool,
) -> Option<Piece> {
    /// The label's inset inside the well.
    const WELL_INSET: f64 = 3.0;

    // The chassis's own face, the one `tape_metrics` measured the wheel from,
    // so the stamp and the spacing it was cut for agree.
    let entry = term::fonts::font_by_name_or(
        &cfg.chassis.bank_font_name,
        crate::font_source(cfg),
        tape::FONT_NAME,
    )?;
    let label_h = (strip.height - 2.0 * WELL_INSET).max(1.0);
    let letter_scale = tape::letter_scale(label_h);
    let raster_size = tape::raster_size(label_h, letter_scale);

    // A dark slot shows blank tape, which is a label with no glyph box
    // rather than no label: the stamp still runs over an empty slot.
    let characters = kit.min_characters.max(0) as usize;
    let shown =
        tape::visible_text(&row.title, row.open, characters, row.marquee as usize).to_uppercase();
    let raster = term::fonts::led::led_text_image(entry.data(), raster_size, &shown);
    let (glyph_w, glyph_h) = raster
        .as_ref()
        .map(|r| (r.width as f64 / 2.0, r.height as f64 / 2.0))
        .unwrap_or((0.0, 0.0));
    let label_w = tape::tape_label_implicit_width(glyph_w, tape::END_PAD as f64).max(1) as f64;
    let rect = Rect::new(strip.x + WELL_INSET, strip.y + WELL_INSET, label_w, label_h);
    let glyph_rect = tape::glyph_rect_px(label_w, label_h, glyph_w, glyph_h);
    let source = raster.map(|r| Raster {
        width: r.width,
        height: r.height,
        rgba: raster::to_rgba8(&r).into(),
    });
    let mut params = tape_params((label_w, label_h), glyph_rect);
    if row.ghost {
        // Tape is not lit, so a ghost's letters fade into the tape instead.
        let faded = crate::color::mix(tape::tape_color(), tape::letter_color(), 0.35);
        params.letter_color = [faded.r, faded.g, faded.b, faded.a];
    }
    Some(Piece::shaded(
        rect,
        PieceParams::Tape(params),
        // A blank tape has no glyph raster at all; the pass samples nothing
        // inside a zero-area glyph box, so a 1x1 dark texel is enough to bind.
        Some(source.unwrap_or(Raster {
            width: 1,
            height: 1,
            rgba: vec![0, 0, 0, 0].into(),
        })),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{paint::Op, Chassis};

    /// The lamp uniforms of a piece the caller knows is an LED window.
    fn led_of(p: &Piece) -> LedMetalParams {
        match p.params {
            Some(PieceParams::Led(led)) => led,
            other => panic!("not an LED window: {other:?}"),
        }
    }

    #[test]
    fn a_press_lands_in_the_window_it_was_drawn_in() {
        let cfg = Config::default();
        let chassis = Chassis::from_config(&cfg, 1024.0, 768.0).unwrap();
        let rows = chassis.geometry().rows_visible(768, chassis.pager_height()).unwrap() as usize;
        let page = BankStrips::cold_start(rows);
        let g = chassis.geometry();
        let metrics = crate::chassis_metrics(cfg.chassis.name.drawn().unwrap());

        // The rectangle the hit test uses is the one the drawing used, which is
        // the whole point of sharing `strip_rect`: a press in the middle of the
        // third window is the third row and nothing else.
        let third = strip_rect(g, &metrics, 2);
        let mid = |r: Rect| (r.x + r.width / 2.0, r.y + r.height / 2.0);
        let (x, y) = mid(third);
        assert_eq!(chassis.strip_at(&page, x, y), Some(StripHit::Row(2)));
        let corner = chassis.strip_at(&page, third.x, third.y);
        assert_eq!(corner, Some(StripHit::Row(2)));

        // The numeral lane to the left of the windows is plate, and a row
        // carries no press area of its own there.
        assert_eq!(chassis.strip_at(&page, third.x - 1.0, y), None);
        // ...and so is the air between two rows, where the pitch exceeds the
        // window's own height.
        let fourth = strip_rect(g, &metrics, 3);
        assert!(fourth.y > third.y + third.height);
        assert_eq!(chassis.strip_at(&page, x, third.y + third.height), None);
        // A row past the page's last engraved key is nobody's.
        assert_eq!(
            chassis.strip_at(&page, x, mid(strip_rect(g, &metrics, rows)).1),
            None
        );
        // A band takes the first pitch, a window like the rows' under it.
        let page = BankStrips { band: Some("tmux -CC # @host".into()), ..page };
        let band = strip_rect(g, &metrics, 0);
        assert_eq!(chassis.strip_at(&page, x, mid(band).1), Some(StripHit::Band));
        assert_eq!(chassis.strip_at(&page, x, y), Some(StripHit::Row(1)));
    }

    /// A press in the pager's left half is PREV and the right half NEXT on
    /// the annunciator; a chassis with a counter between its keys reads thirds.
    #[test]
    fn a_press_on_the_pagers_ends_walks_the_pages() {
        let cfg = Config::default();
        let chassis = Chassis::from_config(&cfg, 1024.0, 768.0).unwrap();
        let bank = (chassis.layout().bank.width, chassis.layout().bank.height);
        let pager = pager_rect(chassis.geometry(), &crate::chassis_metrics(cfg.chassis.name.drawn().unwrap()), bank);
        let y = pager.y + pager.height / 2.0;
        assert_eq!(chassis.pager_at(pager.x + pager.width / 6.0, y), Some(-1));
        assert_eq!(chassis.pager_at(pager.x + pager.width * 5.0 / 6.0, y), Some(1));
        assert_eq!(chassis.pager_at(pager.x + pager.width / 2.0 - 1.0, y), Some(-1));
        assert_eq!(chassis.pager_at(pager.x + pager.width / 2.0, y), Some(1));
        let mut counter = cfg.clone();
        counter.chassis.name = config::ChassisName::SlideRule;
        let slide = Chassis::from_config(&counter, 1024.0, 768.0).unwrap();
        let bank = (slide.layout().bank.width, slide.layout().bank.height);
        let rail = pager_rect(slide.geometry(), &crate::chassis_metrics(counter.chassis.name.drawn().unwrap()), bank);
        let mid = (rail.x + rail.width / 2.0, rail.y + rail.height / 2.0);
        assert_eq!(slide.pager_at(mid.0, mid.1), None);
        // Above the pager are the rows, whose press is `strip_at`'s.
        assert_eq!(chassis.pager_at(pager.x + pager.width / 6.0, pager.y - 1.0), None);
        // Off the pager's own edges, and on a bank folded away.
        assert_eq!(chassis.pager_at(pager.x - 1.0, y), None);
        let mut folded = Chassis::from_config(&cfg, 1024.0, 768.0).unwrap();
        folded.set_folded(true);
        assert_eq!(folded.pager_at(pager.x + 1.0, y), None);
    }

    /// The annunciator's keys stand level with its lower screws and just
    /// inboard of them, the labels beside them where a lane is wide enough
    /// and on a line over them where it is not.
    #[test]
    fn the_pager_keys_sit_between_the_lower_screws() {
        for (characters, height) in [(37, 57.0), (12, 73.0)] {
            let mut cfg = Config::default();
            cfg.general.led_characters = characters;
            let chassis = Chassis::from_config(&cfg, 1400.0, 900.0).unwrap();
            let bank = (chassis.layout().bank.width, chassis.layout().bank.height);
            let pager = pager_rect(chassis.geometry(), &crate::chassis_metrics(cfg.chassis.name.drawn().unwrap()), bank);
            assert_eq!(pager.height, height, "{characters} characters");

            // Keys 40 tall, 49 in from the lane's ends.
            let screws = crate::chassis::screws(cfg.chassis.name.drawn().unwrap(), bank);
            let (left, right) = (screws[2].rect, screws[3].rect);
            let key_y = pager.y + pager.height - 57.0 + 26.0;
            assert_eq!(key_y, left.y + left.height / 2.0);
            assert!(pager.x + 49.0 > left.x + left.width);
            assert!(pager.x + pager.width - 49.0 < right.x);
            assert_eq!(chassis.pager_at(pager.x + 49.0, key_y), Some(-1));
            assert_eq!(chassis.pager_at(pager.x + pager.width - 50.0, key_y), Some(1));
        }
    }

    #[test]
    fn the_shipped_appliance_puts_a_plate_and_a_strip_per_row_on_the_casting() {
        let cfg = Config::default();
        let chassis = Chassis::from_config(&cfg, 1024.0, 768.0).unwrap();
        let rows = chassis.geometry().rows_visible(768, chassis.pager_height()).unwrap();
        // With the annunciator's pager labelled over its keys in a lane this
        // narrow, 73px: floor((768 - 61 - 8 - 73) / 45) = floor(626/45) = 13.
        assert_eq!(rows, 13);

        let pieces = chassis.furniture(&BankStrips::cold_start(rows as usize));
        // Item order, top to bottom: the plate, the chassis's four screws
        // over it, then one row's furniture and one row's window per
        // engraved key, then the pager.
        assert_eq!(pieces.len(), 1 + 4 + 2 * rows as usize + 1);
        assert_eq!(pieces[0].pass, Pass::Plate);
        // The annunciator's plate: 8px left margin, 2px top margin, no
        // right margin, 8px bottom margin, over a 205px bank.
        assert_eq!(pieces[0].rect, Rect::new(8.0, 2.0, 197.0, 758.0));
        assert!(pieces[0].source.is_none());

        // Four 28px screws, two at the plate's head and two 25px off its
        // foot, the right pair pinned to the chassis's right edge so a
        // narrower window keeps them.
        for p in &pieces[1..5] {
            assert_eq!(p.pass, Pass::Painted);
            assert_eq!((p.rect.width, p.rect.height), (28.0, 28.0));
        }
        assert_eq!((pieces[1].rect.x, pieces[1].rect.y), (18.0, 16.0));
        assert_eq!(pieces[2].rect.x, 205.0 - 12.0 - 28.0);
        assert_eq!(pieces[3].rect.y, 768.0 - 25.0 - 28.0);

        let row_piece = |i: usize| &pieces[5 + 2 * i];
        let strip_piece = |i: usize| &pieces[6 + 2 * i];

        // Every row is furniture then an LED window, and only the first one is
        // powered.
        for i in 0..rows as usize {
            assert_eq!(row_piece(i).pass, Pass::Painted);
            assert!(row_piece(i).paint.is_some());
            assert_eq!(strip_piece(i).pass, Pass::LedMatrix);
            assert!(strip_piece(i).source.is_some());
        }
        let spill = |p: &Piece| led_of(p).spill_strength;
        assert_eq!(spill(strip_piece(0)), 1.0); // powered and bright
        assert_eq!(spill(strip_piece(1)), 0.0); // dark

        // The strip stands past the numeral lane, the row pitch is the
        // chassis's, and the drawn rectangle is the strip grown by its spill
        // margins.
        let g = chassis.geometry();
        let strip_x = (g.content_x + 46 + 16) as f64;
        let (sx, sy) = led::spill_margins(g.strip_height as f64);
        assert_eq!(strip_piece(0).rect.x, strip_x - sx as f64);
        assert_eq!(
            strip_piece(0).rect.width,
            g.strip_width as f64 + 2.0 * sx as f64
        );
        assert_eq!(
            strip_piece(1).rect.y - strip_piece(0).rect.y,
            g.row_height as f64 + g.row_spacing
        );
        // The strip's right edge is the bank less the chassis's right padding.
        assert_eq!(strip_x + g.strip_width as f64, 205.0 - 14.0);
        // ...and the grown rectangle overhangs the bank on purpose: the
        // spill is light thrown on the plate, and the plate runs on.
        assert!(strip_piece(0).rect.y - sy as f64 <= 61.0);

        // The row's furniture covers the content lane at the row's own pitch,
        // and the window it paints its moulding around is the one the strip
        // was drawn in: the same sharing `strip_rect` gives the hit test.
        let furniture = row_piece(0);
        assert_eq!(furniture.rect.x, g.content_x as f64);
        assert_eq!(furniture.rect.width, 205.0 - g.content_x as f64);
        assert_eq!(furniture.rect.height, g.row_height as f64);
        assert_eq!(
            row_piece(1).rect.y - furniture.rect.y,
            g.row_height as f64 + g.row_spacing
        );

        // The pager stands last, in the content lane, its own height above
        // the chassis's bottom padding.
        let pager = pieces.last().unwrap();
        assert_eq!(pager.pass, Pass::Painted);
        assert_eq!(pager.rect.x, g.content_x as f64);
        assert_eq!(pager.rect.height, 73.0);
        assert_eq!(pager.rect.y + 73.0, 768.0 - 8.0);

        // A band is furniture and a window more, and the rows stand under it.
        let banded = BankStrips { band: Some("user@host".into()), ..BankStrips::cold_start(3) };
        let banded = chassis.furniture(&banded);
        assert_eq!(banded.len(), 1 + 4 + 2 + 2 * 3 + 1);
        assert_eq!(banded[6].rect, strip_piece(0).rect);
        assert_eq!(banded[8].rect, strip_piece(1).rect);
    }

    #[test]
    fn the_switchboard_has_no_plate_and_stamps_tape() {
        let mut cfg = Config::default();
        cfg.chassis.name = config::ChassisName::Switchboard;
        cfg.chassis.channel_display = config::ChannelDisplay::Tape;
        cfg.chassis.channel_indicator = config::ChannelIndicator::Switch;
        let chassis = Chassis::from_config(&cfg, 1024.0, 768.0).unwrap();
        let pieces = chassis.furniture(&BankStrips::cold_start(3));
        // The switchboard chassis has no plate region and no screws on the
        // casting at all, so the first piece is already a row. This
        // chassis's row is four of them, because its plate is a `plate_metal`
        // pass under painted rivets, well and numeral, and the tape kit lays a
        // painted well under its stamped label.
        assert_eq!(
            pieces[..4].iter().map(|p| p.pass).collect::<Vec<_>>(),
            vec![Pass::Plate, Pass::Painted, Pass::Painted, Pass::TapeLabel]
        );
        // Under the switch law every open window is bright, so the one open
        // slot's brightness is not what tells the laws apart. The geometry
        // is: the label is inset 3px inside the well at both ends.
        assert_eq!(
            pieces[3].rect.height,
            chassis.geometry().strip_height as f64 - 6.0
        );
        // ...and the well the label lies in is the whole strip, drawn
        // whether a channel is there or not.
        assert_eq!(
            pieces[2].rect.height,
            chassis.geometry().strip_height as f64
        );

        // The rail across the bank's foot follows the three rows.
        let pager: Vec<Pass> = pieces[12..].iter().map(|p| p.pass).collect();
        assert_eq!(pager[0], Pass::Plate, "the pager's rail plate");
        assert!(pager.contains(&Pass::Painted));

        // A band's plate is stamped with its name and throws no lever, whose
        // retaining screw is a row's one arc.
        let banded = BankStrips { band: Some("user@host".into()), ..BankStrips::cold_start(1) };
        let banded = chassis.furniture(&banded);
        let arc = |p: &Piece| p.paint.iter().flat_map(|p| &p.ops).any(|o| matches!(o, Op::Arc(_)));
        assert!(!arc(&banded[1]) && arc(&pieces[1]));
    }

    #[test]
    fn the_slide_rule_screws_its_rail_over_the_casting() {
        let mut cfg = Config::default();
        cfg.chassis.name = config::ChassisName::SlideRule;
        let chassis = Chassis::from_config(&cfg, 1024.0, 768.0).unwrap();
        let pieces = chassis.furniture(&BankStrips::cold_start(2));
        assert_eq!(pieces[0].pass, Pass::Plate);
        // x 29, width 41, inset 29 top and bottom: the rail, which is this
        // chassis's plate region.
        assert_eq!(pieces[0].rect, Rect::new(29.0, 29.0, 41.0, 768.0 - 58.0));
    }

    /// The done-test's per-piece readback for the slide rule's page counter
    /// lamps (`chassis::slide_rule::counter_lamps`): a second display-kit
    /// instance mounts behind the page window, at a two-character,
    /// no-padding, throttled-spill configuration.
    #[test]
    fn the_slide_rule_pagers_counter_lamps_burn_the_page_number() {
        let mut cfg = Config::default();
        cfg.chassis.name = config::ChassisName::SlideRule;
        let chassis = Chassis::from_config(&cfg, 1024.0, 768.0).unwrap();
        let rows = chassis.geometry().rows_visible(768, chassis.pager_height()).unwrap();
        let mut strips = BankStrips::cold_start(rows as usize);
        strips.page_count = 3;
        strips.page_index = 0; // "01"
        let pieces = chassis.furniture(&strips);
        // `bank_pieces`'s own doc: "Last, and over everything": the pager,
        // and within it the counter lamps are the last thing this chassis's
        // own `pager` pushes.
        let counter = pieces.last().expect("a pager");
        assert_eq!(counter.pass, Pass::LedMatrix);
        let source = counter.source.as_ref().expect("a lamp raster");
        assert!(
            source.rgba.iter().any(|&b| b > 0),
            "no glyph struck for the page label"
        );

        let p = led_of(counter);
        // `characters: 2`, every pad at 0.
        let kit = crate::led_metrics(&cfg.chassis.bank_font_name, term::FontSource::Bundled);
        assert_eq!(p.grid_size[0], (kit.lamp_cell_width.max(1) * 2) as f32);
        assert_eq!(p.grid_size[1], kit.lamp_cell_height.max(1) as f32);
        // `spill_strength: 0.12`, unlike a channel window's own
        // `led::spill_strength`.
        assert_eq!(p.spill_strength, 0.12);
        // The counter's own `bright: false` binding.
        assert_eq!(p.glow, led::glow(false));

        // A different page turns different lamps: the raster is the label's
        // own, not a fixture.
        strips.page_index = 8; // "09"
        let turned = chassis.furniture(&strips);
        let turned_counter = turned.last().expect("a pager");
        assert_ne!(
            counter.source, turned_counter.source,
            "the counter lamps did not follow the page label"
        );
    }

    #[test]
    fn a_folded_bank_has_no_furniture() {
        let mut chassis = Chassis::from_config(&Config::default(), 1024.0, 768.0).unwrap();
        chassis.set_folded(true);
        assert!(chassis.furniture(&BankStrips::cold_start(12)).is_empty());
    }

    #[test]
    fn the_lamp_grid_lays_the_proven_raster_in_a_field_of_dark_ones() {
        let entry =
            term::fonts::font_by_name(led::DEFAULT_LED_FONT_NAME, term::fonts::FontSource::Bundled)
                .unwrap();
        let cell = 8;
        let grid = (cell * (12 + 2), 8 + 15);
        let r = led_grid(
            entry.data(),
            entry.pixel_size,
            "1",
            cell,
            grid,
            led::LED_SIDE_PAD_CELLS,
            15 / 2,
        );
        assert_eq!((r.width, r.height), grid);
        assert_eq!(r.rgba.len() as u32, grid.0 * grid.1 * 4);

        // The side pad column and the top band are unlit, whatever the glyph.
        let lit = |x: u32, y: u32| r.rgba[((y * grid.0 + x) * 4) as usize];
        for y in 0..grid.1 {
            for x in 0..cell {
                assert_eq!(lit(x, y), 0, "the left pad cell is lit at ({x},{y})");
            }
        }
        for y in 0..(15 / 2) {
            for x in 0..grid.0 {
                assert_eq!(lit(x, y), 0, "the top band is lit at ({x},{y})");
            }
        }
        // ...and the glyph itself did arrive, in the first character cell
        // past the pad.
        let glyph = term::fonts::led::led_text_image(entry.data(), entry.pixel_size, "1").unwrap();
        assert!(glyph.alpha.iter().any(|&a| a > 0));
        for y in 0..glyph.height {
            for x in 0..glyph.width {
                assert_eq!(
                    lit(x + cell, y + 15 / 2),
                    glyph.alpha[(y * glyph.width + x) as usize],
                    "the raster moved at ({x},{y})"
                );
            }
        }

        // Empty text is a field of unlit lamps, not an absent one.
        let dark = led_grid(
            entry.data(),
            entry.pixel_size,
            "",
            cell,
            grid,
            led::LED_SIDE_PAD_CELLS,
            7,
        );
        assert!(dark.rgba.iter().all(|&b| b == 0));
        assert_eq!(dark.rgba.len(), r.rgba.len());
    }

    #[test]
    fn the_lamps_are_struck_from_the_derived_font_colour_not_the_stored_hex() {
        // At the shipped contrast of 0.8 the stored "#ff8100" is a fifth
        // too bright, which is the whole reason this derivation exists.
        let cfg = Config::default();
        let stored = color::str_to_color(&cfg.screen.font_color);
        let derived = font_color(&cfg);
        assert_ne!(derived, stored);
        assert!(derived.r < stored.r);
        // The lamp law then normalises to full brightness, so the *lit*
        // colour is near the hue's peak either way; what moves is dim/panel.
        let a = led::window_colors(derived, true, true);
        let b = led::window_colors(stored, true, true);
        assert!((a.lit.r - b.lit.r).abs() < 1e-3);
    }

    #[test]
    fn black_type_lights_its_lamps_white() {
        // Sun SPARCstation's black on white at full contrast and no
        // saturation derives a font colour of pure black.
        let mut cfg = Config::default();
        cfg.screen.font_color = "#000000".to_string();
        cfg.screen.background_color = "#ffffff".to_string();
        cfg.screen.saturation_color = 0.0;
        cfg.screen.contrast = 1.0;
        assert_eq!(font_color(&cfg), Rgba::new(0.0, 0.0, 0.0, 1.0));
        let lamp = lamp_color(&cfg);
        assert_eq!(lamp, Rgba::new(1.0, 1.0, 1.0, 1.0));
        let lit = led::window_colors(lamp, true, true);
        assert_eq!(lit.lit, Rgba::new(1.0, 1.0, 1.0, 1.0));
        assert!(lit.lit.r > lit.dim.r && lit.dim.r > lit.panel.r && lit.panel.r > 0.0);
        assert!(led::ghost_colors(lamp).lit.r > 0.0);
        assert!(led::window_colors(lamp, true, false).lit.r > 0.0);
    }

    /// Light Mode is the one built-in screen of ink on paper: the other
    /// light ones keep no chroma, and every dark one is light on a tube.
    #[test]
    fn only_a_light_screen_that_keeps_colour_is_ink_on_paper() {
        let inked: Vec<String> = config::presets::screen_presets()
            .into_iter()
            .filter(|screen| {
                ink_on_paper(&Config {
                    screen: screen.clone(),
                    ..Config::default()
                })
            })
            .map(|screen| screen.name)
            .collect();
        assert_eq!(inked, ["Light Mode"]);
    }

    #[test]
    fn every_built_in_screen_lights_an_open_channel() {
        for screen in config::presets::screen_presets() {
            let mut cfg = Config::default();
            cfg.screen = screen.clone();
            let lit = led::window_colors(lamp_color(&cfg), true, true).lit;
            assert!(lit.r.max(lit.g).max(lit.b) > 0.5, "{}: {lit:?}", screen.name);
        }
    }
}
