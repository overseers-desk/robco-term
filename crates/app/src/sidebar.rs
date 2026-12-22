//! The sidebar: the bank as a list on the glass, in the left columns of the
//! screen and in the screen's own cells.
//!
//! It holds no pages of its own: the pages are [`crate::bank::BankPager`]'s.
//! [`Sidebar`] says how many columns the list takes and how many rows a page
//! of it holds, lays a [`Page`] out as cells, says which slot stands at a
//! cell, and takes a drag of its rule, which moves a column at a time and
//! the session's edge with it. The window draws those cells into the picture the CRT chain is
//! given, beside the session's grid and never in it: the session has the
//! columns to their right, and a copy of the screen holds none of them.

use config::Config;
use term::{Cell, CellGrid, Scheme};

use crate::bank::Page;

/// The cells a slot's number takes, right-aligned: the bank holds two-digit
/// slots.
const NUMBER_CELLS: usize = 2;

/// The rule between the list and the session.
const RULE: char = '│';

/// The fewest cells a drag leaves a title: the least `general.led_characters`
/// a drawn bank's seam leaves it.
const MIN_TITLE_CELLS: usize = chassis::displays::led::MIN_LED_CHARACTERS as usize;

/// The sidebar in one window.
pub struct Sidebar {
    /// The cells a title is cut to, `general.led_characters`.
    title_cells: usize,
    folded: bool,
    /// The rule is held and follows the pointer.
    dragging: bool,
}

impl Sidebar {
    /// The sidebar as `cfg` asks for it, unfolded.
    pub fn new(cfg: &Config) -> Self {
        let mut sidebar = Sidebar { title_cells: 0, folded: false, dragging: false };
        sidebar.configure(cfg);
        sidebar
    }

    /// Take the settings a reload brings.
    pub fn configure(&mut self, cfg: &Config) {
        self.title_cells = cfg.general.led_characters.max(0) as usize;
    }

    pub fn is_folded(&self) -> bool {
        self.folded
    }

    /// Fold the list away, the session taking its columns, or bring it back.
    pub fn set_folded(&mut self, folded: bool) {
        self.folded = folded;
    }

    /// The columns of the glass the list takes, its rule included: none
    /// while it is folded.
    pub fn columns(&self) -> usize {
        if self.folded {
            0
        } else {
            NUMBER_CELLS + 1 + self.title_cells + 1
        }
    }

    /// The rows a page holds on a glass `glass_rows` tall: every row but the
    /// last, which is the page's foot.
    pub fn page_rows(&self, glass_rows: usize) -> i32 {
        glass_rows.saturating_sub(1).max(1) as i32
    }

    /// The row of the list where `page`'s first slot stands: below the band
    /// where the page has one.
    fn first_row(page: &Page) -> usize {
        usize::from(page.band.is_some())
    }

    /// `page` as the list's cells, `glass_rows` rows of [`Self::columns`]:
    /// the band where the page has one, each slot's number and title, the
    /// channel on screen in inverse video and a dark slot's number dim, the
    /// page and the page count on the last row where there is more than one
    /// page, and the rule down the right.
    pub fn cells(&self, page: &Page, glass_rows: usize, scheme: &Scheme) -> CellGrid {
        let cols = self.columns();
        let mut grid = CellGrid::new(cols, glass_rows, scheme);
        if cols == 0 || glass_rows == 0 {
            return grid;
        }
        let plain = Cell::blank(scheme);
        let dim = Cell { fg: term::color::dim(scheme.foreground, scheme.dim_factor), ..plain };
        let inverse = Cell { fg: opaque(scheme.background), bg: scheme.foreground, ..plain };
        let text = cols - 1;
        let first = Self::first_row(page);

        if let Some(band) = page.band.as_deref() {
            write(grid.row_mut(0), 0, text, band, plain);
        }
        for (i, slot) in page.rows.iter().enumerate() {
            let row = first + i;
            if row + 1 >= glass_rows {
                break;
            }
            let cell = match (slot.current, slot.open) {
                (true, _) => inverse,
                (false, true) => plain,
                (false, false) => dim,
            };
            let cells = grid.row_mut(row);
            cells[..text].fill(cell);
            write(cells, 0, NUMBER_CELLS, &format!("{:>NUMBER_CELLS$}", slot.number), cell);
            write(cells, NUMBER_CELLS + 1, text, &slot.title, cell);
        }
        if page.count > 1 {
            let foot = format!("{}/{}", page.index + 1, page.count);
            let start = text.saturating_sub(crate::osd::cut(&foot, text).chars().count());
            write(grid.row_mut(glass_rows - 1), start, text, &foot, dim);
        }
        for row in 0..glass_rows {
            grid.row_mut(row)[text] = Cell { c: RULE, ..dim };
        }
        grid
    }

