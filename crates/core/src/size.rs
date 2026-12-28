//! Geometry: how a window's pixels become a grid of cells.
//!
//! Three quantities decide the grid, and they change independently:
//! the window's size in *physical* pixels, the display's scale factor
//! (DPR), and the cell size the font gives us in *logical* pixels. A DPR
//! change moves the middle one, and the face resolved at the new density
//! usually moves the cell's physical size with it, so the column count
//! changes without the window ever being resized. Keeping all three in
//! one type is what lets a DPR change and a resize run through the same
//! code path.

use rio_vt::crosswords::grid::Dimensions;
use rio_vt::crosswords::pos::Side;

/// The cell box a font hands us, in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CellSize {
    pub width: f32,
    pub height: f32,
}

impl CellSize {
    pub fn new(width: f32, height: f32) -> Self {
        Self { width, height }
    }
}

/// A grid geometry: cell counts plus the physical cell box behind them.
///
/// `rio-vt` asks for `Dimensions`, which is only the three counts. The
/// pixel fields ride along because the PTY's `TIOCSWINSZ` wants them too
/// (image protocols on the child's side read them), and because keeping
/// them together stops the two from drifting apart.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TermSize {
    cols: usize,
    rows: usize,
    /// Cell width in physical pixels.
    pub cell_width: u16,
    /// Cell height in physical pixels.
    pub cell_height: u16,
}

/// Below this a grid stops being a terminal; `sh` and `tput` misbehave
/// on a zero-column screen, and rio-vt's resize divides by these.
const MIN_COLS: usize = 2;
const MIN_ROWS: usize = 1;

/// The grid the window is never dragged under: the 80x24 an ANSI terminal
/// is specified in, and the size a curses program that never asks
/// `TIOCGWINSZ` draws for. [`Well::minimum`] turns it into the pixels
/// the window's minimum-size hint is set from.
pub const FLOOR_COLS: usize = 80;
pub const FLOOR_ROWS: usize = 24;

impl TermSize {
    /// Build directly from cell counts. Used by tests and by any caller
    /// that already knows the grid it wants.
    pub fn new(cols: usize, rows: usize, cell_width: u16, cell_height: u16) -> Self {
        Self {
            cols: cols.max(MIN_COLS),
            rows: rows.max(MIN_ROWS),
            cell_width: cell_width.max(1),
            cell_height: cell_height.max(1),
        }
    }

