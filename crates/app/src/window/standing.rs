//! The chassis a window stands in, as the window asks it.
//!
//! `[chassis] name` picks the chassis, and whichever it is shows the bank
//! its own way: drawn around the tube with a bank beside the glass
//! ([`chassis::Chassis`]), leaving the tube bare and raising a list over
//! the glass ([`Osd`]), or leaving it bare and lettering the list on the
//! glass, beside the session ([`Sidebar`]). [`Chassis`] is what the window
//! asks of any of them: the bank's pages, the room the chassis takes beside
//! the glass and what it draws and answers there, what it puts over the
//! glass and does with the keys, and the columns it takes on the glass. Each
//! question has a default answer, which a surface that stands in no chassis
//! ([`NoChassis`]) gives throughout; a chassis overrides the ones it has
//! something to say to.
//!
//! A window holds one, built from its profile by [`for_config`].

use std::sync::Arc;
use std::time::Instant;

use chassis::params::ChassisMetalParams;
use chassis::{BankStrips, Piece, SeamCursor, SeamUpdate, StripHit};
use config::Config;
use term::{CellGrid, CellMetrics, FontEntry, Scheme};

use crate::bank::{BankPager, Numbering, Page};
use crate::channels::{BankId, Channels, CHANNEL_CAP};
use crate::osd::{Choice, FrameCtx, Glass, OnAir, Osd, OsdState, Picture};
use crate::sidebar::Sidebar;

use super::AppSession;

/// The pointer as a seam is asked about it.
pub(super) struct SeamPointer {
    /// Its x in the window, in logical pixels.
    pub x: f64,
    /// Its column on the glass, in cells from the left of the columns the
    /// chassis took there, fractional and past them on either side as the
    /// pointer goes: `None` where the chassis took none, or the pointer is
    /// off the glass's rows.
    pub glass_column: Option<f64>,
    /// The most columns the chassis may take on the glass and leave the
    /// session its floor.
    pub glass_room: usize,
}

/// What the fold chord changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Changed {
    /// The window's layout, its division into bank and well.
    Layout,
    /// The picture over the glass.
    Picture,
    Nothing,
}

/// What became of a profile put to the chassis standing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Applied {
    /// It is the chassis the profile names, and has taken it.
    Taken,
    /// The profile names another chassis, which the window builds
    /// ([`for_config`]).
    Another,
    /// It follows no profile, and the window stays as it is.
    Ignored,
}

/// The chassis a window stands in.
pub(super) trait Chassis {
    // ---- the bank's pages ----------------------------------------------

    /// Whether a page is on show now.
    fn page_on_show(&self) -> bool {
        false
    }

    /// Whether the page keys step the view, which may then leave the
    /// channel on screen.
    fn steps_pages(&self) -> bool {
        false
    }

    /// Whether a select chord can also open an empty slot.
    fn digit_opens_slot(&self) -> bool {
        false
    }

    /// Where the view is brought each time the bank settles, or `None` to
    /// leave it where it stands. With nothing on show it follows the
    /// channel on screen.
    fn anchor(
        &mut self,
        _pager: &BankPager,
        channels: &Channels<AppSession>,
    ) -> Option<(BankId, u32)> {
        Some(channels.on_air())
    }

    /// The rows a page holds, `None` before there is anything to measure,
    /// and how they are numbered: in a window `height` logical pixels tall,
    /// whose glass holds `glass_rows` rows of the screen's cells. `osd` is
    /// the glass and the cell of [`Chassis::osd_face`], for a chassis that
    /// has one. With nothing on show every slot is on one page under its
    /// own number, so a chord names the channel it says.
    fn rows(
        &self,
        _height: i32,
        _glass_rows: usize,
        _osd: Option<(&Glass, CellMetrics)>,
    ) -> (Option<i32>, Numbering) {
        (Some(CHANNEL_CAP as i32), Numbering::Slot)
    }

    /// The `fold_bank` chord: put the bank away, or bring it back.
    fn fold_bank(&mut self, _now: Instant, _on_air: OnAir) -> Changed {
        Changed::Nothing
    }

    /// Take a profile this chassis has not seen.
    fn apply_config(&mut self, cfg: &Config) -> Applied;

    // ---- beside the glass ----------------------------------------------

    /// Whether a bank stands beside the glass, where it holds the pointer's
    /// seam and strips.
    fn bank_stands(&self) -> bool {
        false
    }

    /// The bank column's width in physical pixels, in a window
    /// `window_width` wide.
    fn bank_column_width(&self, _scale_factor: f64, _window_width: u32) -> u32 {
        0
    }

