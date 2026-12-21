//! The OSD: the bank raised over the glass by an OSD chassis, which draws no
//! bank of its own, worked by keys and, once a choice is made, left to its
//! chassis to take away.
//!
//! It holds no pages of its own: the pages are [`BankPager`]'s, settled with
//! no bank drawn to slot numbers and to the length its chassis gives
//! ([`Osd::page_rows`]), and the channels are [`Channels`]'. [`Osd`] is what
//! every OSD chassis shares: its state, the row its selection is on, how the
//! keys move that row, and its type ([`face`], [`cell`]). What differs, its
//! page length, what raising it and a choice do, and its [`Picture`] on the
//! [`Glass`], is the chassis's [`OsdStyle`] ([`multisync`], [`trinitron`],
//! [`ceefax`]), and a chassis may show the channel [`mark`] in the corner.
//! The window's half, which keys reach it and when a choice lands, is
//! `crate::window`'s; painting a picture is `crate::chrome`'s.

pub mod ceefax;
pub mod glass;
pub mod mark;
pub mod multisync;
pub mod picture;
pub mod trinitron;

use std::time::Instant;

pub use glass::Glass;
pub use picture::{Item, Picture};

use crate::bank::{BankPager, Page};
use crate::channels::{BankId, Channels};

/// The OSD bank's face: the chassis's `bank_font_name`, looked up as the
/// drawn bank looks up its own, and the face its chassis's kit names where
/// the catalogue offers no such name. Its own and not the screen's, whose
/// size is the user's to make too small or too large for a column of
/// titles, as the LED's lettering is its own.
pub fn face(cfg: &config::Config) -> &'static term::FontEntry {
    let kit = config::presets::chassis_kit(cfg.chassis.name);
    term::fonts::font_by_name_or(
        &cfg.chassis.bank_font_name,
        chassis::font_source(cfg),
        &kit.bank_font_name,
    )
    .expect("the bundled catalogue carries every kit's bank face")
}

/// How many of the window's logical pixels each of the face's own pixels
/// takes: a whole multiple, so each of its pixels stays a whole number of device pixels.
pub const TYPE_SCALE: u32 = 2;

/// The whole multiple the face is drawn at in a window of `scale_factor`.
pub fn type_scale(scale_factor: f64) -> u32 {
    (f64::from(TYPE_SCALE) * scale_factor).round().max(1.0) as u32
}

/// How the OSD type is struck: at the face's own pixels, the chrome
/// magnifying by the whole multiple [`type_scale`] gives.
pub fn type_request() -> term::SizingRequest {
    term::SizingRequest {
        pixel_scale: 1,
        device_pixel_ratio: 1.0,
        line_spacing: 0.0,
        ..term::SizingRequest::default()
    }
}

/// The cell of `face` struck by [`type_request`], in the face's pixels:
/// the cell the type's atlas is built to, measured without one.
pub fn cell(face: &term::FontEntry) -> term::CellMetrics {
    term::FontContext::new(face).cell_metrics(&term::resolve(face, &type_request()))
}

/// The cells a character takes on the grid, by [`term::grid::char_width`];
/// a control character takes none.
fn cells_of(c: char) -> usize {
    term::grid::char_width(c).max(0) as usize
}

/// `text` cut to at most `cells` cells. A wide character that would cross
/// the cut goes, with whatever follows it.
pub(crate) fn cut(text: &str, cells: usize) -> String {
    let mut used = 0;
    text.chars()
        .take_while(|&c| {
            used += cells_of(c);
            used <= cells
        })
        .collect()
}

/// Each character of `text` that takes a cell, with the cell it starts in.
/// A wide character takes the next cell as well; one that takes none is left
/// out, there being no cell to strike it in.
pub(crate) fn glyphs(text: &str) -> impl Iterator<Item = (usize, char)> + '_ {
    text.chars()
        .scan(0, |at, c| {
            let start = *at;
            *at += cells_of(c);
            Some((start, c))
        })
        .filter(|&(_, c)| cells_of(c) > 0)
}

/// The OSD's state in one window.
///
/// While it is up the selection is the anchor: the pager's view follows it,
/// as with nothing raised the view follows the channel on screen
/// ([`Osd::anchor`]). The page stays because the selection stays, a resize
/// that re-measures turns back to it, and a selection whose bank has gone
/// becomes the channel on screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OsdState {
    #[default]
    Down,
    /// Taking the keys, the selection on `slot` of `bank`.
    Up { bank: BankId, slot: u32 },
    /// A choice landed at `since` with it up, and its chassis keeps it on
    /// the glass a while. It takes no keys.
    After { since: Instant },
}

impl OsdState {
    /// Whether it takes the keys.
    pub fn is_up(&self) -> bool {
        matches!(self, OsdState::Up { .. })
    }

