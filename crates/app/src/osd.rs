//! The OSD bank: the bank raised over the glass when no bank is drawn, worked
//! by keys and, once a choice is made, left to fade.
//!
//! It is the second way of showing the bank, beside the chassis's drawn one,
//! and holds no pages of its own: the pages are [`BankPager`]'s, settled with
//! no bank drawn to slot numbers and to [`rows_held`]'s cap, and the channels
//! are [`Channels`]'. What is here is its state, the row its border is round,
//! and how the keys that move that row move it, and its picture as a column of
//! lines in cells of its own type ([`column`], [`face`]). The window's half, which
//! keys reach it, what a choice does and where the column stands on the glass,
//! is `crate::window`'s; painting the column is `crate::chrome`'s.

use std::time::Instant;

use term::grid::char_width;

use crate::bank::{BankPager, Page};
use crate::channels::{BankId, Channels};
use crate::overlay::{hold_then_fade, NOTICE_FADE};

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

/// The rows of the glass the foot takes.
const FOOT_ROWS: usize = 1;
/// The plate's padding, in rows of the OSD bank's type: half a row above its
/// first line and half below its last.
pub const PADDING_ROWS: usize = 1;
/// The rows kept clear above the plate, and as many below.
const MARGIN_ROWS: usize = 1;

/// How many rows of a page a glass `height` physical pixels tall holds, in
/// rows `row_height` pixels tall ([`row_height`]): what is left once the
/// foot, the plate's padding and the margin above and below are taken, and
/// one row however short the glass.
pub fn rows_held(height: u32, row_height: u32) -> i32 {
    let rows = (height / row_height.max(1)) as usize;
    let taken = FOOT_ROWS + PADDING_ROWS + 2 * MARGIN_ROWS;
    (i32::try_from(rows.saturating_sub(taken)).unwrap_or(i32::MAX)).max(1)
}

/// How strongly the OSD bank is drawn while up, plate and lines as one.
/// Stronger than a notice's: the column is text laid over the session's, and
/// at a notice's strength the text under it reads through and tangles with
/// its own.
pub const OPACITY: f32 = 0.92;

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

/// The cells a row's number takes: as many as the widest slot number, 99.
const NUMBER_CELLS: usize = 2;
/// The cells between a row's number and its title.
const GAP_CELLS: usize = 2;

/// One line of the OSD bank's column, in cells of the OSD bank's type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    /// Set at full strength: the channel on screen, and a bank's band. Every
    /// other line is dimmer.
    pub strong: bool,
    /// The row of the channel on screen, which stays after a choice while
    /// the rest of the column fades ([`OsdBank::Staying`]).
    pub on_screen: bool,
    /// The selection's border is round this line.
    pub selected: bool,
}

impl Line {
    /// Each character that takes a cell, with the cell it starts in. A wide
    /// character takes the next cell as well; one that takes none is left
    /// out, there being no cell to strike it in.
    pub fn glyphs(&self) -> impl Iterator<Item = (usize, char)> + '_ {
        self.text
            .chars()
            .scan(0, |at, c| {
                let start = *at;
                *at += cells_of(c);
                Some((start, c))
            })
            .filter(|&(_, c)| cells_of(c) > 0)
    }
}

/// The OSD bank's picture: the band heading the page where the bank has one,
/// the page's rows, and the foot, top to bottom; `width` is the cells the
/// widest of them may take.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    pub lines: Vec<Line>,
    pub width: usize,
}

impl Column {
    /// The rows of the glass its plate covers: its lines and the padding.
    pub fn rows(&self) -> usize {
        self.lines.len() + PADDING_ROWS
    }
}

/// The cells a character takes on the grid, by [`char_width`]; a control
/// character takes none.
fn cells_of(c: char) -> usize {
    char_width(c).max(0) as usize
}

/// `text` cut to at most `cells` cells. A wide character that would cross
/// the cut goes, with whatever follows it.
fn cut(text: &str, cells: usize) -> String {
    let mut used = 0;
    text.chars()
        .take_while(|&c| {
            used += cells_of(c);
            used <= cells
        })
        .collect()
}

