//! The bank: the channels, paginated.
//!
//! [`crate::channels::Channels`] holds the collection and this holds its
//! pages: how many rows a page has, how the rows are numbered, which page is
//! on view and what each of its rows reads. Neither draws anything. Whatever
//! shows the bank hands the pager a row count and a numbering
//! ([`BankPager::settle`]), draws [`BankPager::page`], and brings back the
//! slot that was pressed.
//!
//! The rows are a fixed-size window onto the slot space, paged. The pager
//! walks one flattened space over every bank the model holds, home's slots
//! first and then each attachment's, so the same two keys are the band switch
//! and the preset scroll. Stepping within one bank's own screenfuls views a
//! page without stealing the air: the channel on screen stays put until a
//! switch is pressed. The arithmetic here never moves the air at all --
//! crossing into another bank's stretch is a band switch, and what that
//! means for the channel on the air is
//! [`crate::window::TerminalSurface::step_bank`]'s.

use crate::channels::{BankId, Channels, CHANNEL_CAP};

/// Where the pager stands, resolved against the model as it is now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BankView {
    pub bank: BankId,
    /// Where its stretch of slots begins there.
    pub base: u32,
    pub page_count: i32,
    /// The last page stops at the cap.
    pub rows_on_page: u32,
}

/// How the rows of a page are numbered, and so which slot a digit chord
/// names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Numbering {
    /// Every page's rows read 1..N, as numerals engraved beside them do: the
    /// way a car stereo reuses its preset keys across FM1/FM2/FM3.
    PerPage,
    /// The slot's own number, whichever page holds it.
    Slot,
}

/// One slot of the page on view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageRow {
    pub channel: u32,
    /// The number the row shows, and so the number a chord types to name
    /// it.
    pub number: u32,
    /// Empty on a dark slot.
    pub title: String,
    /// A session stands here. A dark slot's press starts one.
    pub open: bool,
    /// This is the channel on screen.
    pub current: bool,
}

/// The page on view, as whatever shows the bank draws it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub bank: BankId,
    /// Top to bottom. Fewer than the row count under a band, which takes a
    /// row, and on the last page, which stops at the channel cap.
    pub rows: Vec<PageRow>,
    /// The bank's identity, heading each of its pages; `None` on the home
    /// bank.
    pub band: Option<String>,
    pub index: i32,
    pub count: i32,
}

/// The bank's own state: how many rows fit, how they are numbered, and which
/// page of the flattened slot space is showing.
#[derive(Clone, Debug)]
pub struct BankPager {
    /// Measured rather than bound: a live count would reflow the bank on
    /// every frame of a window drag.
    rows_visible: i32,
    numbering: Numbering,
    page_index: i32,
    /// The view as it stood when [`BankPager::refresh`] last looked, so a view
    /// that moved for any reason can be noticed once, in one place.
    last_view: Option<(BankId, u32)>,
}

impl Default for BankPager {
    fn default() -> Self {
        Self::new()
    }
}

impl BankPager {
    pub fn new() -> Self {
        BankPager {
            // Every slot on one page until a drawn bank measures how many
            // of them fit, so a chord typed at a set with no bank on show
            // names the channel it says rather than a key on a page.
            rows_visible: CHANNEL_CAP as i32,
            numbering: Numbering::Slot,
            page_index: 0,
            last_view: None,
        }
    }

    pub fn rows_visible(&self) -> i32 {
        self.rows_visible
    }

    pub fn page_index(&self) -> i32 {
        self.page_index
    }

    /// Takes the row count and the numbering of whatever shows the bank. A
    /// reflow that leaves the count where it was leaves the page there too,
    /// so a hand-picked page survives the window being nudged. Returns
    /// whether the count moved.
    ///
    /// `rows` is `None` on the pre-load beat, before there is anything to
    /// measure, and that settles nothing.
    pub fn settle<S>(
        &mut self,
        rows: Option<i32>,
        numbering: Numbering,
        channels: &Channels<S>,
    ) -> bool {
        let Some(rows) = rows else {
            return false;
        };
        self.numbering = numbering;
        if rows == self.rows_visible {
            return false;
        }
        self.rows_visible = rows;
        self.ensure_visible(channels);
        true
    }

