//! The ceefax, BBC Ceefax teletext of the 80s: the page raised is a channel
//! index, an opaque 40 x 25 Teletext page across the glass in the Teletext
//! colours, its header clock ticking each second, a double-height title, the
//! page's channels numbered down it and the Fastext row at its foot. A
//! choice takes the page away at once and shows the channel's number in the
//! corner, as does a channel chosen with the page down.

use std::time::Instant;

use chrono::Datelike;
use term::CellMetrics;

use crate::bank::Page;
use crate::channels::BankId;

use super::glass::Glass;
use super::clock::{ClockFormat, ClockTurns};
use super::mark::{pending_picture, ChannelMark, MarkLook};
use super::picture::{Item, Picture};
use super::{cut, glyphs, pending_text, Choice, FrameCtx, OnAir, OsdState, OsdStyle};

/// The Teletext page's columns and rows.
pub const COLUMNS: usize = 40;
pub const ROWS: usize = 25;
/// The rows that hold no channel: the header, the title's two, the blank
/// under it and the Fastext row.
const FRAME_ROWS: usize = 5;

/// The Teletext colours used here, straight RGBA.
const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const GREEN: [f32; 4] = [0.0, 1.0, 0.0, 1.0];
const YELLOW: [f32; 4] = [1.0, 1.0, 0.0, 1.0];
const BLUE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
const CYAN: [f32; 4] = [0.0, 1.0, 1.0, 1.0];
const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];

/// The number in the corner: yellow Teletext double height.
pub const LOOK: MarkLook = MarkLook {
    color: YELLOW,
    number_scale: 0.12,
    height_ratio: 2,
    shadow: Some([0.0, 0.0, 0.0, 0.8]),
};

/// The Fastext row: each key's colour, its label and the column it starts in.
const FASTEXT: [([f32; 4], &str, usize); 4] =
    [(RED, "Prev", 1), (GREEN, "Next", 11), (YELLOW, "Enter", 21), (CYAN, "Exit", 31)];

/// The column a row's number starts in, the cells it takes, and the column
/// its title starts in.
const NUMBER_COLUMN: usize = 1;
const NUMBER_CELLS: usize = 2;
const TITLE_COLUMN: usize = 5;

/// The ceefax's half of the OSD: the mark it shows, and while the page is up
/// its clock's turns.
#[derive(Debug, Default)]
pub struct Ceefax {
    mark: Option<ChannelMark>,
    clock: ClockTurns,
}

impl OsdStyle for Ceefax {
    /// The rows left once the page's own are taken, fewer on a short glass.
    fn page_rows(&self, glass: &Glass, cell: CellMetrics) -> i32 {
        (Grid::on(glass, cell).rows - FRAME_ROWS) as i32
    }

    fn raised(&mut self, _: Instant, _: OnAir) {
        self.mark = None;
        self.clock = ClockTurns::default();
    }

    fn choice_landed(&mut self, now: Instant, _: bool, _: Choice, on_air: OnAir) {
        self.mark = Some(ChannelMark::new(now, on_air.slot));
        self.clock = ClockTurns::default();
    }

    fn lowered(&mut self, _: Instant) {
        self.mark = None;
        self.clock = ClockTurns::default();
    }

    fn frame(&self, state: &OsdState, ctx: &FrameCtx) -> Option<Picture> {
        if state.is_up() {
            return Some(page_picture(ctx));
        }
        if let Some(digits) = ctx.pending {
            return pending_picture(digits, ctx, &LOOK);
        }
        self.mark?.picture(ctx, &LOOK)
    }

    /// While the page is up, a frame each time the header clock turns; down,
    /// the mark's own changes, one frame more to draw it gone, then nothing.
    fn frame_drawn(&mut self, now: Instant, wall: chrono::NaiveDateTime, state: &OsdState) -> Option<Instant> {
        if state.is_up() {
            return Some(self.clock.next(now, wall, ClockFormat::HoursMinutesSeconds));
        }
        self.clock = ClockTurns::default();
        let next = self.mark?.next_change(now);
        if next.is_none() {
            self.mark = None;
            return Some(now);
        }
        next
    }
}