    pub fn cols(&self) -> usize {
        self.cols
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    /// The same grid `n` times as tall.
    pub fn taller(self, n: usize) -> Self {
        Self { rows: self.rows * n.max(1), ..self }
    }

    /// Total grid size in physical pixels, which is generally a little
    /// less than the window: the remainder of the division is padding
    /// the renderer distributes, not cells.
    pub fn pixel_size(&self) -> (u16, u16) {
        (
            (self.cols as u16).saturating_mul(self.cell_width),
            (self.rows as u16).saturating_mul(self.cell_height),
        )
    }

    /// The column a point `x` physical pixels from the grid's left edge falls
    /// in, and which half of that column it is on.
    ///
    /// The inverse of the placement the renderer draws with. It lives here
    /// because this type holds what it needs, the column count and the
    /// physical cell box, and because the caller has already taken the point
    /// out of the window and into the grid.
    ///
    /// The side names the seam between two columns, which is what the rio
    /// selection model anchors on: a drag begun on the right half of a
    /// character leaves that character behind. It is read from the unclamped
    /// point, so a press beyond the last column still reports which way it
    /// was heading.
    pub fn column_side_at(&self, x: f64) -> (usize, Side) {
        let cell = f64::from(self.cell_width).max(1.0);
        let last = self.cols.saturating_sub(1) as f64;
        let column = (x / cell).floor().clamp(0.0, last) as usize;
        let side = if (x / cell).fract() >= 0.5 {
            Side::Right
        } else {
            Side::Left
        };
        (column, side)
    }
}

impl Dimensions for TermSize {
    fn total_lines(&self) -> usize {
        self.rows
    }
    fn screen_lines(&self) -> usize {
        self.rows
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

/// The well, the rectangle of the window the glass is drawn in: physical
/// pixels, the scale factor winit reports, and the font's logical cell.
///
/// This is the type the app mutates on `Resized` and on
/// `ScaleFactorChanged`; `term_size()` is the single place either event
/// turns into a grid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Well {
    /// Width in physical pixels.
    pub width: u32,
    /// Height in physical pixels.
    pub height: u32,
    /// Device pixel ratio. It moves only through
    /// [`Well::set_scale_factor`], which moves `cell` with it.
    scale_factor: f64,
    /// Cell box in logical pixels.
    pub cell: CellSize,
    /// The grid's inset from each edge of the glass, in logical pixels as
    /// `app::settings::distortion_margin` gives it, like `cell`; the scale
    /// factor is applied where the grid is divided. Zero, where a bare
    /// [`Well::new`] leaves it, insets nothing.
    pub margin: f64,
    /// How far the frame stands over the well's edge, as the fraction the
    /// shader's `FrameSize` and the pointer's `DistortionParams::frame_size`
    /// carry (`app::settings::frame_size` gives it): the frame covers
    /// `frame_size / (1 + 2 * frame_size)` of the well on each side, and the
    /// glass it leaves is what the grid is counted from. Zero, where a bare
    /// [`Well::new`] leaves it, covers nothing.
    pub frame_size: f64,
    /// Whole columns of the glass set aside at the grid's left, which the
    /// session does not get: [`Well::term_size`] is that many narrower and
    /// [`Well::minimum`] holds them beside the floor's grid, and the grid
    /// stands that far right of them ([`Well::aside_width`]). Zero sets none
    /// aside.
    pub aside_cols: usize,
    /// The sidebar's cell in physical pixels, or the terminal's cell when absent.
    pub aside_cell: Option<(u32, u32)>,
}

impl Well {
    pub fn new(width: u32, height: u32, scale_factor: f64, cell: CellSize) -> Self {
        Self {
            width,
            height,
            scale_factor,
            cell,
            margin: 0.0,
            frame_size: 0.0,
            aside_cols: 0,
            aside_cell: None,
        }
    }

    /// Device pixel ratio.
    pub fn scale_factor(&self) -> f64 {
        self.scale_factor
    }

    /// Stand on a display of `scale_factor`, keeping the physical cell.
    ///
    /// The atlas is rasterised in physical pixels, and a new density alone
    /// does not change it: the cell on the glass is the one it was until the
    /// face is resolved again, so the logical cell is restated to scale back
    /// to it. A face that resolves differently at the new density sets its
    /// own cell after this. One that resolves the same (a bitmap face whose
    /// integer magnification rounds the same on both displays) does not, and
    /// a cell left at its old logical size would divide the well into cells
    /// the glass does not draw.
    pub fn set_scale_factor(&mut self, scale_factor: f64) {
        let (width, height) = self.physical_cell();
        let scale = scale_factor.max(f64::EPSILON);
        self.scale_factor = scale_factor;
        self.cell = CellSize::new(
            (f64::from(width) / scale) as f32,
            (f64::from(height) / scale) as f32,
        );
    }

    /// The cell box in physical pixels: the logical cell scaled by DPR.
    ///
    /// Rounded, not truncated: at DPR 1.5 a 9-pixel cell is 13.5 physical
    /// pixels, and truncating biases every cell smaller, which compounds
    /// into an extra column or two across a wide window.
    pub fn physical_cell(&self) -> (u16, u16) {
        let w = (f64::from(self.cell.width) * self.scale_factor).round();
        let h = (f64::from(self.cell.height) * self.scale_factor).round();
        (w.max(1.0) as u16, h.max(1.0) as u16)
    }

