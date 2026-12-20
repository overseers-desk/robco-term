//! The OSD bank: the bank raised over the glass when no bank is drawn, worked
//! by keys and gone once a choice is made.
//!
//! It is the second way of showing the bank, beside the chassis's drawn one,
//! and holds no pages of its own: the pages are [`BankPager`]'s, settled with
//! no bank drawn to slot numbers and to [`rows_held`]'s cap, and the channels
//! are [`Channels`]'. What is here is its state, the row its border is round,
//! and how the keys that move that row move it. The window's half, which keys
//! reach it and what a choice does, is `crate::window`'s.

use std::time::Instant;

use crate::bank::BankPager;
use crate::channels::{BankId, Channels};

/// How many rows of a page a glass `grid_rows` rows of text tall holds: the
/// foot, the plate's padding and a row of margin above and below take four,
/// and a page keeps one row however short the glass.
pub fn rows_held(grid_rows: usize) -> i32 {
    (i32::try_from(grid_rows).unwrap_or(i32::MAX) - 4).max(1)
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
    /// A choice landed at `since`. It shows the result and takes no keys,
    /// and is down once a notice raised at the same moment would have faded
    /// ([`crate::overlay::hold_then_fade`]).
    Staying { since: Instant },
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
            OsdBank::Staying { since } => crate::overlay::hold_then_fade(since, now) > 0.0,
        }
    }

    /// A choice landed at `now`: up, it goes to its stay.
    pub fn landed(&mut self, now: Instant) {
        if self.is_up() {
            *self = OsdBank::Staying { since: now };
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
    fn a_glass_holds_its_rows_less_four_and_never_less_than_one() {
        assert_eq!(rows_held(29), 25);
        assert_eq!(rows_held(5), 1);
        assert_eq!(rows_held(0), 1);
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
    }
}
