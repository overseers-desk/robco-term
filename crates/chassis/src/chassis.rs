//! The whole chassis as one object: the composition order from this crate's
//! module doc, held together so a host does not have to keep it straight.
//!
//! Everything under it is usable on its own: the geometry, the layout and the
//! seam are plain values and pure functions, and stay that way. This is the
//! assembled form, shaped so that a `app::window_host::Surface` implementation
//! forwards to it method for method and does no chassis arithmetic itself.
//!
//! # Wiring a `Surface` to it
//!
//! ```ignore
//! impl Surface for TerminalSurface {
//!     fn resized(&mut self, size: PhysicalSize<u32>) {
//!         let logical: LogicalSize<f64> = size.to_logical(self.scale_factor);
//!         self.chassis.resized(logical.width, logical.height);
//!         // ...the rest of the resize
//!     }
//!
//!     fn cursor_moved(&mut self, position: PhysicalPosition<f64>, _: ModifiersState) {
//!         let x = position.x / self.scale_factor;
//!         if let Some(update) = self.chassis.cursor_moved(x) {
//!             self.settings.set_led_characters(update.led_characters);
//!             let (width, minimum) = self.chassis.opening_bank();
//!             self.window_host.set_bank_width(width, minimum);
//!             self.window.set_cursor(CursorIcon::EwResize);
//!             return;
//!         }
//!         // ...the grid's own pointer handling
//!     }
//!
//!     fn mouse_pressed(&mut self, button: MouseButton, position: PhysicalPosition<f64>, _: ModifiersState) {
//!         let x = position.x / self.scale_factor;
//!         if button == MouseButton::Left && self.chassis.pointer_pressed(x) {
//!             return; // the press was the seam's
//!         }
//!         // ...the grid's own press handling
//!     }
//!
//!     fn mouse_released(&mut self, _: MouseButton, _: PhysicalPosition<f64>, _: ModifiersState) {
//!         self.chassis.pointer_released();
//!     }
//!
//!     fn focus_changed(&mut self, focused: bool) {
//!         if !focused {
//!             self.chassis.pointer_released();
//!         }
//!     }
//! }
//! ```
//!
//! # Which pixel
//!
//! Every measure in this crate is in the **logical** pixel, which winit
//! calls the logical pixel and other UI toolkits call the
//! device-independent pixel. The chassis' constants are read off mocks at 1x
//! (a 45 px row pitch, a 3 px shoulder, the 320 px the well is never given
//! less than), and on a 2x display each of them is drawn at twice the
//! physical size, because these coordinates are logical throughout.
//!
//! `app::window_host`'s `Surface` delivers physical pixels: `PhysicalSize`,
//! `PhysicalPosition`. So a host on a scaled display divides by the window's
//! scale factor on the way in. On the way out it does not have to: the
//! minimum-size hint is converted per window inside
//! `chassis::layout::min_inner_size_physical`, because a window host holds several
//! windows and they need not share a factor.
//! [`Chassis::bank_width_physical`] is the multiplication for the other
//! direction of the same question: the bank's footprint in device pixels, for
//! whoever draws it. On an unscaled display the factor is 1.0 and none of this
//! is visible, which is exactly why it is written down here.
//!
//! # Two obligations
//!
//! Neither is the chassis's to discharge. [`SeamUpdate::led_characters`] has
//! to reach the settings, because the seam is a settings edit and the
//! configuration file is the source of truth; and the bank the drag leaves
//! ([`Chassis::opening_bank`]) has to reach `WindowHost::set_bank_width`, because
//! the window host sizes the window opened next by it. The window's minimum-size
//! hint answers a different question -- the bank at its narrowest, from
//! [`Chassis::min_bank_width`], not the width a drag just landed -- and the
//! window host asks the window for it. The chassis updates its own copy of the
//! character count as it goes, so a settings reload that arrives later
//! carrying the same value is a no-op rather than a jump.
//!
//! # The three chassis
//!
//! One module per chassis:
//!
//! | module | appliance |
//! |---|---|
//! | [`annunciator`] | the amber appliance |
//! | [`slide_rule`] | the blue appliance |
//! | [`switchboard`] | the toggle-switch appliance |
//!
//! Each module holds two things for its chassis:
//!
//! - **Metrics**: every fixed measure as a Rust constant. This is the
//!   geometry/layout contract the bank furniture (row furniture, pager,
//!   selector track, handled elsewhere) is built against; keeping it
//!   here regardless of which later consumer reads which field is what
//!   keeps the contract in one place per chassis.
//! - **Plate regions**: where a chassis screws a `plate_metal` plate or rail
//!   over its casting, and that metal's fixed parameters, held as
//!   functions that build [`crate::params`]'s structs. The casting under
//!   the bank and the bezel over the well are not here: their fixed
//!   parameters are [`crate::frame::styles`]', which [`crate::frame`]
//!   turns into uniforms, and the field the casting continues the bezel's
//!   grain in is [`crate::layout::WindowLayout::chassis_field`].
//!
//! Each module also holds its chassis's **bank furniture** (row furniture,
//! pager, selector track, and where the chassis has them the chassis screw
//! placements) as [`crate::paint::Painting`]s and, where a chassis sinks a
//! `plate_metal` cap into one of them, as mixed piece lists.
//! [`row_furniture`], [`pager`], [`selector_track`] and [`screws`] below are
//! the per-chassis dispatchers `crate::furniture` builds its plan from.
//!
//! Three pieces of canvas furniture stay out, each named where it would
//! have gone: the slide rule's rail groove and its hinge bracket's own
//! weathered plate body (the three screws bolted through it are painted, at
//! their own measured bank coordinates, [`slide_rule::screw_places`]), and
//! the switchboard's lever throw -- the lever itself is painted at rest,
//! only its swing and easing overshoot stay unbuilt
//! ([`switchboard::row_furniture`]).