/// The header row at `wall`, 40 columns: the page number, the service, the
/// date and the clock, a blank column at each end. A number being typed
/// takes the page number's four cells, as a set showed the digits of a page
/// asked for there: `P1- `.
pub fn header(wall: chrono::NaiveDateTime, pending: Option<&str>) -> String {
    let page = match pending {
        Some(digits) => cut(&format!("P{}", pending_text(digits)), PAGE_CELLS),
        None => "P100".to_string(),
    };
    format!(
        " {page:<PAGE_CELLS$}  CEEFAX 100  {} {:02} {}  {} ",
        wall.weekday(),
        wall.day(),
        wall.format("%b"),
        ClockFormat::HoursMinutesSeconds.text(wall)
    )
}

/// The cells the header's page number takes.
const PAGE_CELLS: usize = 4;

/// The column the header's clock starts in.
const CLOCK_COLUMN: usize = 31;

/// The page's grid on the glass: its top-left, the magnification of the
/// face across and down, and how many rows it has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Grid {
    x: i32,
    y: i32,
    cell: CellMetrics,
    scale: (u32, u32),
    rows: usize,
}

impl Grid {
    /// The grid centred in what the glass shows whole: the face magnified by
    /// the largest whole multiples that fit its 40 x 25 cells, never more
    /// than twice as tall as wide. A glass too short for 25 rows at the
    /// face's own size takes as many as it holds, never fewer than the
    /// page's own and one channel.
    fn on(glass: &Glass, cell: CellMetrics) -> Grid {
        let [ix, iy, iw, ih] = glass.inset_rect();
        let (cw, ch) = (f64::from(cell.width.max(1)), f64::from(cell.height.max(1)));
        let fit_x = (iw / (COLUMNS as f64 * cw)).floor().max(0.0) as u32;
        let fit_y = (ih / (ROWS as f64 * ch)).floor().max(0.0) as u32;
        let sx = fit_x.min(fit_y).max(1);
        let sy = fit_y.min(2 * sx).max(1);
        let rows = if fit_y >= 1 {
            ROWS
        } else {
            ((ih / ch).floor() as usize).clamp(FRAME_ROWS + 1, ROWS)
        };
        let (width, height) = (COLUMNS as f64 * cw * f64::from(sx), rows as f64 * ch * f64::from(sy));
        Grid {
            x: (ix + (iw - width) / 2.0).floor() as i32,
            y: (iy + (ih - height) / 2.0).floor() as i32,
            cell,
            scale: (sx, sy),
            rows,
        }
    }

    fn cell_size(&self) -> (i32, i32) {
        ((self.cell.width * self.scale.0) as i32, (self.cell.height * self.scale.1) as i32)
    }

    /// The top-left of cell (`column`, `row`).
    fn at(&self, column: usize, row: usize) -> (i32, i32) {
        let (w, h) = self.cell_size();
        (self.x + column as i32 * w, self.y + row as i32 * h)
    }

    /// `text` from cell (`column`, `row`) in `color`, double height where
    /// `double` says, taking that row and the next.
    fn text(&self, column: usize, row: usize, text: &str, color: [f32; 4], double: bool) -> Item {
        let (sx, sy) = self.scale;
        Item::Text {
            origin: self.at(column, row),
            glyphs: glyphs(text).collect(),
            cell: self.cell,
            scale: (sx, if double { 2 * sy } else { sy }),
            color,
        }
    }

    /// A plate of `color` under `rows` rows from `row`, the page's width.
    fn band(&self, row: usize, rows: usize, color: [f32; 4]) -> Item {
        let (w, h) = self.cell_size();
        let (x, y) = self.at(0, row);
        Item::Plate {
            rect: [x as f32, y as f32, (COLUMNS as i32 * w) as f32, (rows as i32 * h) as f32],
            fill: color,
            radius: 0.0,
            border: None,
        }
    }
}