    /// Whether a point `col` cells from the list's left is on the rule's grab
    /// strip: the rule's own cell and half the cell at its left. No cell of
    /// the session is part of it.
    fn on_rule(&self, col: f64) -> bool {
        let rule = self.columns().saturating_sub(1) as f64;
        !self.folded && (rule - 0.5..rule + 1.0).contains(&col)
    }

    /// A press `col` cells from the list's left. Answers whether it took
    /// hold of the rule.
    pub fn rule_pressed(&mut self, col: f64) -> bool {
        self.dragging = self.on_rule(col);
        self.dragging
    }

    /// The pointer `col` cells from the list's left: the title's width
    /// where a drag has just moved it, and whether the rule claims the
    /// pointer. A held rule stands in the cell under the pointer, the list
    /// taking no more than `room` columns and its titles no fewer than
    /// [`MIN_TITLE_CELLS`] cells.
    pub fn rule_moved(&mut self, col: f64, room: usize) -> (Option<usize>, bool) {
        if !self.dragging {
            return (None, self.on_rule(col));
        }
        let fixed = (NUMBER_CELLS + 1) as i64;
        let most = (room as i64 - fixed - 1).max(MIN_TITLE_CELLS as i64);
        let title = (col.floor() as i64 - fixed).clamp(MIN_TITLE_CELLS as i64, most) as usize;
        let moved = title != self.title_cells;
        self.title_cells = title;
        (moved.then_some(title), true)
    }

    /// The rule is let go where it stands.
    pub fn rule_released(&mut self) {
        self.dragging = false;
    }

    pub fn is_dragging(&self) -> bool {
        self.dragging
    }

    /// The slot whose row of the list stands at `col`, `row` of its cells.
    pub fn slot_at(&self, page: &Page, col: usize, row: usize) -> Option<u32> {
        if col >= self.columns() {
            return None;
        }
        let slot = page.rows.get(row.checked_sub(Self::first_row(page))?)?;
        Some(slot.channel)
    }
}

/// `color`, or black where it is the transparent default background: an
/// inverse row's type has to be drawn in something.
fn opaque(color: term::color::Rgba) -> term::color::Rgba {
    if color[3] == 0.0 {
        [0.0, 0.0, 0.0, 1.0]
    } else {
        color
    }
}