pub mod annunciator;
pub mod common;
pub mod slide_rule;
pub mod switchboard;

use crate::bank::BankGeometry;
use crate::frame::{self, ChassisStyle};
use crate::layout::WindowLayout;
use crate::metrics::{DisplayMetrics, LedMetrics, ChassisMetrics, TapeMetrics};
use crate::seam::{SeamContext, SeamCursor, SeamDrag};
use crate::{BankStrips, StripHit};
use config::Config;
use crate::color::Rgba;
use crate::furniture::Piece;
use crate::layout::Rect as PaintRect;
use crate::params::PlateMetalParams;
use crate::paint::Painting;
use common::Rect;

/// Which display kit the strips are cut from.
///
/// The kit is a measured value rather than a profile: the tape's one
/// character is an advance of Departure Mono at 20 px and the LED's is the
/// profile lamp font's cell. Keeping it a value is what lets every measure
/// under this module be tested with no font stack at all.
/// [`crate::display_kit`] is the one place a `Config` becomes one, and
/// [`Chassis::from_config`] the constructor that goes through it, so a host
/// with a profile and a window never handles a kit itself.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Display {
    Led(LedMetrics),
    Tape(TapeMetrics),
}

impl DisplayMetrics for Display {
    fn unit_width(&self) -> f64 {
        match self {
            Display::Led(d) => d.unit_width(),
            Display::Tape(d) => d.unit_width(),
        }
    }

    fn min_units(&self) -> i32 {
        match self {
            Display::Led(d) => d.min_units(),
            Display::Tape(d) => d.min_units(),
        }
    }

    fn width_for_units(&self, n: i32) -> i32 {
        match self {
            Display::Led(d) => d.width_for_units(n),
            Display::Tape(d) => d.width_for_units(n),
        }
    }

    fn height_for_pad_cells(&self, pad_cells: i32) -> i32 {
        match self {
            Display::Led(d) => d.height_for_pad_cells(pad_cells),
            Display::Tape(d) => d.height_for_pad_cells(pad_cells),
        }
    }

    fn pad_cells_for_hole(&self, hole_height: i32) -> i32 {
        match self {
            Display::Led(d) => d.pad_cells_for_hole(hole_height),
            Display::Tape(d) => d.pad_cells_for_hole(hole_height),
        }
    }
}

/// What a drag landed, and the two places it has to go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SeamUpdate {
    /// The new `general.led_characters`, for the settings.
    pub led_characters: i32,
    /// The new bank width in logical pixels, which sizes a window opened next
    /// (`app::window_host::WindowHost::set_bank_width`); the window host's windows need not
    /// share a scale factor, so each converts it for itself. Use
    /// [`Chassis::bank_width_physical`] for the other question: the bank's
    /// own footprint in device pixels, for drawing it.
    pub bank_width: u32,
}

/// What [`Chassis::furniture`] was last built from. Every argument
/// `furniture::bank_pieces` reads, so a key that matches means the pieces it
/// would return are the ones already in hand.
#[derive(Clone, Debug, PartialEq)]
struct FurnitureKey {
    cfg: Config,
    display: Display,
    chassis: ChassisMetrics,
    geometry: BankGeometry,
    bank: (f64, f64),
    strips: crate::BankStrips,
}

/// The assembled chassis.
#[derive(Clone, Debug)]
pub struct Chassis {
    cfg: Config,
    display: Display,
    chassis: ChassisMetrics,
    chassis_style: ChassisStyle,
    /// The drawn chassis this one is built as.
    kind: config::DrawnChassis,
    geometry: BankGeometry,
    layout: WindowLayout,
    well_minimum: (i32, i32),
    seam: SeamDrag,
    /// The bank folded away by a chord: the well takes the whole window
    /// and nothing of the bank is drawn, measured or hit, the same chassis
    /// standing around the glass. This window's runtime state, like
    /// fullscreen, and no setting: a reload leaves it where it is.
    folded: bool,
    /// The last furniture built and what it was built from. The bank is a
    /// nameplate over a column of channel windows: it changes when a channel
    /// does, or when the window is resized, and not on the twenty frames a
    /// second the glass's own flicker asks for, so every one of those frames
    /// would otherwise widen the same lamp grids and strike the same
    /// engraved lines to arrive back where it started.
    remembered: std::cell::RefCell<Option<(FurnitureKey, std::sync::Arc<[crate::Piece]>)>>,
}

impl Chassis {
    /// Build for a profile, a display kit and a window size in logical pixels
    /// (see the module doc on which pixel, and why it matters only on a scaled
    /// display).
    pub fn new(cfg: &Config, display: Display, width: f64, height: f64) -> Self {
        let kind = cfg.chassis.name.drawn().expect("a drawn chassis");
        let chassis = crate::chassis_metrics(kind);
        // A starting value: the bare tube's own floor, which stands until the
        // host has resolved a font and can say what a terminal grid costs it
        // (`set_well_minimum`). The bank is fitted against it from the first
        // measurement, so a window opened too narrow draws a narrowed bank on
        // its first frame rather than on its second.
        let well_minimum = (
            crate::layout::CRT_MINIMUM_WIDTH,
            crate::layout::MINIMUM_HEIGHT,
        );
        let geometry = Self::measure(cfg, &chassis, &display, width, f64::from(well_minimum.0));
        let layout =
            WindowLayout::new(width, height, Self::footprint(cfg.chassis.shown, &geometry));
        Chassis {
            cfg: cfg.clone(),
            display,
            chassis,
            chassis_style: crate::chassis_style(kind),
            kind,
            geometry,
            layout,
            well_minimum,
            seam: SeamDrag::new(),
            folded: false,
            remembered: std::cell::RefCell::new(None),
        }
    }