    /// The grid this well holds: its pixels, less what the frame covers
    /// ([`Well::frame_size`]) and the margin ([`Well::margin`]) on every
    /// edge, divided by the physical cell, less the columns set aside
    /// ([`Well::aside_cols`]).
    ///
    /// The picture is drawn texel for pixel, so a cell is the same size
    /// inside a frame as outside one, and the frame's cover is counted in
    /// columns and rows. What the division leaves over is padding the
    /// renderer distributes, not cells.
    pub fn term_size(&self) -> TermSize {
        let (cw, ch) = self.physical_cell();
        let available_width = self.width.saturating_sub(self.inset(self.width));
        let available_height = self.height.saturating_sub(self.inset(self.height));
        TermSize::new(
            (available_width.saturating_sub(self.aside_width()) / u32::from(cw)) as usize,
            available_height as usize / ch as usize,
            cw,
            ch,
        )
    }

    pub fn aside_physical_cell(&self) -> (u32, u32) {
        self.aside_cell.unwrap_or_else(|| {
            let (width, height) = self.physical_cell();
            (u32::from(width), u32::from(height))
        })
    }

    pub fn aside_rows(&self) -> usize {
        (self.height.saturating_sub(self.inset(self.height)) / self.aside_physical_cell().1) as usize
    }

    pub fn aside_room(&self) -> usize {
        let floor = FLOOR_COLS as u32 * u32::from(self.physical_cell().0);
        let width = self.width.saturating_sub(self.inset(self.width));
        (width.saturating_sub(floor) / self.aside_physical_cell().0) as usize
    }

    /// The width of the columns set aside, in physical pixels.
    pub fn aside_width(&self) -> u32 {
        self.aside_cols as u32 * self.aside_physical_cell().0
    }

    /// Where the columns set aside begin, in physical pixels from the well's
    /// left. They and the grid the well holds ([`Well::term_size`]) are
    /// centred in it together. With a separate sidebar font, anchor the
    /// sidebar to the inset so dragging cannot shift its left edge as the
    /// terminal gains or loses columns of a different width.
    pub fn aside_left(&self) -> u32 {
        if self.aside_cell.is_some() {
            return self.inset(self.width).div_ceil(2);
        }
        let width = self.term_size().cols() as u32 * u32::from(self.physical_cell().0);
        self.width.saturating_sub(width + self.aside_width()) / 2
    }

    /// Where a grid `grid_width` physical pixels wide stands, from the
    /// well's left: centred in what the columns set aside leave it, at a
    /// whole pixel, since half a pixel would put every glyph between two
    /// of them, and never over those columns nor past the well's edge.
    /// The grid on the air may be another width than the one the well
    /// holds, a tmux pane's following a while after.
    ///
    /// The renderer draws the grid from here, and the pointer is read
    /// against the same pixel
    /// ([`crate::distortion::DistortionParams::grid_left`]).
    pub fn grid_left(&self, grid_width: u32) -> u32 {
        let aside = self.aside_width();
        let centred = (self.width + aside).saturating_sub(grid_width) / 2;
        if aside == 0 {
            centred
        } else {
            centred.max(self.aside_left() + aside)
        }
    }

    /// Where a grid `grid_height` physical pixels tall stands, from the
    /// well's top: centred at a whole pixel, and at the edge where the grid
    /// is the taller.
    pub fn grid_top(&self, grid_height: u32) -> u32 {
        self.height.saturating_sub(grid_height) / 2
    }