    /// Resolves the flattened index against the model as it stands.
    pub fn view<S>(&self, channels: &Channels<S>) -> BankView {
        let table = channels.view_pages(self.rows_visible);
        // At least one page, however empty the model is.
        let page_count = table.iter().map(|v| v.count).sum::<i32>().max(1);
        // The page index only needs clamping here, at resolve time: nothing
        // else reads or reacts to it directly, so a second clamp elsewhere
        // would just repeat this one.
        let mut index = self.page_index.clamp(0, page_count - 1);
        let mut resolved = (0, 0u32, self.rows_visible);
        for view in &table {
            if index < view.count {
                resolved = (view.bank, (index * view.rows).max(0) as u32, view.rows);
                break;
            }
            index -= view.count;
        }
        let (bank, base, rows) = resolved;
        BankView {
            bank,
            base,
            page_count,
            rows_on_page: (rows.max(0) as u32).min(CHANNEL_CAP.saturating_sub(base)),
        }
    }

    /// The band switch and the preset scroll are the same two keys.
    pub fn step<S>(&mut self, direction: i32, channels: &Channels<S>) {
        let count = self.view(channels).page_count;
        self.page_index = (self.page_index + direction).clamp(0, count - 1);
    }

    /// The last slot `bank`'s pages reach, which is as far as a row can be
    /// walked to. Under slot numbers a chord names slots past it, the whole
    /// bank being its range, so a store can land beyond the pages.
    pub fn stretch<S>(&self, bank: BankId, channels: &Channels<S>) -> u32 {
        channels
            .view_pages(self.rows_visible)
            .iter()
            .find(|view| view.bank == bank)
            .map_or(0, |view| ((view.count * view.rows).max(0) as u32).min(CHANNEL_CAP))
    }

    /// The bank turns to the page holding `slot` of `bank`: that bank's
    /// stretch of the flattened space, then the page of the slot.
    pub fn turn_to<S>(&mut self, bank: BankId, slot: u32, channels: &Channels<S>) {
        let table = channels.view_pages(self.rows_visible);
        let mut flat = 0;
        for view in &table {
            if view.bank == bank {
                let local = (slot.saturating_sub(1) as i32).div_euclid(view.rows);
                self.page_index = flat + local.clamp(0, view.count - 1);
                return;
            }
            flat += view.count;
        }
    }

    /// The bank turns to the channel on the air.
    pub fn ensure_visible<S>(&mut self, channels: &Channels<S>) {
        self.turn_to(channels.current_bank(), channels.current_channel(), channels);
    }

    /// The slots the numbers on show name, as where they begin and how many
    /// there are. Engraved numerals name the page on view. A slot's own
    /// number names it from any page, so the stretch is the bank's: the
    /// whole of it and not the pages its channels have reached, a store
    /// being free to land on a slot no page shows yet.
    fn named<S>(&self, channels: &Channels<S>, view: &BankView) -> (u32, u32) {
        match self.numbering {
            Numbering::PerPage => (view.base, view.rows_on_page),
            Numbering::Slot => (0, channels.page_rows(view.bank, CHANNEL_CAP as i32) as u32),
        }
    }

    /// The number a row shows for `slot`, and so the number a chord types
    /// to name it: [`BankPager::absolute_slot`] run the other way.
    fn number_of<S>(&self, channels: &Channels<S>, view: &BankView, slot: u32) -> u32 {
        slot - self.named(channels, view).0
    }

    /// Whether the stretch of slots on view has moved since this was last
    /// called.
    ///
    /// Whatever re-labels the numerals abandons the digits typed against the
    /// old labels: they are never committed against the new ones. A flip of
    /// the pager is the ordinary way that happens, but not the only one. A
    /// bank collapsing under a detach shortens the flattened space, and the
    /// same index then falls in another bank's stretch of it, crossing a
    /// band with no key pressed at all; what the chord watches is therefore
    /// the stretch on view rather than the index that picked it.
    ///
    /// The bank and its base slot are two derived values, and this treats
    /// them as one question asked once. The surface calls it after anything
    /// that could have moved either, and cancels its chord when it answers
    /// true.
    pub fn refresh<S>(&mut self, channels: &Channels<S>) -> bool {
        let view = self.view(channels);
        let now = (view.bank, self.named(channels, &view).0);
        let moved = self.last_view.is_some_and(|was| was != now);
        self.last_view = Some(now);
        moved
    }