    /// The bank and slot the selection is on, while up.
    pub fn selection(&self) -> Option<(BankId, u32)> {
        match *self {
            OsdState::Up { bank, slot } => Some((bank, slot)),
            _ => None,
        }
    }
}

/// The channel on screen: its bank and slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OnAir {
    pub bank: BankId,
    pub slot: u32,
}

impl OnAir {
    /// The channel on screen in `channels`.
    pub fn of<S>(channels: &Channels<S>) -> Self {
        let (bank, slot) = channels.on_air();
        OnAir { bank, slot }
    }
}

/// What raising the OSD makes of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Raised {
    /// Up, taking the keys.
    Menu,
    /// Shown by the chassis on its own, the keys left to the program.
    Glance,
}

/// What a choice makes of the OSD.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AfterChoice {
    /// Up, it goes to [`OsdState::After`]; otherwise it is left as it is.
    Stay,
    /// Down at once.
    Gone,
}

/// What a frame hands the chassis to draw the OSD from.
pub struct FrameCtx<'a> {
    pub now: Instant,
    /// The clock on the wall, for a chassis that shows the time.
    pub wall: chrono::NaiveDateTime,
    /// The page on view, [`BankPager::page`] as this frame finds it.
    pub page: &'a Page,
    /// [`OsdState::selection`].
    pub selection: Option<(BankId, u32)>,
    pub glass: &'a Glass,
    /// The OSD type's cell, [`cell`].
    pub cell: term::CellMetrics,
    /// The cells a title is cut to, `general.led_characters`.
    pub title_cells: usize,
    pub on_air: OnAir,
}

/// One OSD chassis's half of the OSD, its hooks named after what happened.
pub trait OsdStyle {
    /// The rows a page holds on `glass`, in cells `cell`.
    fn page_rows(&self, glass: &Glass, cell: term::CellMetrics) -> i32;
    /// The chord asked for the OSD at `now`.
    fn raised(&mut self, now: Instant, on_air: OnAir) -> Raised;
    /// A choice landed at `now`, bringing `on_air` to the screen; `was_up`
    /// says whether it was made with the OSD up.
    fn choice_landed(&mut self, now: Instant, was_up: bool, on_air: OnAir) -> AfterChoice;
    /// The OSD was taken down at `now`.
    fn lowered(&mut self, now: Instant);
    /// The picture of the OSD in `state`, or `None` for nothing on the glass.
    fn frame(&self, state: &OsdState, ctx: &FrameCtx) -> Option<Picture>;
    /// When the chassis next needs a frame drawn, asked at `now` with the
    /// clock on the wall reading `wall`, and `None` once it draws nothing
    /// more.
    ///
    /// The window asks once on each tick of its loop: each time it wakes,
    /// whether for an instant given here or for anything else, and once per
    /// frame while frames are drawn. An instant at or before `now` means a
    /// frame is owed now: the window asks for one and asks again a frame
    /// later. A later instant is when to wake, and waking then draws nothing
    /// unless this answers it with `now`. Every answer is acted on, so a
    /// style may change its state when asked: one that remembers the instant
    /// it gave, and answers `now` once it is reached, owes exactly the frame
    /// that instant was for.
    fn frame_drawn(&mut self, now: Instant, wall: chrono::NaiveDateTime, state: &OsdState) -> Option<Instant>;
}

/// The OSD in one window: its state, and the chassis that draws it.
pub struct Osd {
    state: OsdState,
    style: Box<dyn OsdStyle>,
}

impl Osd {
    /// The OSD of `chassis`, down.
    pub fn for_chassis(chassis: config::OsdChassis) -> Self {
        let style: Box<dyn OsdStyle> = match chassis {
            config::OsdChassis::Multisync => Box::new(multisync::MultiSync::default()),
            config::OsdChassis::Trinitron => Box::new(trinitron::Trinitron::default()),
            config::OsdChassis::Ceefax => Box::new(ceefax::Ceefax::default()),
        };
        Osd { state: OsdState::Down, style }
    }

    pub fn state(&self) -> OsdState {
        self.state
    }

    /// [`OsdState::is_up`].
    pub fn is_up(&self) -> bool {
        self.state.is_up()
    }

    /// [`OsdState::selection`].
    pub fn selection(&self) -> Option<(BankId, u32)> {
        self.state.selection()
    }

    /// Whether it shows a page: up, or kept on the glass after a choice.
    pub fn shows_page(&self) -> bool {
        self.state != OsdState::Down
    }

    /// The rows a page holds on `glass`, as its chassis lays them out.
    pub fn page_rows(&self, glass: &Glass, cell: term::CellMetrics) -> i32 {
        self.style.page_rows(glass, cell)
    }