    /// Build for a profile alone, measuring the display kit off the font stack
    /// ([`crate::display_kit`]) rather than taking one.
    ///
    /// This is the constructor a host uses: it has a `Config` and a window, and
    /// no reason to know which display kit a chassis carries, both of them
    /// lettering the bank from the chassis's own face.
    pub fn from_config(cfg: &Config, width: f64, height: f64) -> Self {
        Chassis::new(cfg, crate::display_kit(cfg), width, height)
    }

    /// The bank's measures for this profile in a window this wide.
    ///
    /// Measured twice when the window cannot hold the configured strip: once
    /// at the count the settings ask for, because that is the count
    /// [`crate::seam::fitted_characters`] takes its delta from, and once more
    /// at the count the fit landed. Both are arithmetic over integers, with no
    /// font work and no allocation between them.
    ///
    /// The configured count is not touched. It stays in `cfg` as the user's
    /// wish, and the window gets what it has room for.
    fn measure(
        cfg: &Config,
        chassis: &ChassisMetrics,
        display: &Display,
        window_width: f64,
        well_minimum_width: f64,
    ) -> BankGeometry {
        let indicator = crate::channel_indicator(cfg);
        let configured = cfg.general.led_characters;
        let at_configured = BankGeometry::new(chassis, display, configured, indicator);
        let fitted = crate::seam::fitted_characters(
            &at_configured,
            configured,
            display.unit_width(),
            window_width,
            well_minimum_width,
        );
        if fitted == configured {
            at_configured
        } else {
            BankGeometry::new(chassis, display, fitted, indicator)
        }
    }

    /// The bank's footprint, zero when no bank stands. A hidden chassis, or
    /// a folded bank, is not a bank of no width; it is no bank, and the well
    /// takes the whole window.
    fn footprint(stands: bool, geometry: &BankGeometry) -> f64 {
        if stands {
            geometry.implicit_width as f64
        } else {
            0.0
        }
    }

    /// Whether a bank stands beside the well: the chassis is drawn and the
    /// bank is not folded. The one predicate every measure, draw and hit
    /// test of the bank turns on.
    fn bank_stands(&self) -> bool {
        self.cfg.chassis.shown && !self.folded
    }

    /// Fold the bank away, or bring it back at its configured count.
    /// Returns the bank's width as it now stands, as a settings reload
    /// does. With the chassis hidden there is no bank to fold, and
    /// the fold stays as it was, so a chassis shown later is not found
    /// folded by a key that showed nothing.
    pub fn set_folded(&mut self, folded: bool) -> u32 {
        if !self.cfg.chassis.shown {
            return self.bank_width();
        }
        self.folded = folded;
        self.remeasure();
        self.bank_width()
    }

    pub fn is_folded(&self) -> bool {
        self.folded
    }

    /// A settings reload, or a display kit re-measured after a font change.
    /// Returns the bank's width as it now stands.
    pub fn apply_settings(&mut self, cfg: &Config, display: Display) -> u32 {
        self.cfg = cfg.clone();
        self.display = display;
        self.kind = cfg.chassis.name.drawn().expect("a drawn chassis");
        self.chassis = crate::chassis_metrics(self.kind);
        self.chassis_style = crate::chassis_style(self.kind);
        self.remeasure();
        self.bank_width()
    }

    /// A settings reload, re-measuring the display kit from the new profile.
    /// The [`Chassis::from_config`] half of [`Chassis::apply_settings`], and
    /// the one a host that never handles a kit itself calls: a change of
    /// `chassis.bank_font_name` or of `chassis.channel_display` moves the cell
    /// the strips are cut from, so the kit has to be re-measured and not only
    /// re-applied.
    pub fn apply_config(&mut self, cfg: &Config) -> u32 {
        self.apply_settings(cfg, crate::display_kit(cfg))
    }

    /// The window changed size, in logical pixels. The well takes most of
    /// the difference, and the bank takes the rest: a window too narrow to
    /// hold the configured strip beside a terminal grid draws a narrower
    /// strip, down to the display's own least.
    pub fn resized(&mut self, width: f64, height: f64) {
        self.layout = WindowLayout::new(width, height, self.layout.bank.width);
        self.remeasure();
    }

    /// Re-derive the bank from the profile, the kit and the window as they
    /// all now stand.
    ///
    /// The window's width is recovered from the layout rather than passed in.
    /// `crt.right()` is the window's own right edge whatever the bank is
    /// doing, since the two rectangles are cut from it and meet at the seam.
    fn remeasure(&mut self) {
        // A bank that no longer stands has no seam to hold or to hover, so a
        // drag under way as it folds or hides ends here, and the cursor it
        // claimed is let go: the hand's later motions are the grid's, and
        // write no count for a bank nobody can see.
        if !self.bank_stands() {
            self.seam.bank_gone();
        }
        let window_width = self.layout.crt.right();
        self.geometry = Self::measure(
            &self.cfg,
            &self.chassis,
            &self.display,
            window_width,
            f64::from(self.well_minimum.0),
        );
        self.layout = WindowLayout::new(
            window_width,
            self.layout.bank.height,
            Self::footprint(self.bank_stands(), &self.geometry),
        );
    }

    /// The bank's footprint in logical pixels.
    pub fn bank_width(&self) -> u32 {
        self.layout.bank.width.max(0.0) as u32
    }

    /// The bank's footprint in physical pixels, which is the unit
    /// `Window::set_min_inner_size` measures a `Size::Physical` in.
    pub fn bank_width_physical(&self, scale_factor: f64) -> u32 {
        (self.layout.bank.width.max(0.0) * scale_factor.max(0.0)).round() as u32
    }

    /// The least screen the well is ever given, in logical pixels.
    ///
    /// The host sets it, because the measure is the host's: the well holds a
    /// terminal grid and only the host knows what its font charges for one.
    /// The seam's travel and the window's minimum-size hint are then the same
    /// number seen from two sides, which is why it is held here rather than
    /// asked for at each of the two.
    pub fn set_well_minimum(&mut self, width: i32, height: i32) {
        if self.well_minimum == (width, height) {
            return;
        }
        self.well_minimum = (width, height);
        // The floor is one of the fit's three inputs, and it moves with the
        // font rather than with the window, so a font that grew mid-session
        // narrows the bank with no resize behind it.
        self.remeasure();
    }