    /// The page on view: its rows, its bank's band, and where it stands
    /// among the pages.
    pub fn page<S>(&self, channels: &Channels<S>) -> Page {
        let view = self.view(channels);
        let on_view = view.bank == channels.current_bank();
        let rows = (1..=view.rows_on_page)
            .map(|row| {
                let channel = view.base + row;
                let title = channels.slot_title(view.bank, channel);
                PageRow {
                    channel,
                    number: self.number_of(channels, &view, channel),
                    open: title.is_some(),
                    title: title.map(String::from).unwrap_or_default(),
                    current: on_view && channels.current_channel() == channel,
                }
            })
            .collect();
        Page {
            bank: view.bank,
            rows,
            band: channels.bank_identity(view.bank),
            index: self.page_index.clamp(0, view.page_count - 1),
            count: view.page_count,
        }
    }

    /// A store targets any slot the numbers name, dark included; a select
    /// waits only on open ones.
    pub fn slot_prefix_exists<S>(&self, channels: &Channels<S>, buf: &str, store: bool) -> bool {
        let view = self.view(channels);
        let (base, count) = self.named(channels, &view);
        if store {
            return (1..=count).any(|n| {
                let s = n.to_string();
                s.len() > buf.len() && s.starts_with(buf)
            });
        }
        channels.page_slot_prefix_exists(view.bank, buf, base, count)
    }

    /// A number as the chord types it and the rows show it, to its absolute
    /// slot; 0 where the number names none.
    pub fn absolute_slot<S>(&self, channels: &Channels<S>, number: u32) -> u32 {
        let view = self.view(channels);
        let (base, count) = self.named(channels, &view);
        if number >= 1 && number <= count {
            base + number
        } else {
            0
        }
    }