    /// The least well that holds [`FLOOR_COLS`] x [`FLOOR_ROWS`] cells
    /// beside the columns set aside, in physical pixels, each well it weighs
    /// carrying the frame `frame` gives a well of that size: a well of this
    /// size divides into that grid, and one pixel less on either axis does
    /// not.
    ///
    /// Found by search over the arithmetic [`Well::term_size`] divides by,
    /// because the frame over a well follows the well's own size, so the floor
    /// has no closed form. From the grid's bare cells it climbs each axis by the
    /// pixels it falls short, until both hold; then it steps down a pixel at
    /// a time on each axis while a pixel less still holds, until neither
    /// moves. Sizes only grow in the climb and the frame's width is bounded,
    /// so it ends.
    ///
    /// Physical rather than logical because that is the unit the division is
    /// exact in. The cell is rounded to whole physical pixels before anything
    /// is counted (`physical_cell`), and eighty of those rounded cells is not
    /// eighty logical cells scaled: at DPR 1.1 a 9-pixel cell is drawn 10
    /// physical pixels wide, so the eighty need 800 and the logical floor
    /// scaled would have promised 792 and delivered seventy-nine columns.
    pub fn minimum(&self, frame: impl Fn(&Well) -> f64) -> (u32, u32) {
        let (cw, ch) = self.physical_cell();
        let cols = FLOOR_COLS as u32 * u32::from(cw) + self.aside_width();
        let rows = FLOOR_ROWS as u32 * u32::from(ch);
        let rows = if self.aside_cols > 0 {
            rows.max(2 * self.aside_physical_cell().1)
        } else {
            rows
        };
        let framed = |width: u32, height: u32| {
            let mut well = Well {
                width,
                height,
                ..*self
            };
            well.frame_size = frame(&well);
            well
        };
        // The pixels each axis's glass, less the margin, falls short of the
        // floor's grid.
        let short = |well: &Well| {
            (
                cols.saturating_sub(well.width.saturating_sub(well.inset(well.width))),
                rows.saturating_sub(well.height.saturating_sub(well.inset(well.height))),
            )
        };

        let mut well = framed(cols, rows);
        loop {
            match short(&well) {
                (0, 0) => break,
                (w, h) => well = framed(well.width + w, well.height + h),
            }
        }
        loop {
            let climbed = (well.width, well.height);
            while well.width > 1 {
                let less = framed(well.width - 1, well.height);
                if short(&less) != (0, 0) {
                    break;
                }
                well = less;
            }
            while well.height > 1 {
                let less = framed(well.width, well.height - 1);
                if short(&less) != (0, 0) {
                    break;
                }
                well = less;
            }
            if (well.width, well.height) == climbed {
                return climbed;
            }
        }
    }