/// The page on the glass: the black page, the header, the title with the
/// page's number among its pages, the band where the bank has one, each
/// row's number and title, the channel on screen in yellow and the selection
/// on a blue bar, and the Fastext row.
fn page_picture(ctx: &FrameCtx) -> Picture {
    let grid = Grid::on(ctx.glass, ctx.cell);
    let mut items = vec![grid.band(0, grid.rows, BLACK)];

    let header = header(ctx.wall, ctx.pending);
    let (service, clock) = header.split_at(CLOCK_COLUMN);
    items.push(grid.text(0, 0, service, WHITE, false));
    items.push(grid.text(CLOCK_COLUMN, 0, clock, YELLOW, false));

    items.push(grid.text(NUMBER_COLUMN, 1, "CHANNELS", CYAN, true));
    let count = format!("{}/{}", ctx.page.index + 1, ctx.page.count);
    items.push(grid.text(COLUMNS - 1 - count.len(), 1, &count, WHITE, true));

    let first = FRAME_ROWS - 1;
    let entries = grid.rows - FRAME_ROWS;
    let lines = entry_lines(ctx.page, ctx.selection, ctx.title_cells);
    for (row, line) in (first..).zip(lines.iter().take(entries)) {
        if line.selected {
            items.push(grid.band(row, 1, BLUE));
        }
        items.push(grid.text(NUMBER_COLUMN, row, &line.text, line.color, false));
    }

    let foot = grid.rows - 1;
    for (color, label, column) in FASTEXT {
        items.push(grid.text(column, foot, label, color, false));
    }
    Picture { items }
}

/// One line of the page's list, from its number's column.
#[derive(Clone, Debug, PartialEq)]
struct EntryLine {
    text: String,
    color: [f32; 4],
    selected: bool,
}