    /// The floor as it now stands.
    pub fn well_minimum(&self) -> (i32, i32) {
        self.well_minimum
    }

    /// The count the settings ask for, whatever the window has room to draw.
    ///
    /// The bank on screen is [`BankGeometry::characters`]; the two are the
    /// same number in any window with room for the strip.
    pub fn configured_characters(&self) -> i32 {
        self.cfg.general.led_characters
    }

    /// The narrowest this bank is ever drawn: its footprint at the display's
    /// own least strip, or at the configured count when that is narrower
    /// still, since the fit does not widen.
    ///
    /// This is the bank term of the window's minimum-size hint. The hint is a
    /// constraint on the window's width, so it cannot be a function of the
    /// window's width: a hint that rose as the bank widened would chase a
    /// window the user had narrowed, `WindowHost` growing the window to meet a
    /// hint it had just raised.
    pub fn min_bank_width(&self) -> u32 {
        if !self.bank_stands() {
            return 0;
        }
        self.least_bank_width()
    }

    /// The bank a window opened next stands with, in logical pixels: its
    /// width at this window's fit, and its least. A new window opens with its
    /// bank whatever this one's fold, so the fold does not enter; with the
    /// chassis hidden no window has a bank, and both are zero.
    ///
    /// This is what `app::window_host::WindowHost::set_bank_width` takes. The window's
    /// own minimum-size hint is [`Chassis::min_bank_width`], which a fold
    /// does take down.
    pub fn opening_bank(&self) -> (u32, u32) {
        if !self.cfg.chassis.shown {
            return (0, 0);
        }
        (
            self.geometry.implicit_width.max(0) as u32,
            self.least_bank_width(),
        )
    }

    /// [`Chassis::min_bank_width`] for a bank that stands, whether or not
    /// this one does.
    fn least_bank_width(&self) -> u32 {
        let least = self
            .configured_characters()
            .min(self.geometry.min_units)
            .max(0);
        BankGeometry::new(
            &self.chassis,
            &self.display,
            least,
            crate::channel_indicator(&self.cfg),
        )
        .implicit_width
        .max(0) as u32
    }

    /// The window's least inner size: the bank at its narrowest beside a well
    /// at its floor, in logical pixels.
    pub fn min_inner_size(&self) -> (i32, i32) {
        crate::layout::min_inner_size(self.min_bank_width() as i32, self.well_minimum)
    }

    pub fn geometry(&self) -> &BankGeometry {
        &self.geometry
    }

    pub fn layout(&self) -> &WindowLayout {
        &self.layout
    }

    /// Whether a bank is drawn at all: the chassis shown and the bank
    /// unfolded. The bezel is not this question; it reads the profile.
    pub fn is_shown(&self) -> bool {
        self.bank_stands()
    }

    /// The parameter block for the casting under the bank column.
    pub fn chassis_params(&self) -> crate::params::ChassisMetalParams {
        frame::chassis_params(&self.chassis_style, &self.chassis, &self.layout)
    }

    /// What the chassis's pager takes off the bank's foot before the rows
    /// divide what is left.
    ///
    /// Public for a caller that divides a height itself with
    /// [`BankGeometry::rows_visible`]; the app's row count comes from
    /// [`Chassis::standing_rows`].
    pub fn pager_height(&self) -> i32 {
        self.pager_height_at(self.bank_width() as i32)
    }

    /// The pager's footprint on a bank `width` wide.
    fn pager_height_at(&self, width: i32) -> i32 {
        self.chassis.pager_height(self.geometry.content_width(width))
    }

    /// How many rows a standing bank shows in a window `height` tall, in
    /// logical pixels: the bank's own count while it stands, and with it
    /// folded or the chassis hidden the count it would stand at. `None` on
    /// the pre-load beat, as [`BankGeometry::rows_visible`] gives it.
    pub fn standing_rows(&self, height: i32) -> Option<i32> {
        let width = if self.bank_stands() {
            self.bank_width() as i32
        } else {
            self.geometry.implicit_width
        };
        self.geometry.rows_visible(height, self.pager_height_at(width))
    }

    /// What stands on the casting: the chassis's plate and one channel display
    /// per row, in draw order, in the bank column's own logical pixels.
    ///
    /// The step 4 of this crate's composition order that the mount owns, and
    /// the one that takes an argument from outside the chassis:
    /// [`crate::BankStrips`] is the channel model's half. See
    /// [`crate::furniture`] for that seam and for what is drawn here.
    pub fn furniture(&self, strips: &crate::BankStrips) -> std::sync::Arc<[crate::Piece]> {
        if !self.is_shown() {
            return std::sync::Arc::from(Vec::new());
        }
        let bank = (self.layout.bank.width, self.layout.bank.height);
        let key = FurnitureKey {
            cfg: self.cfg.clone(),
            display: self.display,
            chassis: self.chassis,
            geometry: self.geometry,
            bank,
            strips: strips.clone(),
        };
        if let Some((held, pieces)) = self.remembered.borrow().as_ref() {
            if *held == key {
                return std::sync::Arc::clone(pieces);
            }
        }
        let pieces: std::sync::Arc<[crate::Piece]> =
            std::sync::Arc::from(crate::furniture::bank_pieces(
                self.kind,
                &self.cfg,
                &self.chassis,
                &self.display,
                &self.geometry,
                bank,
                strips,
            ));
        *self.remembered.borrow_mut() = Some((key, std::sync::Arc::clone(&pieces)));
        pieces
    }

