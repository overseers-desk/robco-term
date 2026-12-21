//! The OSD bank: the bank raised over the glass when no bank is drawn, worked
//! by keys and, once a choice is made, left to fade.
//!
//! It is the second way of showing the bank, beside the chassis's drawn one,
//! and holds no pages of its own: the pages are [`BankPager`]'s, settled with
//! no bank drawn to slot numbers and to the cap the glass holds, and the
//! channels are [`Channels`]'. What is here is its state, the row its border
//! is round, how the keys that move that row move it, and its type
//! ([`face`], [`cell`]). An OSD chassis draws it as a [`Picture`] on the
//! [`Glass`] ([`multisync`]). The window's half, which keys reach it and what
//! a choice does, is `crate::window`'s; painting a picture is
//! `crate::chrome`'s.

pub mod glass;
pub mod multisync;
pub mod picture;

use std::time::Instant;

pub use glass::Glass;
pub use picture::{Item, Picture};

use crate::bank::BankPager;
use crate::channels::{BankId, Channels};
use crate::overlay::{hold_then_fade, NOTICE_FADE};
use multisync::OPACITY;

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

/// The height of a row of `face` in a window of `scale_factor`, in
/// physical pixels.
pub fn row_height(face: &term::FontEntry, scale_factor: f64) -> u32 {
    face.pixel_size * type_scale(scale_factor)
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

/// The OSD bank's state in one window.
///
/// While it is up the selection is the anchor: the pager's view follows it,
/// as with nothing raised the view follows the channel on screen
/// ([`OsdBank::anchor`]). The page stays because the selection stays, a
/// resize that re-measures turns back to it, and a selection whose bank has
/// gone becomes the channel on screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OsdBank {
    #[default]
    Down,
    /// Taking the keys, the border round `slot` of `bank`.
    Up { bank: BankId, slot: u32 },
    /// A choice landed at `since`. It takes no keys. The row of the channel
    /// on screen, the one chosen, stays to show the result, and is gone once
    /// a notice raised at the same moment would have faded
    /// ([`crate::overlay::hold_then_fade`]). The rest of the column fades at
    /// once, over the same fade ([`NOTICE_FADE`]); `rest_shown` holds until
    /// a frame has drawn it gone.
    Staying { since: Instant, rest_shown: bool },
}

impl OsdBank {
    /// Raised on the channel on screen.
    pub fn raised<S>(channels: &Channels<S>) -> Self {
        let (bank, slot) = channels.on_air();
        OsdBank::Up { bank, slot }
    }

    /// Whether it takes the keys: up, not staying.
    pub fn is_up(&self) -> bool {
        matches!(self, OsdBank::Up { .. })
    }

    /// The bank and slot the border is round, while up.
    pub fn selection(&self) -> Option<(BankId, u32)> {
        match *self {
            OsdBank::Up { bank, slot } => Some((bank, slot)),
            _ => None,
        }
    }

    /// Whether it is on the glass at `now`: up, or staying until its fade
    /// is over.
    pub fn shown_at(&self, now: Instant) -> bool {
        match *self {
            OsdBank::Down => false,
            OsdBank::Up { .. } => true,
            OsdBank::Staying { since, .. } => hold_then_fade(since, now) > 0.0,
        }
    }

    /// How strongly the row of the channel on screen is drawn at `now`:
    /// [`OPACITY`] while up, and during the stay that strength held and
    /// faded as a notice's is.
    pub fn opacity_at(&self, now: Instant) -> f32 {
        match *self {
            OsdBank::Down => 0.0,
            OsdBank::Up { .. } => OPACITY,
            OsdBank::Staying { since, .. } => OPACITY * hold_then_fade(since, now),
        }
    }

    /// How strongly the rest of the column, its plate, its other rows and
    /// its foot, is drawn at `now`: [`OPACITY`] while up, and during the
    /// stay that strength fading from the moment the choice landed.
    pub fn rest_opacity_at(&self, now: Instant) -> f32 {
        match *self {
            OsdBank::Down => 0.0,
            OsdBank::Up { .. } => OPACITY,
            OsdBank::Staying { since, .. } => {
                let gone = now.saturating_duration_since(since).as_secs_f32()
                    / NOTICE_FADE.as_secs_f32();
                OPACITY * (1.0 - gone).clamp(0.0, 1.0)
            }
        }
    }

    /// A choice landed at `now`: up, it goes to its stay.
    pub fn landed(&mut self, now: Instant) {
        if self.is_up() {
            *self = OsdBank::Staying { since: now, rest_shown: true };
        }
    }

    /// Where the pager's view stands: the selection while up, the channel on
    /// screen otherwise. A selection whose bank has gone becomes the channel
    /// on screen, and one past where its bank's pages now reach comes back
    /// to their last row.
    pub fn anchor<S>(&mut self, pager: &BankPager, channels: &Channels<S>) -> (BankId, u32) {
        let OsdBank::Up { bank, slot } = self else {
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
        let OsdBank::Up { bank, slot } = self else {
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
        let OsdBank::Up { bank, slot } = self else {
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
    use crate::overlay::{NOTICE_FADE, NOTICE_HOLD};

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

    /// What the window does after each key: the view turns to the anchor.
    fn follow(osd: &mut OsdBank, pager: &mut BankPager, set: &Channels<u32>) {
        let (bank, slot) = osd.anchor(pager, set);
        pager.turn_to(bank, slot, set);
    }

    #[test]
    fn the_arrows_turn_the_page_at_its_edge_and_stop_at_the_banks_ends() {
        let (set, mut pager) = bank(13);
        let mut osd = OsdBank::raised(&set);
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
        let mut osd = OsdBank::raised(&set);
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
        let mut osd = OsdBank::Up { bank: 7, slot: 2 };
        assert_eq!(osd.anchor(&pager, &set), (0, 3));
        assert_eq!(osd.selection(), Some((0, 3)));
    }

    #[test]
    fn the_stay_lasts_as_long_as_a_notice_and_takes_no_keys() {
        let (set, _) = bank(13);
        let mut osd = OsdBank::raised(&set);
        let at = Instant::now();
        osd.landed(at);
        assert!(!osd.is_up());
        assert!(osd.shown_at(at + NOTICE_HOLD));
        assert!(!osd.shown_at(at + NOTICE_HOLD + NOTICE_FADE));
        let mut down = OsdBank::Down;
        down.landed(at);
        assert_eq!(down, OsdBank::Down, "a choice made with it down raises nothing");
        assert_eq!(osd.opacity_at(at), OPACITY);
        assert_eq!(osd.opacity_at(at + NOTICE_HOLD + NOTICE_FADE), 0.0);
    }

    /// After a choice the chosen row holds while the rest of the column
    /// fades at once.
    #[test]
    fn the_rest_fades_at_once_and_the_chosen_row_holds() {
        let (set, _) = bank(13);
        let mut osd = OsdBank::raised(&set);
        let at = Instant::now();
        assert_eq!(osd.rest_opacity_at(at), OPACITY, "up, all of it is drawn");
        osd.landed(at);
        assert_eq!(osd.rest_opacity_at(at), OPACITY);
        let half = osd.rest_opacity_at(at + NOTICE_FADE / 2);
        assert!(half > 0.0 && half < OPACITY, "{half}");
        assert_eq!(osd.rest_opacity_at(at + NOTICE_FADE), 0.0);
        assert_eq!(osd.opacity_at(at + NOTICE_FADE), OPACITY, "the chosen row holds");
    }
}