/// Strike `text` into `cells` from cell `start`, stopping before cell `end`,
/// each character in `look`. A wide character keeps the cell after it clear.
fn write(cells: &mut [Cell], start: usize, end: usize, text: &str, look: Cell) {
    let room = end.saturating_sub(start);
    let cut = crate::osd::cut(text, room);
    for (at, c) in crate::osd::glyphs(&cut) {
        if let Some(cell) = cells.get_mut(start + at) {
            *cell = Cell { c, ..look };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bank::PageRow;

    fn sidebar(title_cells: usize) -> Sidebar {
        Sidebar { title_cells, folded: false, dragging: false }
    }

    fn row(channel: u32, title: &str, current: bool) -> PageRow {
        PageRow { channel, number: channel, title: title.into(), open: !title.is_empty(), current }
    }

    fn page(band: Option<&str>, count: i32) -> Page {
        Page {
            bank: 0,
            rows: vec![row(1, "bash", false), row(2, "vim", true), row(3, "", false)],
            band: band.map(String::from),
            index: 0,
            count,
        }
    }

    fn line(grid: &CellGrid, row: usize) -> String {
        grid.row(row).iter().map(|cell| cell.c).collect()
    }

    #[test]
    fn it_takes_its_number_its_title_and_its_rule_and_nothing_folded() {
        let mut bar = sidebar(8);
        assert_eq!(bar.columns(), 12);
        bar.set_folded(true);
        assert_eq!(bar.columns(), 0);
    }

    #[test]
    fn a_page_is_lettered_row_by_row_with_the_rule_down_its_right() {
        let scheme = Scheme::default();
        let grid = sidebar(8).cells(&page(None, 1), 5, &scheme);
        assert_eq!(line(&grid, 0), " 1 bash    │");
        assert_eq!(line(&grid, 1), " 2 vim     │");
        assert_eq!(line(&grid, 2), " 3         │");
        assert_eq!(line(&grid, 4), "           │", "one page shows no foot");
        // The channel on screen is in inverse video across the list's width.
        assert_eq!(grid.row(1)[0].bg, scheme.foreground);
        assert_ne!(grid.row(0)[0].bg, scheme.foreground);
        assert_ne!(grid.row(1)[11].bg, scheme.foreground, "the rule stays the rule");
    }

    #[test]
    fn the_rule_is_held_by_its_own_cell_and_follows_the_pointer_a_column_at_a_time() {
        let mut bar = sidebar(12);
        // Its rule is the sixteenth cell; the session's first column is none of it.
        assert!(!bar.rule_pressed(16.2), "the session's first column is the session's");
        assert!(!bar.rule_pressed(14.2));
        assert_eq!(bar.rule_moved(15.5, 40), (None, true), "at rest over it the rule claims the pointer");
        assert!(bar.rule_pressed(15.5));
        assert_eq!(bar.rule_moved(15.9, 40), (None, true), "within its cell nothing moves");
        assert_eq!(bar.rule_moved(18.1, 40), (Some(15), true));
        assert_eq!(bar.columns(), 19);
        assert_eq!(bar.rule_moved(2.0, 40), (Some(MIN_TITLE_CELLS), true), "a title keeps its least");
        assert_eq!(bar.rule_moved(90.0, 40), (Some(36), true), "and the session its room");
        bar.rule_released();
        assert_eq!(bar.rule_moved(50.0, 40), (None, false));
        assert_eq!(bar.columns(), 40);
    }

    #[test]
    fn a_long_title_is_cut_and_more_pages_show_a_foot() {
        let scheme = Scheme::default();
        let mut long = page(None, 3);
        long.rows[0].title = "a-very-long-title".into();
        let grid = sidebar(8).cells(&long, 5, &scheme);
        assert_eq!(line(&grid, 0), " 1 a-very-l│");
        assert_eq!(line(&grid, 4), "        1/3│");
    }

    #[test]
    fn a_band_heads_the_page_and_the_slots_stand_below_it() {
        let scheme = Scheme::default();
        let bar = sidebar(8);
        let banded = page(Some("tmux main"), 1);
        let grid = bar.cells(&banded, 6, &scheme);
        assert_eq!(line(&grid, 0), "tmux main  │");
        assert_eq!(line(&grid, 1), " 1 bash    │");
        assert_eq!(bar.slot_at(&banded, 0, 0), None, "the band is no slot");
        assert_eq!(bar.slot_at(&banded, 3, 2), Some(2));
        assert_eq!(bar.slot_at(&page(None, 1), 0, 2), Some(3));
        assert_eq!(bar.slot_at(&page(None, 1), 12, 0), None, "past the rule is the session");
        assert_eq!(bar.slot_at(&page(None, 1), 0, 3), None, "below the page is no slot");
    }
}