    /// The least width the bank can be drawn at, in logical pixels: its
    /// share of the window's minimum-width hint.
    fn bank_minimum(&self) -> u32 {
        0
    }

    /// The bank a window opened next stands with: its width and its least,
    /// in logical pixels.
    fn opening_bank(&self) -> (u32, u32) {
        (0, 0)
    }

    /// The window is now `width` by `height` logical pixels.
    fn resized(&mut self, _width: f64, _height: f64) {}

    /// The well's floor, in logical pixels, which a drag of the seam stops
    /// at.
    fn set_well_minimum(&mut self, _width: i32, _height: i32) {}

    /// The casting beside the glass and the furniture standing on it, with
    /// `strips` on the furniture.
    fn casting(&self, _strips: &BankStrips) -> Option<(ChassisMetalParams, Arc<[Piece]>)> {
        None
    }

    /// A press at `at`. Answers whether the seam took it.
    fn seam_pressed(&mut self, _at: &SeamPointer) -> bool {
        false
    }

    /// The pointer at `at`: the count a drag of the seam landed, and
    /// whether the seam claims the pointer.
    fn seam_moved(&mut self, _at: &SeamPointer) -> (Option<SeamUpdate>, bool) {
        (None, false)
    }

    /// The press the seam took came up.
    fn seam_released(&mut self) {}

    /// The strip of `strips` drawn at the logical point.
    fn strip_at(&self, _strips: &BankStrips, _x: f64, _y: f64) -> Option<StripHit> {
        None
    }

    /// The pager key drawn at the logical point, as the step it makes.
    fn pager_at(&self, _x: f64, _y: f64) -> Option<i32> {
        None
    }

    // ---- over the glass ------------------------------------------------

    /// The face its OSD is lettered in under `cfg`.
    fn osd_face(&self, _cfg: &Config) -> Option<&'static FontEntry> {
        None
    }

    /// What its OSD puts over the glass this frame.
    fn osd_picture(&self, _ctx: &FrameCtx) -> Option<Picture> {
        None
    }

    /// Whether it takes the keys, the paste and the pointer's reports,
    /// holding them back from the program.
    fn takes_keys(&self) -> bool {
        false
    }

    /// The bank and slot its selection is on, while it takes the keys.
    fn selection(&self) -> Option<(BankId, u32)> {
        None
    }

    fn step_row(&mut self, _rows: i32, _pager: &BankPager, _channels: &Channels<AppSession>) {}

    /// The page turns under the selection.
    fn turn_page(
        &mut self,
        _direction: i32,
        _pager: &mut BankPager,
        _channels: &Channels<AppSession>,
    ) {
    }

    /// Raise the OSD bank. Answers whether there was one to raise.
    fn raise_osd_bank(&mut self, _now: Instant, _on_air: OnAir) -> bool {
        false
    }

    fn lower_osd_bank(&mut self, _now: Instant) {}

    /// A choice landed and left `on_air` on the screen.
    fn choice_landed(&mut self, _now: Instant, _choice: Choice, _on_air: OnAir) {}

    /// When it next needs a frame drawn ([`crate::osd::OsdStyle::frame_drawn`]).
    fn frame_drawn(&mut self, _now: Instant, _wall: chrono::NaiveDateTime) -> Option<Instant> {
        None
    }

    // ---- on the glass --------------------------------------------------

    /// The columns of the glass it takes at the session's left, which the
    /// session does not get.
    fn glass_columns(&self) -> usize {
        0
    }

    /// What it letters in those columns, `rows` rows of them, from `page`.
    fn glass_cells(&self, _page: &Page, _rows: usize, _scheme: &Scheme) -> Option<CellGrid> {
        None
    }

    /// The slot of `page` whose row stands at a cell of those columns.
    fn glass_slot_at(&self, _page: &Page, _col: usize, _row: usize) -> Option<u32> {
        None
    }

    // ---- for a test ----------------------------------------------------

    /// The chassis drawn around the tube, for a test measuring what a drag
    /// landed.
    fn drawn(&self) -> Option<&chassis::Chassis> {
        None
    }

    /// The OSD's state, for a test.
    fn osd_state(&self) -> OsdState {
        OsdState::Down
    }
}

/// No chassis: a surface that stands in none and follows no profile.
pub(super) struct NoChassis;

impl Chassis for NoChassis {
    fn apply_config(&mut self, _: &Config) -> Applied {
        Applied::Ignored
    }
}

/// A chassis drawn around the tube. Folded, its bank is not on show, and it
/// answers the bank's pages as a chassis with nothing on show does.
impl Chassis for chassis::Chassis {
    fn page_on_show(&self) -> bool {
        self.is_shown()
    }

    fn steps_pages(&self) -> bool {
        self.is_shown()
    }