    /// Raise it at `now`: up with the selection on `on_air`, or, for a
    /// chassis that only glances, down while the chassis shows what it shows.
    pub fn raise(&mut self, now: Instant, on_air: OnAir) {
        self.state = match self.style.raised(now, on_air) {
            Raised::Menu => OsdState::Up { bank: on_air.bank, slot: on_air.slot },
            Raised::Glance => OsdState::Down,
        };
    }

    /// Take it down at `now`, whatever it was showing.
    pub fn lower(&mut self, now: Instant) {
        self.state = OsdState::Down;
        self.style.lowered(now);
    }

    /// A choice landed at `now`, up or down, bringing `on_air` to the screen.
    pub fn choice_landed(&mut self, now: Instant, on_air: OnAir) {
        let was_up = self.is_up();
        match self.style.choice_landed(now, was_up, on_air) {
            AfterChoice::Stay if was_up => self.state = OsdState::After { since: now },
            AfterChoice::Stay => {}
            AfterChoice::Gone => self.state = OsdState::Down,
        }
    }

    /// The picture to draw this frame, or `None` for nothing on the glass.
    pub fn picture(&self, ctx: &FrameCtx) -> Option<Picture> {
        self.style.frame(&self.state, ctx)
    }

    /// When the next frame is owed, asked at `now` ([`OsdStyle::frame_drawn`]).
    /// Once the chassis draws nothing more after a choice it is down, and
    /// one frame is owed at once to draw it gone.
    pub fn frame_drawn(&mut self, now: Instant, wall: chrono::NaiveDateTime) -> Option<Instant> {
        let next = self.style.frame_drawn(now, wall, &self.state);
        if next.is_none() && matches!(self.state, OsdState::After { .. }) {
            self.state = OsdState::Down;
            return Some(now);
        }
        next
    }

    /// Where the pager's view stands: the selection while up, the channel on
    /// screen otherwise. A selection whose bank has gone becomes the channel
    /// on screen, and one past where its bank's pages now reach comes back
    /// to their last row.
    pub fn anchor<S>(&mut self, pager: &BankPager, channels: &Channels<S>) -> (BankId, u32) {
        let OsdState::Up { bank, slot } = &mut self.state else {
            return channels.on_air();
        };
        if channels.manager_of(*bank).is_none() {
            (*bank, *slot) = channels.on_air();
        } else {
            *slot = (*slot).clamp(1, pager.stretch(*bank, channels).max(1));
        }
        (*bank, *slot)
    }

    /// `Up` and `Down`: the selection moves `rows` rows, stopping at the
    /// first and the last row of its bank. Crossing a page's edge turns the
    /// page, the view following the selection.
    pub fn step_row<S>(&mut self, rows: i32, pager: &BankPager, channels: &Channels<S>) {
        let OsdState::Up { bank, slot } = &mut self.state else {
            return;
        };
        let last = pager.stretch(*bank, channels).max(1);
        *slot = (i64::from(*slot) + i64::from(rows)).clamp(1, i64::from(last)) as u32;
    }