    /// Which window of `strips` a press at `(x, y)` landed in, both in the
    /// bank column's own logical pixels.
    ///
    /// The hit test belongs to whoever drew the windows, which is why it is
    /// here and not in the channel model; what to *do* about the press is
    /// `app::bank::BankPager::press`'s (open a dark slot, select an open one).
    pub fn strip_at(&self, strips: &BankStrips, x: f64, y: f64) -> Option<StripHit> {
        if !self.is_shown() {
            return None;
        }
        crate::furniture::strip_at(&self.geometry, &self.chassis, strips, x, y)
    }

    /// Which way a press at `(x, y)` walks the pages, both in the bank
    /// column's own logical pixels: `-1` for PREV, `1` for NEXT. Here for
    /// [`Chassis::strip_at`]'s reason; what to do about the press is the
    /// app's. A press past the last page is not refused here: the step
    /// clamps.
    pub fn pager_at(&self, x: f64, y: f64) -> Option<i32> {
        if !self.is_shown() {
            return None;
        }
        crate::furniture::pager_at(
            &self.geometry,
            &self.chassis,
            (self.layout.bank.width, self.layout.bank.height),
            x,
            y,
        )
    }

    /// The cursor the seam claims, if any.
    pub fn cursor(&self) -> SeamCursor {
        self.seam.cursor()
    }

    /// A left button went down at window x, in logical pixels. Returns whether
    /// the seam took it; a press the seam took must not also reach the grid.
    pub fn pointer_pressed(&mut self, x: f64) -> bool {
        self.seam
            .pointer_pressed(x, self.layout.bank.width, self.is_shown())
    }

    /// The button came up, or the window lost focus with it still down.
    pub fn pointer_released(&mut self) {
        self.seam.pointer_released();
    }

    /// The pointer moved to window x, in logical pixels. Returns an update when
    /// the drag landed a new character count.
    pub fn cursor_moved(&mut self, x: f64) -> Option<SeamUpdate> {
        let ctx = SeamContext {
            geometry: &self.geometry,
            // The count on screen, not the count the settings ask for: a drag
            // that began on a fitted bank measures from the strip the hand
            // can see, or its first motion jumps by the difference.
            led_characters: self.geometry.characters,
            unit_width: self.display.unit_width(),
            window_width: self.layout.crt.right(),
            well_minimum_width: f64::from(self.well_minimum.0),
            bank_width: self.layout.bank.width,
        };
        let shown = self.bank_stands();
        let chars = self.seam.pointer_moved(x, &ctx, shown)?;
        // Take the new count on the spot. The settings write is the host's, and
        // the reload that follows it is a round trip: measuring the next motion
        // against the old geometry until it came back would put the seam a
        // frame behind the hand, and at speed several characters behind.
        self.cfg.general.led_characters = chars;
        self.remeasure();
        Some(SeamUpdate {
            led_characters: chars,
            bank_width: self.bank_width(),
        })
    }
}


/// The one region a chassis screws over its casting in `plate_metal`, if it has
/// one, for a chassis item of `chassis_size` logical pixels.
///
/// Three chassis, three answers, and the third is the reason this returns an
/// `Option` rather than a rect a caller could draw at zero size: the
/// switchboard's chassis has no plate and no rail at all -- the thrown
/// switch is the whole mark and nothing rides the chassis -- so there is
/// nothing to draw, not a plate of no area.
///
/// The annunciator's is the raised bank plate
/// ([`annunciator::plate_rect`]/[`annunciator::plate_metal_params`]); the slide
/// rule's is the carrier rail ([`slide_rule::rail_rect`]/
/// [`slide_rule::rail_metal_params`]), which is fixed chassis furniture on that
/// chassis and drawn whatever the profile's indicator law says: the law decides
/// whether a *carriage* rides the rail, not whether the rail is cast.
pub fn plate_region(
    chassis: config::DrawnChassis,
    chassis_size: (f64, f64),
) -> Option<(Rect, PlateMetalParams)> {
    let rect = match chassis {
        config::DrawnChassis::Annunciator => annunciator::plate_rect(chassis_size),
        config::DrawnChassis::SlideRule => slide_rule::rail_rect(chassis_size),
        config::DrawnChassis::Switchboard => return None,
    };
    let size_px = [rect.width as f32, rect.height as f32];
    let params = match chassis {
        config::DrawnChassis::Annunciator => annunciator::plate_metal_params(size_px),
        config::DrawnChassis::SlideRule => slide_rule::rail_metal_params(size_px),
        config::DrawnChassis::Switchboard => unreachable!("returned above"),
    };
    Some((rect, params))
}

/// One row's furniture (numeral, moulding, punched hole) for whichever
/// chassis the profile is wearing.
///
/// The three chassis' row furniture agree on their interface and on nothing
/// else: an amber plate with a machined bezel, a blue chassis with the window
/// punched straight into it, and a riveted switchboard plate carrying a
/// stamped numeral over a toggle well. `current` and `glow` reach only the
/// switchboard, whose lit well is the mark of the channel on the air.
///
/// A list rather than one painting, for that same chassis's sake: its row stands
/// on a `plate_metal` plate of its own, so its furniture is mixed the way its
/// pager is. The other two are one painting each.
///
/// Two of the three paint past the row band: rows are not clipped, so the
/// slide rule's lit bevel line sits in the air *below* the hole and the
/// switchboard's plate and spill stand proud of the band at both ends. The
/// piece's rectangle is the raster's bounds, so it is grown by
/// `row_overhang` and the painting shifted down into it; a row cut at its
/// own height would swallow those. The rows are still painted in order, so
/// a row's overhang lands under the next row's furniture exactly as a
/// simple top-to-bottom stack puts it.
pub fn row_furniture(
    chassis: config::DrawnChassis,
    plastic: Rgba,
    numeral: &str,
    row: (f64, f64),
    display_rect: PaintRect,
    current: bool,
    glow: Rgba,
) -> Vec<Piece> {
    let (top, bottom) = row_overhang(chassis);
    let one = |p: Painting| {
        if p.is_empty() {
            Vec::new()
        } else {
            vec![Piece::painted(
                PaintRect::new(0.0, -top, row.0, row.1 + top + bottom),
                p.translated(0.0, top),
            )]
        }
    };
    match chassis {
        config::DrawnChassis::Annunciator => one(annunciator::row_furniture(
            plastic,
            numeral,
            row,
            display_rect,
        )),
        config::DrawnChassis::SlideRule => one(slide_rule::row_furniture(
            plastic,
            numeral,
            row,
            display_rect,
        )),
        config::DrawnChassis::Switchboard => {
            let (top, bottom) = (top, bottom);
            switchboard::row_furniture(plastic, numeral, row, current, glow)
                .into_iter()
                .map(|mut piece| {
                    if let Some(paint) = piece.paint.take() {
                        piece.rect = PaintRect::new(0.0, -top, row.0, row.1 + top + bottom);
                        piece.paint = Some(paint.translated(0.0, top));
                    }
                    piece
                })
                .collect()
        }
    }
}