    fn anchor(
        &mut self,
        _: &BankPager,
        channels: &Channels<AppSession>,
    ) -> Option<(BankId, u32)> {
        (!self.is_shown()).then(|| channels.on_air())
    }

    fn rows(
        &self,
        height: i32,
        _: usize,
        _: Option<(&Glass, CellMetrics)>,
    ) -> (Option<i32>, Numbering) {
        if self.is_shown() {
            (self.standing_rows(height), Numbering::PerPage)
        } else {
            (Some(CHANNEL_CAP as i32), Numbering::Slot)
        }
    }

    fn fold_bank(&mut self, _: Instant, _: OnAir) -> Changed {
        self.set_folded(!self.is_folded());
        Changed::Layout
    }

    fn apply_config(&mut self, cfg: &Config) -> Applied {
        match chassis::Chassis::apply_config(self, cfg) {
            Some(_) => Applied::Taken,
            None => Applied::Another,
        }
    }

    fn bank_stands(&self) -> bool {
        self.is_shown()
    }

    /// Held to at most one pixel short of the window, so the screen well
    /// never has none.
    fn bank_column_width(&self, scale_factor: f64, window_width: u32) -> u32 {
        self.bank_width_physical(scale_factor).min(window_width.saturating_sub(1))
    }

    fn bank_minimum(&self) -> u32 {
        self.min_bank_width()
    }

    fn opening_bank(&self) -> (u32, u32) {
        chassis::Chassis::opening_bank(self)
    }

    fn resized(&mut self, width: f64, height: f64) {
        chassis::Chassis::resized(self, width, height);
    }

    fn set_well_minimum(&mut self, width: i32, height: i32) {
        chassis::Chassis::set_well_minimum(self, width, height);
    }

    fn casting(&self, strips: &BankStrips) -> Option<(ChassisMetalParams, Arc<[Piece]>)> {
        self.is_shown().then(|| (self.chassis_params(), self.furniture(strips)))
    }

    fn seam_pressed(&mut self, at: &SeamPointer) -> bool {
        self.pointer_pressed(at.x)
    }

    fn seam_moved(&mut self, at: &SeamPointer) -> (Option<SeamUpdate>, bool) {
        let update = self.cursor_moved(at.x);
        (update, self.cursor() == SeamCursor::ResizeHorizontal)
    }

    fn seam_released(&mut self) {
        self.pointer_released();
    }

    fn strip_at(&self, strips: &BankStrips, x: f64, y: f64) -> Option<StripHit> {
        chassis::Chassis::strip_at(self, strips, x, y)
    }

    fn pager_at(&self, x: f64, y: f64) -> Option<i32> {
        chassis::Chassis::pager_at(self, x, y)
    }

    fn drawn(&self) -> Option<&chassis::Chassis> {
        Some(self)
    }
}

/// An OSD chassis: the tube bare, and its bank the OSD's.
impl Chassis for Osd {
    fn page_on_show(&self) -> bool {
        self.is_up()
    }

    fn anchor(
        &mut self,
        pager: &BankPager,
        channels: &Channels<AppSession>,
    ) -> Option<(BankId, u32)> {
        Some(Osd::anchor(self, pager, channels))
    }

    fn rows(
        &self,
        _: i32,
        _: usize,
        osd: Option<(&Glass, CellMetrics)>,
    ) -> (Option<i32>, Numbering) {
        (osd.map(|(glass, cell)| self.page_rows(glass, cell)), Numbering::Slot)
    }

    fn fold_bank(&mut self, now: Instant, on_air: OnAir) -> Changed {
        if self.is_up() {
            Osd::lower(self, now);
        } else {
            Osd::raise(self, now, on_air);
        }
        Changed::Picture
    }

    fn apply_config(&mut self, cfg: &Config) -> Applied {
        if cfg.chassis.name.osd() == Some(self.chassis()) {
            Applied::Taken
        } else {
            Applied::Another
        }
    }

    fn osd_face(&self, cfg: &Config) -> Option<&'static FontEntry> {
        Some(crate::osd::face(cfg))
    }

    fn osd_picture(&self, ctx: &FrameCtx) -> Option<Picture> {
        Osd::picture(self, ctx)
    }

    fn takes_keys(&self) -> bool {
        self.is_up()
    }

    fn selection(&self) -> Option<(BankId, u32)> {
        Osd::selection(self)
    }

    fn step_row(&mut self, rows: i32, pager: &BankPager, channels: &Channels<AppSession>) {
        Osd::step_row(self, rows, pager, channels);
    }

    fn turn_page(
        &mut self,
        direction: i32,
        pager: &mut BankPager,
        channels: &Channels<AppSession>,
    ) {
        Osd::turn_page(self, direction, pager, channels);
    }

    fn raise_osd_bank(&mut self, now: Instant, on_air: OnAir) -> bool {
        Osd::raise(self, now, on_air);
        true
    }

    fn lower_osd_bank(&mut self, now: Instant) {
        Osd::lower(self, now);
    }

    fn choice_landed(&mut self, now: Instant, choice: Choice, on_air: OnAir) {
        Osd::choice_landed(self, now, choice, on_air);
    }

    fn frame_drawn(&mut self, now: Instant, wall: chrono::NaiveDateTime) -> Option<Instant> {
        Osd::frame_drawn(self, now, wall)
    }

    fn osd_state(&self) -> OsdState {
        self.state()
    }
}