    /// What comes off both edges of an axis `length` physical pixels long:
    /// the frame's cover and the margin, in physical pixels. The two sides
    /// are rounded together, so under one frame size the count never falls as
    /// the well grows.
    fn inset(&self, length: u32) -> u32 {
        let cover = 2.0 * f64::from(length) * self.frame_size / (1.0 + 2.0 * self.frame_size);
        (2.0 * self.margin * self.scale_factor + cover).round().max(0.0) as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_divides_the_window_by_the_cell() {
        let v = Well::new(800, 480, 1.0, CellSize::new(10.0, 20.0));
        let s = v.term_size();
        assert_eq!((s.cols(), s.rows()), (80, 24));
        assert_eq!(s.pixel_size(), (800, 480));
    }

    #[test]
    fn a_column_comes_back_from_the_pixel_it_is_drawn_at() {
        // The renderer places column `col` at `col * cell_width`. Feeding
        // that x back has to name `col` again, or a press lands on a
        // different character than the one under the pointer.
        let s = TermSize::new(80, 24, 9, 18);
        for col in 0..s.cols() {
            let x = (col * 9) as f64;
            assert_eq!(s.column_side_at(x), (col, Side::Left), "column {col}");
            assert_eq!(s.column_side_at(x + 5.0), (col, Side::Right), "column {col}");
        }
        // A press past the last column belongs to the last column.
        assert_eq!(s.column_side_at(10_000.0).0, 79);
    }

    #[test]
    fn a_dpr_change_halves_the_grid_without_touching_the_window() {
        // Same window, twice the pixel density: cells are physically
        // twice as big, so half as many fit. This is the case that has
        // no `Resized` event behind it.
        let v = Well::new(800, 480, 1.0, CellSize::new(10.0, 20.0));
        let doubled = Well {
            scale_factor: 2.0,
            ..v
        };
        assert_eq!((v.term_size().cols(), v.term_size().rows()), (80, 24));
        assert_eq!(
            (doubled.term_size().cols(), doubled.term_size().rows()),
            (40, 12)
        );
    }

    #[test]
    fn a_new_scale_factor_keeps_the_cell_the_glass_draws() {
        // A 9x18 logical cell at DPR 1 is 9x18 physical, and a move to 1.25
        // with the atlas unchanged still draws 9x18: the grid divides the
        // well by that, not by the 11x23 the old logical cell would scale to.
        let mut v = Well::new(1000, 600, 1.0, CellSize::new(9.0, 18.0));
        v.set_scale_factor(1.25);
        assert_eq!(v.scale_factor(), 1.25);
        assert_eq!(v.physical_cell(), (9, 18));
        assert_eq!((v.term_size().cols(), v.term_size().rows()), (111, 33));
        for scale in [1.5, 1.1, 2.0, 1.0] {
            v.set_scale_factor(scale);
            assert_eq!(v.physical_cell(), (9, 18), "at {scale}");
        }
    }

    #[test]
    fn fractional_dpr_rounds_the_cell_rather_than_truncating() {
        let v = Well::new(800, 480, 1.5, CellSize::new(9.0, 20.0));
        // 9 * 1.5 = 13.5 -> 14, not 13.
        assert_eq!(v.physical_cell(), (14, 30));
        assert_eq!(v.term_size().cols(), 800 / 14);
    }

    #[test]
    fn the_frame_comes_off_each_axis_before_the_cell_divides_it() {
        // A frame of 0.05 covers 0.05 / 1.1 of the well on each side: 2 *
        // 1000 / 22 = 90.9 pixels off the width and 2 * 600 / 22 = 54.5 off
        // the height, rounded with the margin's 2 * 7.5 * 1.5 = 22.5, so
        // 1000 - 113 = 887 and 600 - 77 = 523 are divided by the 15x30 cell.
        let mut v = Well::new(1000, 600, 1.5, CellSize::new(10.0, 20.0));
        v.margin = 7.5;
        v.frame_size = 0.05;
        let s = v.term_size();
        assert_eq!((s.cols(), s.rows()), (59, 17));
        assert_eq!(s.cell_width, 15, "the cell is the cell, inside a frame or out");
        let bare = Well { frame_size: 0.0, ..v };
        assert_eq!((bare.term_size().cols(), bare.term_size().rows()), (65, 19));
    }

    #[test]
    fn the_well_minimum_is_the_least_well_holding_eighty_by_twenty_four() {
        // Every combination of a cell that rounds, a margin that is not a
        // whole number of pixels, and a frame that is none, a constant one or
        // one that follows the well's size as the chassis's law does: the
        // floor holds the grid, and a pixel off either axis, under the frame a
        // well of that size is given, loses a column or a row. That pair is
        // what makes it a floor rather than an estimate of one.
        let none = |_: &Well| 0.0;
        let constant = |_: &Well| 0.0371;
        let follows = |w: &Well| {
            let logical = 0.5 * (f64::from(w.width) + f64::from(w.height)) / w.scale_factor();
            (0.015 * 1024.0 / logical.max(1.0)).max(24.0 / logical.max(1.0))
        };
        let laws: [(&str, &dyn Fn(&Well) -> f64); 3] =
            [("none", &none), ("constant", &constant), ("follows", &follows)];
        for (name, law) in laws {
            for scale in [1.0, 1.25, 1.5, 2.0] {
                for cell in [(9.0, 20.0), (12.0, 28.0), (6.0, 13.0)] {
                    for margin in [0.0, 7.3, 8.966695551725909] {
                        let mut v = Well::new(0, 0, scale, CellSize::new(cell.0, cell.1));
                        v.margin = margin;
                        let (w, h) = v.minimum(law);
                        let framed = |width, height| {
                            let mut well = Well { width, height, ..v };
                            well.frame_size = law(&well);
                            well
                        };
                        let grid = framed(w, h).term_size();
                        assert_eq!(
                            (grid.cols(), grid.rows()),
                            (FLOOR_COLS, FLOOR_ROWS),
                            "at floor {w}x{h}, frame {name}, scale {scale}, cell {cell:?}, margin {margin}"
                        );
                        for narrower in [framed(w - 1, h), framed(w, h - 1)] {
                            let grid = narrower.term_size();
                            assert!(
                                grid.cols() < FLOOR_COLS || grid.rows() < FLOOR_ROWS,
                                "{}x{} still holds the floor grid under frame {name}",
                                narrower.width,
                                narrower.height
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_window_too_small_for_one_cell_still_yields_a_usable_grid() {
        let v = Well::new(4, 4, 1.0, CellSize::new(10.0, 20.0));
        let s = v.term_size();
        assert!(s.cols() >= MIN_COLS && s.rows() >= MIN_ROWS);
    }

    #[test]
    fn a_grid_stands_centred_at_a_whole_pixel_and_at_the_edge_when_it_is_the_larger() {
        let well = Well::new(1295, 786, 1.0, CellSize::new(10.0, 20.0));
        // An odd remainder of 95 pixels leaves the spare one at the right.
        assert_eq!((well.grid_left(1200), well.grid_top(704)), (47, 41));
        assert_eq!((well.grid_left(1295), well.grid_top(786)), (0, 0));
        assert_eq!((well.grid_left(1400), well.grid_top(800)), (0, 0));
    }

    #[test]
    fn columns_set_aside_come_off_the_grid_and_leave_its_rows() {
        let plain = Well::new(1000, 480, 1.0, CellSize::new(10.0, 20.0));
        let aside = Well { aside_cols: 16, ..plain };
        assert_eq!(aside.term_size().cols() + 16, plain.term_size().cols());
        assert_eq!(aside.term_size().rows(), plain.term_size().rows());
        assert_eq!(aside.aside_width(), 160);
    }

    #[test]
    fn the_columns_set_aside_begin_where_they_did_however_many_they_are() {
        // Odd leftovers of pixels, at a whole and a fractional density.
        for scale in [1.0, 1.5] {
            let mut well = Well::new(1447, 480, scale, CellSize::new(9.0, 20.0));
            well.margin = 7.3;
            let cell = u32::from(well.physical_cell().0);
            let held = u32::from(well.term_size().pixel_size().0);
            assert_eq!(well.grid_left(held), (1447 - held) / 2, "with none set aside a grid is centred");
            let left = Well { aside_cols: 12, ..well }.aside_left();
            for aside_cols in 12..40 {
                let well = Well { aside_cols, ..well };
                assert_eq!(well.aside_left(), left, "{aside_cols} at {scale}");
                let held = u32::from(well.term_size().pixel_size().0);
                assert_eq!(well.grid_left(held), left + well.aside_width(), "the grid begins where they end");
                assert_eq!(well.grid_left(held + 6 * cell), left + well.aside_width(), "a wider one no further left");
                assert_eq!(well.grid_left(held - 6 * cell), left + well.aside_width() + 3 * cell);
            }
        }
    }

    #[test]
    fn the_minimum_grows_by_the_columns_set_aside_and_still_holds_eighty() {
        for scale in [1.0, 1.5] {
            let mut plain = Well::new(0, 0, scale, CellSize::new(9.0, 20.0));
            plain.margin = 7.3;
            let aside = Well { aside_cols: 16, ..plain };
            let (plain_w, plain_h) = plain.minimum(|_| 0.0);
            let (w, h) = aside.minimum(|_| 0.0);
            assert_eq!(h, plain_h);
            assert_eq!(w, plain_w + 16 * u32::from(plain.physical_cell().0), "at {scale}");
            let at_floor = Well { width: w, height: h, ..aside };
            assert_eq!(at_floor.term_size().cols(), FLOOR_COLS, "at {scale}");
            let narrower = Well { width: w - 1, ..at_floor };
            assert!(narrower.term_size().cols() < FLOOR_COLS, "at {scale}");
        }
    }
}