/// How far past the row band a chassis's row furniture paints, top and bottom,
/// in logical pixels.
///
/// - The **annunciator** paints nothing outside the band: its rim is the row's
///   own height and its hole is inset four pixels inside that.
/// - The **slide rule** puts the bright bevel line on the chassis one pixel
///   *below* the hole, two pixels tall.
/// - The **switchboard** stands its plate four pixels proud at each end, and
///   the lit well's spill reaches thirteen past the well, which is itself
///   52 tall in a 48 band.
fn row_overhang(chassis: config::DrawnChassis) -> (f64, f64) {
    match chassis {
        config::DrawnChassis::Annunciator => (0.0, 0.0),
        config::DrawnChassis::SlideRule => (0.0, 3.0),
        config::DrawnChassis::Switchboard => (16.0, 16.0),
    }
}

/// The chassis's pager, at the bank's foot, as pieces in the pager item's
/// own coordinates.
///
/// A list and not one painting, because two of the three pagers are mixed
/// assemblies: the slide rule sinks a `plate_metal` key cap into each of its
/// outer recesses and burns the page number in the profile's own LED kit
/// between them, and the switchboard rivets everything onto a `plate_metal`
/// rail. Only the annunciator's rocker is painting end to end.
pub fn pager(
    chassis: config::DrawnChassis,
    plastic: Rgba,
    size: (f64, f64),
    page_index: i32,
    page_count: i32,
    cfg: &config::Config,
) -> Vec<Piece> {
    match chassis {
        config::DrawnChassis::Annunciator => annunciator::pager(plastic, size, page_count),
        config::DrawnChassis::SlideRule => slide_rule::pager(plastic, size, page_index, page_count, cfg),
        config::DrawnChassis::Switchboard => switchboard::pager(plastic, size, page_index, page_count),
    }
}

/// The chassis's selector track, for a profile whose indicator is the
/// pointer.
///
/// The switchboard has no such thing: its mark is the thrown lever and its
/// metrics never offer a lane, so a pointer profile on that chassis gets
/// an empty painting rather than a track drawn from another chassis's rules.
pub fn selector_track(
    chassis: config::DrawnChassis,
    plastic: Rgba,
    size: (f64, f64),
    target_y: f64,
) -> Painting {
    match chassis {
        config::DrawnChassis::Annunciator => annunciator::selector_track(plastic, size, target_y),
        config::DrawnChassis::SlideRule => slide_rule::selector_track(plastic, size, target_y),
        config::DrawnChassis::Switchboard => Painting::new(),
    }
}