/// The sidebar chassis: the tube bare, and its bank a list on the glass.
/// Folded, the list is not on show, and it answers the bank's pages as a
/// chassis with nothing on show does.
impl Chassis for Sidebar {
    fn page_on_show(&self) -> bool {
        !self.is_folded()
    }

    fn steps_pages(&self) -> bool {
        !self.is_folded()
    }

    fn digit_opens_slot(&self) -> bool {
        true
    }

    fn anchor(
        &mut self,
        _: &BankPager,
        channels: &Channels<AppSession>,
    ) -> Option<(BankId, u32)> {
        self.is_folded().then(|| channels.on_air())
    }

    fn rows(
        &self,
        _: i32,
        glass_rows: usize,
        _: Option<(&Glass, CellMetrics)>,
    ) -> (Option<i32>, Numbering) {
        if self.is_folded() {
            (Some(CHANNEL_CAP as i32), Numbering::Slot)
        } else {
            (Some(self.page_rows(glass_rows)), Numbering::Slot)
        }
    }

    fn fold_bank(&mut self, _: Instant, _: OnAir) -> Changed {
        self.set_folded(!self.is_folded());
        Changed::Layout
    }

    fn apply_config(&mut self, cfg: &Config) -> Applied {
        if cfg.chassis.name == config::ChassisName::Sidebar {
            self.configure(cfg);
            Applied::Taken
        } else {
            Applied::Another
        }
    }

    /// Its seam is the rule between the list and the session.
    fn seam_pressed(&mut self, at: &SeamPointer) -> bool {
        at.glass_column.is_some_and(|col| self.rule_pressed(col))
    }

    fn seam_moved(&mut self, at: &SeamPointer) -> (Option<SeamUpdate>, bool) {
        let Some(col) = at.glass_column else {
            return (None, self.is_dragging());
        };
        let (landed, claimed) = self.rule_moved(col, at.glass_room);
        let update = landed.map(|cells| SeamUpdate { led_characters: cells as i32, bank_width: 0 });
        (update, claimed)
    }

    fn seam_released(&mut self) {
        self.rule_released();
    }

    fn glass_columns(&self) -> usize {
        self.columns()
    }

    fn glass_cells(&self, page: &Page, rows: usize, scheme: &Scheme) -> Option<CellGrid> {
        (!self.is_folded()).then(|| self.cells(page, rows, scheme))
    }

    fn glass_slot_at(&self, page: &Page, col: usize, row: usize) -> Option<u32> {
        self.slot_at(page, col, row)
    }
}

/// The OSD of the chassis `cfg` names, down, and the multisync's where it
/// names none.
pub(super) fn osd_for(cfg: &Config) -> Osd {
    Osd::for_chassis(cfg.chassis.name.osd().unwrap_or(config::OsdChassis::Multisync))
}

/// The columns of the glass the chassis `cfg` names takes, before there is
/// one to ask.
pub(super) fn glass_columns_for(cfg: &Config) -> usize {
    if cfg.chassis.name == config::ChassisName::Sidebar {
        Sidebar::new(cfg).columns()
    } else {
        0
    }
}

/// The chassis `cfg` names where none is drawn around the tube: the
/// sidebar, and otherwise its OSD.
pub(super) fn undrawn_for(cfg: &Config) -> Box<dyn Chassis> {
    if cfg.chassis.name == config::ChassisName::Sidebar {
        Box::new(Sidebar::new(cfg))
    } else {
        Box::new(osd_for(cfg))
    }
}

/// The chassis `cfg` names, for a window `width` by `height` logical
/// pixels: the one drawn around the tube where it names one, and otherwise
/// [`undrawn_for`]'s.
pub(super) fn for_config(cfg: &Config, width: f64, height: f64) -> Box<dyn Chassis> {
    match chassis::Chassis::from_config(cfg, width, height) {
        Some(drawn) => Box::new(drawn),
        None => undrawn_for(cfg),
    }
}