    /// `PageUp` and `PageDown`: the pager turns a page and the selection is
    /// read off the page it lands on, the same row on a page of the same
    /// bank, and on another bank the channel that bank last showed
    /// ([`Channels::remembered_channel`]). The view must stand on the
    /// selection, which the anchor keeps it on.
    pub fn turn_page<S>(&mut self, direction: i32, pager: &mut BankPager, channels: &Channels<S>) {
        let OsdState::Up { bank, slot } = &mut self.state else {
            return;
        };
        let before = pager.view(channels);
        pager.step(direction, channels);
        let after = pager.view(channels);
        if after.bank == before.bank {
            let row = slot.saturating_sub(before.base).max(1);
            *slot = after.base + row.min(after.rows_on_page.max(1));
        } else if let Some(remembered) = channels.remembered_channel(after.bank) {
            (*bank, *slot) = (after.bank, remembered);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bank::Numbering;

    /// Fifteen home channels under pages of `rows` slot-numbered rows, the
    /// view on the channel on screen.
    fn bank(rows: i32) -> (Channels<u32>, BankPager) {
        let mut set = Channels::new();
        set.start(|| Some(1));
        for slot in 2..=15 {
            set.open_channel(0, slot, || Some(slot));
        }
        set.select_channel(0, 3);
        let mut pager = BankPager::new();
        pager.settle(Some(rows), Numbering::Slot, &set);
        pager.ensure_visible(&set);
        (set, pager)
    }

    fn multisync() -> Osd {
        Osd::for_chassis(config::OsdChassis::Multisync)
    }

    /// The multisync's OSD raised on the channel on screen.
    fn raised(set: &Channels<u32>) -> Osd {
        let mut osd = multisync();
        osd.raise(Instant::now(), OnAir::of(set));
        osd
    }

    /// What the window does after each key: the view turns to the anchor.
    fn follow(osd: &mut Osd, pager: &mut BankPager, set: &Channels<u32>) {
        let (bank, slot) = osd.anchor(pager, set);
        pager.turn_to(bank, slot, set);
    }

    #[test]
    fn the_arrows_turn_the_page_at_its_edge_and_stop_at_the_banks_ends() {
        let (set, mut pager) = bank(13);
        let mut osd = raised(&set);
        osd.step_row(10, &pager, &set);
        follow(&mut osd, &mut pager, &set);
        assert_eq!(osd.selection(), Some((0, 13)));
        assert_eq!(pager.page_index(), 0);
        osd.step_row(1, &pager, &set);
        follow(&mut osd, &mut pager, &set);
        assert_eq!(osd.selection(), Some((0, 14)));
        assert_eq!(pager.page_index(), 1, "the page turned with the selection");

        osd.step_row(-100, &pager, &set);
        assert_eq!(osd.selection(), Some((0, 1)), "the first row is a wall");
        // Fifteen channels reach three pages of thirteen.
        osd.step_row(100, &pager, &set);
        assert_eq!(osd.selection(), Some((0, 39)), "and so is the last");
    }

    #[test]
    fn a_page_turn_within_a_bank_keeps_the_row() {
        let (set, mut pager) = bank(13);
        let mut osd = raised(&set);
        osd.turn_page(1, &mut pager, &set);
        follow(&mut osd, &mut pager, &set);
        assert_eq!(osd.selection(), Some((0, 16)));
        assert_eq!(pager.page_index(), 1);
        osd.turn_page(1, &mut pager, &set);
        osd.turn_page(1, &mut pager, &set);
        assert_eq!(osd.selection(), Some((0, 29)), "the last page holds it");
        osd.turn_page(-1, &mut pager, &set);
        assert_eq!(osd.selection(), Some((0, 16)));
        assert_eq!(set.on_air(), (0, 3), "turning a page chooses nothing");
    }

    #[test]
    fn a_selection_whose_bank_has_gone_becomes_the_channel_on_screen() {
        let (set, pager) = bank(13);
        let mut osd = multisync();
        osd.raise(Instant::now(), OnAir { bank: 7, slot: 2 });
        assert_eq!(osd.anchor(&pager, &set), (0, 3));
        assert_eq!(osd.selection(), Some((0, 3)));
    }

    /// A chassis that only glances and draws nothing: a choice takes it
    /// away.
    struct Glance;

    impl OsdStyle for Glance {
        fn page_rows(&self, _: &Glass, _: term::CellMetrics) -> i32 {
            40
        }
        fn raised(&mut self, _: Instant, _: OnAir) -> Raised {
            Raised::Glance
        }
        fn choice_landed(&mut self, _: Instant, _: bool, _: OnAir) -> AfterChoice {
            AfterChoice::Gone
        }
        fn lowered(&mut self, _: Instant) {}
        fn frame(&self, _: &OsdState, _: &FrameCtx) -> Option<Picture> {
            None
        }
        fn frame_drawn(&mut self, _: Instant, _: chrono::NaiveDateTime, _: &OsdState) -> Option<Instant> {
            None
        }
    }

    /// A glance never takes the keys: raised, the OSD stays down, so the
    /// window's keys and the pager's view are as they were.
    #[test]
    fn a_glance_leaves_it_down() {
        let (set, pager) = bank(13);
        let mut osd = Osd { state: OsdState::Down, style: Box::new(Glance) };
        osd.raise(Instant::now(), OnAir::of(&set));
        assert_eq!(osd.state(), OsdState::Down);
        assert!(!osd.is_up() && !osd.shows_page());
        assert_eq!(osd.anchor(&pager, &set), set.on_air());
    }

    /// A choice made with the OSD down leaves it down; one made during the
    /// multisync's stay leaves the stay as it was.
    #[test]
    fn a_choice_with_it_down_or_after_changes_nothing() {
        let (set, _) = bank(13);
        let at = Instant::now();
        let mut down = multisync();
        down.choice_landed(at, OnAir::of(&set));
        assert_eq!(down.state(), OsdState::Down, "a choice made with it down raises nothing");

        let mut osd = raised(&set);
        osd.choice_landed(at, OnAir::of(&set));
        assert_eq!(osd.state(), OsdState::After { since: at });
        osd.choice_landed(at + std::time::Duration::from_secs(1), OnAir::of(&set));
        assert_eq!(osd.state(), OsdState::After { since: at });
    }
}