/// The screws a chassis bolts its plate down with, as pieces in
/// the bank column's own coordinates.
///
/// `common::ScrewHead` is one component with one set of measures; what differs
/// per chassis is how many there are, where, and -- for the slide rule's, turned
/// from the hinge bracket's own sheet-metal palette rather than the kit's
/// default steel (`common::ScrewColors`'s own doc) -- what colour. The
/// switchboard screws nothing to its casting (it has no plate to screw down),
/// so its list is empty.
pub fn screws(chassis: config::DrawnChassis, chassis_size: (f64, f64)) -> Vec<Piece> {
    match chassis {
        config::DrawnChassis::Annunciator => annunciator::screw_places(chassis_size)
            .into_iter()
            .map(|(rect, angle)| Piece::painted(rect, common::screw_head(rect.width, angle)))
            .collect(),
        config::DrawnChassis::SlideRule => slide_rule::screw_places(chassis_size)
            .into_iter()
            .map(|(rect, angle)| Piece::painted(rect, slide_rule::bracket_screw(rect.width, angle)))
            .collect(),
        config::DrawnChassis::Switchboard => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stock() -> Chassis {
        Chassis::new(
            &Config::default(),
            Display::Led(LedMetrics::default()),
            1024.0,
            768.0,
        )
    }

    #[test]
    fn the_assembled_chassis_agrees_with_its_parts() {
        let c = stock();
        assert_eq!(c.bank_width(), 184);
        assert_eq!(c.layout().crt.width, 840.0);
        // The hint reserves the bank at its least, not at the twelve
        // characters it is standing at: 154 px of strip beside the bare
        // tube's 320.
        assert_eq!(c.min_bank_width(), 154);
        assert_eq!(c.min_inner_size(), (474, 240));
        assert_eq!(c.chassis_params().field_scale, [184.0 / 840.0, 1.0]);
    }

    #[test]
    fn a_folded_bank_is_no_bank_until_it_comes_back() {
        let mut c = stock();
        assert_eq!(c.set_folded(true), 0);
        assert!(!c.is_shown());
        assert_eq!(c.layout().crt.width, 1024.0);
        assert_eq!(c.min_inner_size(), (320, 240));
        assert!(!c.pointer_pressed(184.0));
        assert_eq!(c.cursor_moved(300.0), None);
        // The profile still says the chassis is shown: the fold is this
        // window's, and a reload of the same profile leaves it folded.
        assert_eq!(
            c.apply_settings(&Config::default(), Display::Led(LedMetrics::default())),
            0
        );
        assert!(c.is_folded());
        assert_eq!(c.set_folded(false), 184);
        assert!(c.is_shown());
        assert_eq!(c.layout().crt.width, 840.0);
        assert_eq!(c.min_inner_size(), (474, 240));
    }

    #[test]
    fn a_window_opened_next_gets_a_standing_bank_whatever_this_ones_fold() {
        // The fold is this window's: it takes this window's hint down, and
        // leaves the bank a new window opens with where it was.
        let mut c = stock();
        assert_eq!(c.opening_bank(), (184, 154));
        c.set_folded(true);
        assert_eq!(c.min_bank_width(), 0);
        assert_eq!(c.opening_bank(), (184, 154));
        c.set_folded(false);
        assert_eq!(c.opening_bank(), (184, 154));

        // A hidden chassis has no bank for any window.
        let mut hidden = Config::default();
        hidden.chassis.shown = false;
        c.apply_settings(&hidden, Display::Led(LedMetrics::default()));
        assert_eq!(c.opening_bank(), (0, 0));
    }

    #[test]
    fn a_drag_ends_when_the_bank_folds_or_hides() {
        // Folded mid-drag: the count the hand landed stands, and the motions
        // after the fold move nothing, nor claim the pointer, even once the
        // bank is back.
        let mut c = stock();
        assert!(c.pointer_pressed(184.0));
        assert_eq!(c.cursor_moved(300.0).map(|u| u.led_characters), Some(27));
        c.set_folded(true);
        assert_eq!(c.cursor_moved(500.0), None);
        assert_eq!(c.cursor(), SeamCursor::Unclaimed);
        assert_eq!(c.configured_characters(), 27);
        c.set_folded(false);
        assert_eq!(c.cursor_moved(500.0), None);
        assert_eq!(c.configured_characters(), 27);

        // Hidden by a reload mid-drag: the same.
        let mut c = stock();
        assert!(c.pointer_pressed(184.0));
        let mut hidden = Config::default();
        hidden.chassis.shown = false;
        c.apply_settings(&hidden, Display::Led(LedMetrics::default()));
        assert_eq!(c.cursor_moved(300.0), None);
        assert_eq!(c.cursor(), SeamCursor::Unclaimed);
        c.apply_settings(&Config::default(), Display::Led(LedMetrics::default()));
        assert_eq!(c.cursor_moved(300.0), None);
    }

    #[test]
    fn a_bank_that_stops_standing_lets_go_of_the_seam_cursor() {
        let mut c = stock();
        assert_eq!(c.cursor_moved(184.0), None);
        assert_eq!(c.cursor(), SeamCursor::ResizeHorizontal);
        c.set_folded(true);
        assert_eq!(c.cursor(), SeamCursor::Unclaimed);
        c.set_folded(false);
        assert_eq!(c.cursor(), SeamCursor::Unclaimed, "not claimed again unasked");

        let mut c = stock();
        c.cursor_moved(184.0);
        let mut hidden = Config::default();
        hidden.chassis.shown = false;
        c.apply_settings(&hidden, Display::Led(LedMetrics::default()));
        assert_eq!(c.cursor(), SeamCursor::Unclaimed);
    }

    #[test]
    fn folding_a_hidden_chassis_changes_nothing() {
        let mut hidden = Config::default();
        hidden.chassis.shown = false;
        let mut c = Chassis::new(&hidden, Display::Led(LedMetrics::default()), 1024.0, 768.0);
        assert_eq!(c.set_folded(true), 0);
        assert!(!c.is_folded());
        // Shown by a reload, the bank comes up standing.
        assert_eq!(
            c.apply_settings(&Config::default(), Display::Led(LedMetrics::default())),
            184
        );
        assert!(c.is_shown());
    }

    #[test]
    fn a_hidden_chassis_gives_the_well_the_whole_window_and_no_seam() {
        let mut cfg = Config::default();
        cfg.chassis.shown = false;
        let mut c = Chassis::new(&cfg, Display::Led(LedMetrics::default()), 1024.0, 768.0);
        assert_eq!(c.bank_width(), 0);
        assert_eq!(c.layout().crt.width, 1024.0);
        assert_eq!(c.min_inner_size(), (320, 240));
        // The bank's own measures still exist; nothing is drawn from them.
        assert_eq!(c.geometry().implicit_width, 184);
        assert!(!c.pointer_pressed(184.0));
        assert_eq!(c.cursor_moved(300.0), None);
        assert_eq!(c.cursor(), SeamCursor::Unclaimed);
    }

    #[test]
    fn the_hosts_floor_narrows_the_bank_and_moves_the_hint() {
        // One number, three places. A host whose font needs 1018 px of well
        // for its eighty columns leaves a 1024 px window nothing to spare, so
        // the bank falls to the display's least strip on the spot, with no
        // resize and no hand behind it; the hint stands at that least strip
        // beside the new floor; and the setting is untouched.
        let mut c = stock();
        assert_eq!(c.geometry().characters, 12);
        c.set_well_minimum(1018, 730);
        assert_eq!(c.geometry().characters, c.geometry().min_units);
        assert_eq!(c.configured_characters(), 12);
        assert_eq!(c.min_inner_size(), (154 + 1018, 730));
    }

    #[test]
    fn a_window_too_narrow_fits_the_bank_and_leaves_the_setting_alone() {
        let mut c = stock();
        c.set_well_minimum(320, 240);
        assert_eq!(c.geometry().characters, 12);
        assert_eq!(c.bank_width(), 184);

        c.resized(460.0, 768.0);
        let fitted = c.geometry().characters;
        assert!(
            fitted < 12 && fitted >= c.geometry().min_units,
            "the bank did not fit: {fitted}"
        );
        assert!(c.bank_width() < 184);
        assert_eq!(c.configured_characters(), 12);
    }

    #[test]
    fn widening_gives_the_bank_back_its_configured_width() {
        let mut c = stock();
        c.resized(460.0, 768.0);
        assert!(c.geometry().characters < 12);
        c.resized(1920.0, 768.0);
        assert_eq!(c.geometry().characters, 12);
        assert_eq!(c.bank_width(), 184);
    }

    #[test]
    fn the_hint_holds_still_while_the_bank_fits() {
        // The hint is a constraint on the window's width, so it does not move
        // with the window's width. Were it to, the window host would grow a window
        // to meet a hint its own narrowing had just raised.
        let mut c = stock();
        let hint = c.min_inner_size();
        c.resized(460.0, 768.0);
        assert_eq!(c.min_inner_size(), hint);
        c.resized(1920.0, 768.0);
        assert_eq!(c.min_inner_size(), hint);
    }

    #[test]
    fn a_drag_starts_from_the_bank_the_hand_can_see() {
        // The window is chosen to fit the bank strictly between the display's
        // least strip and the twelve the settings ask for, since a bank
        // already at its least cannot move and a bank at its configured width
        // has nothing to prove. Dragging one character inwards from the drawn
        // seam lands one below the drawn count; measured from the configured
        // count instead, the same pointer would land a character higher, and
        // the seam would jump out from under the hand on its first motion,
        // which is the fault this test stands against.
        let mut c = stock();
        c.resized(495.0, 768.0);
        let drawn = c.geometry().characters;
        assert!(
            drawn > c.geometry().min_units && drawn < 12,
            "the window did not fit the bank between the two bounds: {drawn}"
        );

        let edge = c.bank_width() as f64;
        assert!(c.pointer_pressed(edge));
        let landed = c.cursor_moved(edge - 8.0).map(|u| u.led_characters);
        assert_eq!(landed, Some(drawn - 1));
    }

    #[test]
    fn the_bank_width_the_window_hint_wants_is_the_scaled_one() {
        // The chassis' constants are logical: a 3 px shoulder is 3 px of mock,
        // and on a 2x display it is 6 px of screen. The hint takes physical.
        let c = stock();
        assert_eq!(c.bank_width(), 184);
        assert_eq!(c.bank_width_physical(1.0), 184);
        assert_eq!(c.bank_width_physical(2.0), 368);
        // A fractional factor is the ordinary case on a scaled desktop.
        assert_eq!(c.bank_width_physical(1.5), 276);
        assert_eq!(c.bank_width_physical(1.25), 230);
    }

    #[test]
    fn a_resize_moves_the_well_and_leaves_the_bank_alone() {
        let mut c = stock();
        let before = c.bank_width();
        c.resized(1920.0, 1080.0);
        assert_eq!(c.bank_width(), before);
        assert_eq!(c.layout().crt.width, 1920.0 - 184.0);
        assert_eq!(c.layout().crt.height, 1080.0);
        assert_eq!(c.layout().bank.height, 1080.0);
    }

    #[test]
    fn a_drag_updates_the_chassis_before_the_settings_come_back() {
        let mut c = stock();
        assert!(c.pointer_pressed(184.0));
        let update = c
            .cursor_moved(300.0)
            .expect("a 116 px drag lands somewhere");
        // The count and the width move together, and the width is the one the
        // window's minimum-size hint needs.
        assert_eq!(update.led_characters, 27);
        assert_eq!(update.bank_width, c.bank_width());
        assert_eq!(c.geometry().implicit_width as u32, update.bank_width);
        // The well gave up exactly what the bank took.
        assert_eq!(c.layout().crt.right(), 1024.0);
        assert_eq!(c.layout().crt.width, 1024.0 - update.bank_width as f64);
        // A settings reload carrying what the drag just wrote is a no-op.
        let mut cfg = Config::default();
        cfg.general.led_characters = update.led_characters;
        let width = c.apply_settings(&cfg, Display::Led(LedMetrics::default()));
        assert_eq!(width, update.bank_width);
    }

    #[test]
    fn a_drag_across_the_window_tracks_the_hand_the_whole_way() {
        // The loop closed: press, then walk the pointer out and back, with the
        // chassis re-measuring itself at every step. What is checked is that
        // the bank's edge stays under the hand -- the property that an
        // accumulating drag would lose to rounding residue.
        let mut c = stock();
        assert!(c.pointer_pressed(184.0));
        let unit = LedMetrics::default().unit_width();
        let mut xs: Vec<f64> = (0..40).map(|i| 184.0 + i as f64 * 12.0).collect();
        xs.extend((0..40).map(|i| 664.0 - i as f64 * 12.0));
        for x in xs {
            c.cursor_moved(x);
            let error = (c.bank_width() as f64 - x).abs();
            assert!(
                error <= unit,
                "seam drifted {error} px from the hand at {x}"
            );
        }
        // ...and the floor still holds when the hand runs off the left edge.
        c.cursor_moved(-500.0);
        assert_eq!(c.cfg.general.led_characters, 8);
    }

    #[test]
    fn the_display_kit_travels_with_the_profile() {
        let mut cfg = Config::default();
        cfg.chassis.name = config::ChassisName::Switchboard;
        cfg.chassis.channel_indicator = config::ChannelIndicator::Switch;
        cfg.chassis.channel_display = config::ChannelDisplay::Tape;
        let tape = TapeMetrics {
            unit_width: (177.0 - 24.0) / 12.0,
            end_pad: 12,
            min_characters: 8,
        };
        let c = Chassis::new(&cfg, Display::Tape(tape), 1440.0, 900.0);
        // 8 + 170 + 18 + 177 + 29, which is the mock's own plate running
        // x 8..402 to the screen well's trough.
        assert_eq!(c.bank_width(), 402);
        assert_eq!(c.layout().crt.width, 1440.0 - 402.0);
    }
}