/// The band where the bank has one, in cyan, then each row: its number, and
/// its title cut to `title_cells` cells or what the page's width leaves.
fn entry_lines(page: &Page, selection: Option<(BankId, u32)>, title_cells: usize) -> Vec<EntryLine> {
    let width = COLUMNS - 1 - NUMBER_COLUMN;
    let title_width = title_cells.min(COLUMNS - 1 - TITLE_COLUMN);
    let band = page.band.iter().map(|band| EntryLine { text: cut(band, width), color: CYAN, selected: false });
    let rows = page.rows.iter().map(|row| {
        let number = format!("{:>w$}", row.number, w = NUMBER_CELLS);
        let title = cut(&row.title, title_width);
        let gap = TITLE_COLUMN - NUMBER_COLUMN - NUMBER_CELLS;
        EntryLine {
            text: if title.is_empty() { number } else { format!("{number}{:gap$}{title}", "") },
            color: if row.current { YELLOW } else { WHITE },
            selected: selection == Some((page.bank, row.channel)),
        }
    });
    band.chain(rows).collect()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::bank::PageRow;
    use crate::osd::Osd;
    use crate::overlay::{NOTICE_FADE, NOTICE_HOLD};

    const UNSCII: CellMetrics = CellMetrics { width: 8, height: 8, baseline: 7 };

    fn wall() -> chrono::NaiveDateTime {
        chrono::NaiveDate::from_ymd_opt(2026, 12, 21).unwrap().and_hms_milli_opt(10, 42, 7, 250).unwrap()
    }

    fn glass(width: f64, height: f64) -> Glass {
        Glass {
            left: 0.0,
            params: term::DistortionParams {
                width,
                height,
                frame_size: 0.0,
                screen_curvature: 0.0,
                screen_curvature_size: term::distortion::SCREEN_CURVATURE_SIZE,
                normalized_screen_scale: 1.0,
                grid_left: 0.0,
                grid_top: 0.0,
                total_width: width,
                total_height: height,
            },
            scale_factor: 1.0,
        }
    }

    /// Slots 1 to `rows` of the home bank, the first three open, the second
    /// on screen.
    fn page(rows: u32) -> Page {
        Page {
            bank: 0,
            rows: (1..=rows)
                .map(|slot| PageRow {
                    channel: slot,
                    number: slot,
                    title: if slot <= 3 { format!("shell {slot}") } else { String::new() },
                    open: slot <= 3,
                    current: slot == 2,
                })
                .collect(),
            band: None,
            index: 0,
            count: 2,
        }
    }

    fn ctx<'a>(glass: &'a Glass, page: &'a Page, selection: Option<u32>) -> FrameCtx<'a> {
        FrameCtx {
            now: Instant::now(),
            wall: wall(),
            page,
            selection: selection.map(|slot| (0, slot)),
            glass,
            cell: UNSCII,
            title_cells: 12,
            on_air: OnAir { bank: 0, slot: 2 },
            pending: None,
        }
    }

    /// Each line of type as its grid cell, text, colour and whether it is
    /// double height.
    fn lines(picture: &Picture, grid: &Grid) -> Vec<(usize, usize, String, [f32; 4], bool)> {
        let (w, h) = grid.cell_size();
        picture
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Text { origin, glyphs, scale, color, .. } => Some((
                    ((origin.0 - grid.x) / w) as usize,
                    ((origin.1 - grid.y) / h) as usize,
                    glyphs.iter().map(|&(_, c)| c).collect(),
                    *color,
                    scale.1 == 2 * grid.scale.1,
                )),
                Item::Plate { .. } => None,
            })
            .collect()
    }

    /// The blue bars, as the grid rows they cover.
    fn bars(picture: &Picture, grid: &Grid) -> Vec<usize> {
        let h = grid.cell_size().1;
        picture
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Plate { rect, fill, .. } if *fill == BLUE => Some(((rect[1] as i32 - grid.y) / h) as usize),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_header_fills_forty_columns_from_the_wall_clock() {
        let text = header(wall(), None);
        assert_eq!(text, " P100  CEEFAX 100  Mon 21 Dec  10:42:07 ");
        assert_eq!(text.len(), COLUMNS);
        assert_eq!(&text[CLOCK_COLUMN..CLOCK_COLUMN + 8], "10:42:07");
        let new_year = chrono::NaiveDate::from_ymd_opt(2027, 1, 1).unwrap().and_hms_opt(0, 0, 0).unwrap();
        assert_eq!(header(new_year, None), " P100  CEEFAX 100  Fri 01 Jan  00:00:00 ");
    }

    /// A number being typed takes the header's page number, the row still
    /// forty columns; with the page down it stands in the corner where the
    /// number shows after a choice.
    #[test]
    fn a_number_being_typed_shows_in_the_header_or_the_corner() {
        assert_eq!(header(wall(), Some("1")), " P1-   CEEFAX 100  Mon 21 Dec  10:42:07 ");
        let glass = glass(720.0, 673.0);
        let page = page(20);
        let typing = FrameCtx { pending: Some("1"), ..ctx(&glass, &page, None) };
        let grid = Grid::on(&glass, UNSCII);
        assert_eq!(lines(&page_picture(&typing), &grid)[0].2, " P1-   CEEFAX 100  Mon 21 Dec  ");

        let tv = Ceefax::default();
        let corner = tv.frame(&OsdState::Down, &typing).expect("the number being typed");
        let shown: Vec<_> = corner
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Text { glyphs, color, .. } if *color == YELLOW => Some(glyphs.iter().map(|&(_, c)| c).collect::<String>()),
                _ => None,
            })
            .collect();
        assert_eq!(shown, ["1-"]);
        assert_eq!(tv.frame(&OsdState::Down, &ctx(&glass, &page, None)), None, "nothing once it settles");
    }

    /// At the suite's window, 720 x 673, the face's 8 x 8 cell is magnified
    /// twice across and three times down, and the page holds twenty
    /// channels: the header, the double-height title, the twenty rows from
    /// the fifth and the Fastext row last, centred in the glass.
    #[test]
    fn a_page_holds_twenty_channels_under_the_header_and_title() {
        let glass = glass(720.0, 673.0);
        let page = page(20);
        let grid = Grid::on(&glass, UNSCII);
        assert_eq!((grid.scale, grid.rows), ((2, 3), ROWS));
        assert_eq!((grid.x, grid.y), ((720 - 640) / 2, (673 - 600) / 2));
        assert_eq!(Ceefax::default().page_rows(&glass, UNSCII), 20);

        let picture = page_picture(&ctx(&glass, &page, Some(2)));
        let lines = lines(&picture, &grid);
        assert_eq!(lines[0], (0, 0, " P100  CEEFAX 100  Mon 21 Dec  ".to_string(), WHITE, false));
        assert_eq!(lines[1], (CLOCK_COLUMN, 0, "10:42:07 ".to_string(), YELLOW, false));
        assert_eq!(lines[2], (1, 1, "CHANNELS".to_string(), CYAN, true));
        assert_eq!(lines[3], (36, 1, "1/2".to_string(), WHITE, true));
        let entries: Vec<_> = lines[4..24].iter().map(|(_, row, text, ..)| (*row, text.as_str())).collect();
        assert_eq!(entries[0], (4, " 1  shell 1"));
        assert_eq!(entries[3], (7, " 4"));
        assert_eq!(entries[19], (23, "20"));
        assert_eq!(lines[5].3, YELLOW, "the channel on screen");
        assert_eq!(lines[4].3, WHITE);
        let Item::Plate { rect, fill, .. } = &picture.items[0] else { panic!() };
        assert_eq!((*rect, *fill), ([40.0, 36.0, 640.0, 600.0], BLACK), "an opaque page");
    }

    #[test]
    fn titles_are_cut_to_the_led_characters_or_the_page() {
        let glass = glass(720.0, 673.0);
        let mut page = page(2);
        page.rows[0].title = "x".repeat(60);
        let grid = Grid::on(&glass, UNSCII);
        let mut shown = ctx(&glass, &page, None);
        let title = |shown: &FrameCtx| lines(&page_picture(shown), &grid)[4].2.clone();
        assert_eq!(title(&shown), format!(" 1  {}", "x".repeat(12)));
        shown.title_cells = 99;
        assert_eq!(title(&shown), format!(" 1  {}", "x".repeat(34)), "the last column stays blank");
    }

    /// A glass too short for 25 rows of the face keeps the header, title and
    /// Fastext, and gives the channels what is left.
    #[test]
    fn a_short_glass_caps_the_page() {
        let glass = glass(720.0, 120.0);
        let grid = Grid::on(&glass, UNSCII);
        assert_eq!((grid.scale, grid.rows), ((1, 1), 15));
        assert_eq!(Ceefax::default().page_rows(&glass, UNSCII), 10);
        let page = page(10);
        let picture = page_picture(&ctx(&glass, &page, None));
        let lines = lines(&picture, &grid);
        assert_eq!(lines.iter().filter(|(_, row, ..)| (4..14).contains(row)).count(), 10);
        assert!(lines.iter().all(|(_, row, ..)| *row < 15));
        let shorter = self::glass(720.0, 40.0);
        assert_eq!(Ceefax::default().page_rows(&shorter, UNSCII), 1, "never fewer than one");
    }

    #[test]
    fn the_fastext_row_is_red_green_yellow_and_cyan() {
        let glass = glass(720.0, 673.0);
        let page = page(20);
        let grid = Grid::on(&glass, UNSCII);
        let lines = lines(&page_picture(&ctx(&glass, &page, None)), &grid);
        let foot: Vec<_> =
            lines.iter().filter(|(_, row, ..)| *row == 24).map(|(_, _, text, color, _)| (text.as_str(), *color)).collect();
        assert_eq!(foot, [("Prev", RED), ("Next", GREEN), ("Enter", YELLOW), ("Exit", CYAN)]);
    }

    /// The blue bar stands under the selection's row and moves with it.
    #[test]
    fn the_bar_follows_the_selection() {
        let glass = glass(720.0, 673.0);
        let page = page(20);
        let grid = Grid::on(&glass, UNSCII);
        assert_eq!(bars(&page_picture(&ctx(&glass, &page, Some(2))), &grid), [5]);
        assert_eq!(bars(&page_picture(&ctx(&glass, &page, Some(3))), &grid), [6]);
        assert_eq!(bars(&page_picture(&ctx(&glass, &page, Some(30))), &grid), [] as [usize; 0], "not on this page");
    }

    /// A bank's band heads its page in cyan, before the rows.
    #[test]
    fn a_band_heads_the_list() {
        let glass = glass(720.0, 673.0);
        let mut page = page(3);
        page.band = Some("work".to_string());
        let grid = Grid::on(&glass, UNSCII);
        let lines = lines(&page_picture(&ctx(&glass, &page, None)), &grid);
        assert_eq!(lines[4], (1, 4, "work".to_string(), CYAN, false));
        assert_eq!(lines[5].1, 5);
    }

    /// A choice made with the page up takes it down at once and shows the
    /// number in the corner in double height; one made with it down shows
    /// the number too.
    #[test]
    fn a_choice_takes_the_page_down_and_shows_the_number() {
        let glass = glass(1200.0, 800.0);
        let page = page(20);
        let at = Instant::now();
        let mut osd = Osd::for_chassis(config::OsdChassis::Ceefax);
        osd.raise(at, OnAir { bank: 0, slot: 2 });
        assert!(osd.is_up());
        osd.choice_landed(at, Choice::Brought, OnAir { bank: 0, slot: 7 });
        assert_eq!(osd.state(), OsdState::Down);
        let shown = osd.picture(&FrameCtx { now: at, ..ctx(&glass, &page, None) }).expect("the mark");
        let numbers: Vec<_> = shown
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Text { glyphs, scale, color, .. } if *color == YELLOW => Some((glyphs.clone(), *scale)),
                _ => None,
            })
            .collect();
        // 0.12 of 800 is 96, of the 8 px cell twelve times: six across.
        assert_eq!(numbers, [(vec![(0, '7')], (6, 12))]);

        let mut tv = Ceefax::default();
        tv.choice_landed(at, false, Choice::Brought, OnAir { bank: 0, slot: 4 });
        assert_eq!(tv.mark, Some(ChannelMark::new(at, 4)));
        tv.raised(at, OnAir { bank: 0, slot: 4 });
        assert_eq!(tv.mark, None, "the page covers it");
    }

    /// While up, a frame each whole second of the wall clock and none
    /// between; down with nothing shown, none; down with the mark, the
    /// mark's, one more to draw it gone, then none.
    #[test]
    fn it_wakes_once_a_second_while_up_and_never_once_the_mark_has_gone() {
        let at = Instant::now();
        let up = OsdState::Up { bank: 0, slot: 1 };
        let mut tv = Ceefax::default();
        tv.raised(at, OnAir { bank: 0, slot: 1 });
        let later = |ms| wall() + chrono::TimeDelta::milliseconds(ms);
        let tick = at + Duration::from_millis(750);
        assert_eq!(tv.frame_drawn(at, wall(), &up), Some(tick), "the clock's next turn");
        assert_eq!(tv.frame_drawn(at + Duration::from_millis(100), later(100), &up), Some(tick), "nothing between");
        assert_eq!(tv.frame_drawn(tick, later(750), &up), Some(tick), "owed as it turns");
        let next = tick + Duration::from_secs(1);
        assert_eq!(tv.frame_drawn(tick + Duration::from_millis(16), later(766), &up), Some(next));

        tv.lowered(next);
        assert_eq!(tv.frame_drawn(next, wall(), &OsdState::Down), None);

        tv.choice_landed(at, true, Choice::Brought, OnAir { bank: 0, slot: 3 });
        assert_eq!(tv.frame_drawn(at, wall(), &OsdState::Down), Some(at + NOTICE_HOLD));
        let gone = at + NOTICE_HOLD + NOTICE_FADE;
        assert_eq!(tv.frame_drawn(gone, wall(), &OsdState::Down), Some(gone), "the frame that draws it gone");
        assert_eq!(tv.frame_drawn(gone, wall(), &OsdState::Down), None);
    }

    #[test]
    fn its_face_is_unscii_eight_by_eight() {
        let mut cfg = config::Config::default();
        cfg.chassis = config::presets::chassis_kit(config::ChassisName::Ceefax);
        let face = crate::osd::face(&cfg);
        assert_eq!(face.name, "UNSCII_8_SCALED");
        let cell = crate::osd::cell(face);
        assert_eq!((cell.width, cell.height), (8, 8));
    }
}