    /// The press of a preset: a dark slot starts a session on it, an open one
    /// comes to the screen. The press lands on the bank on view, so this is
    /// where a viewed bank takes the air. Answers whether it landed.
    pub fn press<S>(
        &self,
        channels: &mut Channels<S>,
        channel: u32,
        session: impl FnOnce() -> Option<S>,
    ) -> bool {
        let bank = self.view(channels).bank;
        if channels.slot_title(bank, channel).is_none() {
            channels.open_channel(bank, channel, session)
        } else {
            channels.select_channel(bank, channel)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model() -> Channels<u32> {
        let mut set = Channels::new();
        set.start(|| Some(1));
        set
    }

    /// A pager as a drawn bank of `rows` rows settles it.
    fn pager(rows: i32, channels: &Channels<u32>) -> BankPager {
        let mut pager = BankPager::new();
        pager.settle(Some(rows), Numbering::PerPage, channels);
        pager.ensure_visible(channels);
        pager
    }

    #[test]
    fn the_numerals_restart_at_one_on_every_page() {
        let mut set = model();
        for slot in 2..=12 {
            set.open_channel(0, slot, || Some(slot));
        }
        let mut bank = pager(5, &set);
        bank.page_index = 0;
        let first = bank.page(&set);
        assert_eq!(first.rows[0].number, 1);
        assert_eq!(first.rows[0].channel, 1);
        assert_eq!(first.rows[4].channel, 5);

        bank.step(1, &set);
        let second = bank.page(&set);
        assert_eq!(second.rows[0].number, 1, "the keys are reused");
        assert_eq!(second.rows[0].channel, 6, "the slot behind them is not");
        // Twelve open slots fill three pages of five, and one page follows them.
        assert_eq!(second.count, 4);
    }

    #[test]
    fn the_last_page_stops_at_the_channel_cap() {
        let mut set = model();
        // A slot high enough that the flattened space runs five pages of
        // twenty; the last of them, based at 80, has 19 keys before the cap.
        set.open_channel(0, 95, || Some(95));
        let mut bank = pager(20, &set);
        bank.page_index = 4;
        let view = bank.view(&set);
        assert_eq!(view.base, 80);
        assert_eq!(view.rows_on_page, 19);
        assert_eq!(bank.page(&set).rows.len(), 19);
        assert_eq!(bank.absolute_slot(&set, 19), 99);
        assert_eq!(bank.absolute_slot(&set, 20), 0);
    }

    /// Within one bank's stretch, which is the whole of what this arithmetic
    /// decides: a step that crosses into another bank's is a band switch, and
    /// that is [`crate::window::TerminalSurface::step_bank`]'s to make.
    #[test]
    fn stepping_the_pager_within_a_bank_views_a_page_without_stealing_the_air() {
        let mut set = model();
        set.open_channel(0, 7, || Some(7));
        let mut bank = pager(3, &set);
        assert_eq!(set.banks().len(), 1, "one bank, so the step stays in it");
        let before = (set.current_bank(), set.current_channel());
        bank.step(-1, &set);
        assert_eq!(bank.view(&set).bank, before.0);
        assert_eq!((set.current_bank(), set.current_channel()), before);
        // ...and the marked row leaves with it.
        assert!(bank.page(&set).rows.iter().all(|r| !r.current));
    }

    #[test]
    fn the_bank_turns_to_the_channel_on_the_air() {
        let mut set = model();
        set.open_channel(0, 8, || Some(8));
        let bank = pager(3, &set);
        // Slot 8 is on the third page of three rows: (8-1)/3 = 2.
        assert_eq!(bank.page_index(), 2);
        assert_eq!(bank.view(&set).base, 6);
        let page = bank.page(&set);
        assert!(page.rows[1].current && !page.rows[0].current);
    }

    #[test]
    fn a_carrier_reads_its_attachment_on_the_page() {
        let mut set = model();
        set.open_channel(0, 2, || Some(2));
        set.attach(0, 1, "prime");
        let bank = pager(4, &set);
        assert_eq!(bank.page(&set).rows[0].title, "tmux -CC # @prime");
    }

    #[test]
    fn a_press_opens_a_dark_slot_and_selects_an_open_one() {
        let mut set = model();
        let bank = pager(5, &set);
        bank.press(&mut set, 4, || Some(44));
        assert_eq!(set.current_channel(), 4);
        assert_eq!(set.current().unwrap().session, 44);
        bank.press(&mut set, 1, || Some(0));
        assert_eq!(set.current_channel(), 1);
        assert_eq!(set.len(), 2, "an open slot is selected, not reopened");
    }

    #[test]
    fn a_store_chord_may_name_a_dark_slot_and_a_select_chord_may_not() {
        let mut set = model();
        set.open_channel(0, 12, || Some(12));
        let bank = pager(20, &set);
        // A select waits on "1" because slot 12 is open and 12 begins with 1.
        assert!(bank.slot_prefix_exists(&set, "1", false));
        // Nothing beginning with 2 is open, so a select chord commits at once.
        assert!(!bank.slot_prefix_exists(&set, "2", false));
        // A store waits on it anyway: key 20 is engraved on this page, and a
        // store may land on a dark slot.
        assert!(bank.slot_prefix_exists(&set, "2", true));
        assert!(
            !bank.slot_prefix_exists(&set, "20", true),
            "nothing is deeper"
        );
    }

    #[test]
    fn the_stretch_on_view_is_what_a_chord_watches() {
        let mut set = model();
        set.open_channel(0, 6, || Some(6));
        let mut bank = pager(3, &set);
        assert!(
            !bank.refresh(&set),
            "the first look establishes the baseline"
        );
        assert!(!bank.refresh(&set));
        assert_eq!(bank.page(&set).band, None);
        assert_eq!(bank.view(&set).rows_on_page, 3);
        bank.step(-1, &set);
        assert!(bank.refresh(&set), "the pager flipped");

        // A bank collapsing shortens the flattened space, and the same index
        // then falls in an attachment's stretch of it, with no key pressed.
        set.select_channel(0, 1);
        let attachment = set.attach(0, 1, "prime").unwrap();
        let window = tmux_cc::WindowId::parse("@1").unwrap();
        let pane = tmux_cc::PaneId::parse("%1").unwrap();
        set.open_tmux_window(attachment, &window, &pane, "vim", None, None, || Some(1));
        bank.ensure_visible(&set);
        bank.refresh(&set);
        assert_eq!(bank.view(&set).bank, attachment);
        // A managed bank's band costs its page a row; home carries none.
        assert_eq!(bank.page(&set).band, set.bank_identity(attachment));
        assert_eq!(bank.view(&set).rows_on_page, 2);
        set.collapse_bank(attachment, None);
        assert!(bank.refresh(&set), "the band changed under the numerals");
    }

    /// With every slot one page and no bank drawn, nothing shows which bank
    /// the pager views; a collapse elsewhere moves it off the one on the air
    /// until it is made to follow.
    #[test]
    fn a_collapse_leaves_the_view_off_the_air_until_it_follows() {
        let mut set = model();
        let mut attached = Vec::new();
        for (slot, name) in [(1, "a"), (2, "b"), (3, "c")] {
            set.open_channel(0, slot, || Some(slot));
            set.select_channel(0, slot);
            let bank = set.attach(0, slot, name).unwrap();
            let window = tmux_cc::WindowId::parse(&format!("@{slot}")).unwrap();
            let pane = tmux_cc::PaneId::parse(&format!("%{slot}")).unwrap();
            set.open_tmux_window(bank, &window, &pane, "vim", None, None, || Some(slot));
            attached.push(bank);
        }
        let (a, b) = (attached[0], attached[1]);
        set.select_bank(b);
        let mut bank = BankPager::new();
        assert_eq!(bank.rows_visible(), CHANNEL_CAP as i32, "every slot one page");
        bank.ensure_visible(&set);
        assert_eq!(bank.view(&set).bank, b);
        set.collapse_bank(a, None);
        assert_eq!(set.current_bank(), b, "the air did not move");
        assert_ne!(bank.view(&set).bank, b, "the view slid onto a neighbour");
        bank.ensure_visible(&set);
        assert_eq!(bank.view(&set).bank, b);
    }

    /// A bank that stops being drawn takes its engraved numerals with it:
    /// the pages keep the count it stood at, and a chord names the channel
    /// itself from either of them.
    #[test]
    fn a_bank_no_longer_drawn_leaves_the_chord_naming_the_channel() {
        let mut set = model();
        for slot in 2..=15 {
            set.open_channel(0, slot, || Some(slot));
        }
        set.select_channel(0, 15);
        let mut bank = pager(13, &set);
        assert_eq!(bank.absolute_slot(&set, 2), 15, "the second key of page two");
        assert!(!bank.settle(Some(13), Numbering::Slot, &set), "the count stands");
        for page in 0..2 {
            bank.page_index = page;
            assert_eq!(bank.absolute_slot(&set, 2), 2, "page {page}");
            assert_eq!(bank.absolute_slot(&set, 14), 14, "page {page}");
        }
        // Fifteen channels reach three pages; a store names a slot past them.
        assert_eq!(bank.view(&set).page_count, 3);
        assert_eq!(bank.absolute_slot(&set, 40), 40);
        assert!(bank.slot_prefix_exists(&set, "4", true));
    }

    #[test]
    fn a_reflow_that_keeps_the_row_count_keeps_the_hand_picked_page() {
        let mut set = model();
        for slot in 2..=9 {
            set.open_channel(0, slot, || Some(slot));
        }
        let mut bank = BankPager::new();
        assert!(bank.settle(Some(3), Numbering::PerPage, &set));
        bank.page_index = 1;
        // A nudge too small to change the count leaves the page alone.
        assert!(!bank.settle(Some(3), Numbering::PerPage, &set));
        assert_eq!(bank.rows_visible(), 3);
        assert_eq!(bank.page_index(), 1);
        // A drag that does change it turns the bank back to the air.
        assert!(bank.settle(Some(15), Numbering::PerPage, &set));
        assert_eq!(bank.page_index(), 0);
        // The beat before there is anything to measure settles nothing.
        assert!(!bank.settle(None, Numbering::Slot, &set));
        assert_eq!(bank.absolute_slot(&set, 1), 1);
        assert_eq!(bank.rows_visible(), 15);
    }

    /// The number a row shows is the number that names it, on every page
    /// and under both numberings.
    #[test]
    fn the_number_a_row_shows_names_that_row() {
        let mut set = model();
        for slot in 2..=15 {
            set.open_channel(0, slot, || Some(slot));
        }
        for numbering in [Numbering::PerPage, Numbering::Slot] {
            let mut bank = BankPager::new();
            bank.settle(Some(13), numbering, &set);
            for page in 0..2 {
                bank.page_index = page;
                for row in bank.page(&set).rows {
                    assert_eq!(
                        bank.absolute_slot(&set, row.number),
                        row.channel,
                        "{numbering:?}, page {page}"
                    );
                }
            }
        }
        // Engraved numerals name the page on view and nothing off it.
        let mut bank = pager(13, &set);
        bank.page_index = 1;
        assert_eq!(bank.absolute_slot(&set, 2), 15);
        assert_eq!(bank.absolute_slot(&set, 14), 0);
        // A slot's own number names it from either page, a dark slot no
        // page has reached included.
        bank.settle(Some(13), Numbering::Slot, &set);
        for page in 0..2 {
            bank.page_index = page;
            assert_eq!(bank.absolute_slot(&set, 2), 2);
            assert_eq!(bank.absolute_slot(&set, 14), 14);
            assert_eq!(bank.absolute_slot(&set, 99), 99);
            assert!(bank.slot_prefix_exists(&set, "9", true));
        }
    }
}