/// The OSD bank's picture of `page`: each row its number, then its title cut
/// to `title_cells` cells (`general.led_characters`, the measure a strip's
/// window cuts to), the channel on screen strong, a border round
/// `selection` where this page holds it, and the foot reading the page and
/// the page count.
///
/// `page` is [`BankPager::page`], the value a drawn bank's strips are built
/// from too, and the window builds it afresh on every frame: a title the
/// model takes is in the next column as it is in the next strip.
pub fn column(page: &Page, selection: Option<(BankId, u32)>, title_cells: usize) -> Column {
    let foot = format!("{}/{}", page.index + 1, page.count);
    let width = (NUMBER_CELLS + GAP_CELLS + title_cells).max(foot.len());
    let band = page.band.iter().map(|band| Line {
        text: cut(band, width),
        strong: true,
        on_screen: false,
        selected: false,
    });
    let rows = page.rows.iter().map(|row| {
        let number = format!("{:>w$}", row.number, w = NUMBER_CELLS);
        let title = cut(&row.title, title_cells);
        Line {
            text: if title.is_empty() {
                number
            } else {
                format!("{number}{:w$}{title}", "", w = GAP_CELLS)
            },
            strong: row.current,
            on_screen: row.current,
            selected: selection == Some((page.bank, row.channel)),
        }
    });
    let foot = Line {
        text: format!("{foot:>width$}"),
        strong: false,
        on_screen: false,
        selected: false,
    };
    Column {
        lines: band.chain(rows).chain(std::iter::once(foot)).collect(),
        width,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bank::{Numbering, PageRow};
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
        assert_eq!(rows_held(29 * 32, 32), 25);
        assert_eq!(rows_held(29 * 32 + 31, 32), 25, "a part row holds nothing");
        assert_eq!(rows_held(5 * 32, 32), 1);
        assert_eq!(rows_held(0, 32), 1);
        let mut cfg = config::Config::default();
        cfg.chassis = config::presets::chassis_kit(config::ChassisName::Multisync);
        cfg.chassis.bank_font_name = "NO_SUCH_FACE".to_string();
        let unifont = face(&cfg);
        assert_eq!(unifont.name, "UNIFONT", "an unknown face is the multisync kit's, Unifont");
        assert_eq!(row_height(unifont, 1.0), 16 * TYPE_SCALE, "Unifont is 16 pixels tall");
        assert_eq!(type_scale(1.5), (1.5 * TYPE_SCALE as f64).round() as u32);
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

    fn row(channel: u32, title: &str, current: bool) -> PageRow {
        PageRow {
            channel,
            number: channel,
            title: title.to_string(),
            open: !title.is_empty(),
            current,
        }
    }

    fn texts(column: &Column) -> Vec<&str> {
        column.lines.iter().map(|line| line.text.as_str()).collect()
    }

    /// Each row its number then its title,
    /// an empty slot its number alone, the channel on screen strong, the
    /// border round the selection, and the foot reading the page and the
    /// page count at the right.
    #[test]
    fn a_column_reads_as_the_sketch() {
        let page = Page {
            bank: 0,
            rows: vec![
                row(12, "vim", false),
                row(13, "bash", true),
                row(14, "", false),
                row(15, "htop", false),
            ],
            band: None,
            index: 0,
            count: 2,
        };
        let column = column(&page, Some((0, 15)), 12);
        assert_eq!(column.width, 16);
        assert_eq!(
            texts(&column),
            ["12  vim", "13  bash", "14", "15  htop", "             1/2"]
        );
        let strong: Vec<bool> = column.lines.iter().map(|line| line.strong).collect();
        assert_eq!(strong, [false, true, false, false, false]);
        let selected: Vec<bool> = column.lines.iter().map(|line| line.selected).collect();
        assert_eq!(selected, [false, false, false, true, false]);
        assert_eq!(column.rows(), 6, "five lines and the padding");

        let elsewhere = super::column(&page, Some((1, 15)), 12);
        assert!(elsewhere.lines.iter().all(|line| !line.selected), "another bank's slot");
        let staying = super::column(&page, None, 12);
        assert!(staying.lines.iter().all(|line| !line.selected), "no border in the stay");
    }

    /// A tmux or SSH bank's band heads its page, strong and never selected.
    #[test]
    fn a_band_heads_the_page() {
        let page = Page {
            bank: 3,
            rows: vec![row(1, "top", true)],
            band: Some("tmux one".to_string()),
            index: 2,
            count: 3,
        };
        let column = column(&page, Some((3, 1)), 12);
        assert_eq!(texts(&column), ["tmux one", " 1  top", "             3/3"]);
        assert!(column.lines[0].strong && !column.lines[0].selected);
        assert!(column.lines[1].selected);
    }

    /// A title is measured in cells: a wide character takes two, and the cut
    /// counts cells, leaving out a wide character that would cross it.
    #[test]
    fn a_title_is_cut_in_cells() {
        let page = Page {
            bank: 0,
            rows: vec![row(1, "日本語", false), row(2, "abcdefg", false)],
            band: None,
            index: 0,
            count: 1,
        };
        let column = column(&page, None, 5);
        assert_eq!(texts(&column)[..2], [" 1  日本", " 2  abcde"]);
        let glyphs: Vec<(usize, char)> = column.lines[0].glyphs().collect();
        assert_eq!(glyphs, [(0, ' '), (1, '1'), (2, ' '), (3, ' '), (4, '日'), (6, '本')]);
    }

    /// The cap and the column are one rule: a page of as many rows as a
    /// glass holds, under a band, lays out to a plate that leaves a row of
    /// its type clear above and below.
    #[test]
    fn a_page_of_the_rows_held_fits_its_glass() {
        let line = row_height(face(&config::Config::default()), 1.0);
        for height in [5 * line, 12 * line + 7, 29 * line, 900] {
            let held = rows_held(height, line) as u32;
            let page = Page {
                bank: 1,
                rows: (1..held).map(|slot| row(slot, "sh", slot == 1)).collect(),
                band: Some("tmux".to_string()),
                index: 0,
                count: 1,
            };
            let column = column(&page, None, 12);
            let taken = (column.rows() + 2 * MARGIN_ROWS) as u32 * line;
            assert!(taken <= height && height - taken < line, "{height} pixels");
        }
    }

    /// The OSD bank follows a channel's title as live as the chassis does:
    /// both are built from the pager's page as the model stands, each frame,
    /// so a title the model takes while the OSD bank is up is in the next
    /// column with nothing called between but the build itself.
    #[test]
    fn a_title_set_while_up_is_in_the_next_column() {
        let (mut set, pager) = bank(13);
        let osd = OsdBank::raised(&set);
        set.set_title(0, 3, "vim");
        let page = pager.page(&set);
        assert!(texts(&column(&page, osd.selection(), 12)).contains(&" 3  vim"));

        set.set_title(0, 3, "htop");
        let page = pager.page(&set);
        let lines = column(&page, osd.selection(), 12);
        assert!(texts(&lines).contains(&" 3  htop"), "{:?}", texts(&lines));
        assert!(lines.lines.iter().any(|line| line.selected && line.text == " 3  htop"));
    }
}
