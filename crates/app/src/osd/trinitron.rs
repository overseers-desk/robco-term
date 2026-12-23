//! The trinitron, an early-90s European Sony Trinitron TV: the page raised is
//! its programme table, the channels listed by number in green
//! blocks on a dark plate at the glass's top left, the time in its header and
//! the selection on a green bar. A choice takes the table away at once and
//! shows the channel's number large in the corner, as does a channel chosen
//! with the table down.

use std::time::Instant;

use term::CellMetrics;

use crate::bank::Page;
use crate::channels::BankId;

use super::clock::{ClockFormat, ClockTurns};
use super::glass::Glass;
use super::mark::{pending_picture, ChannelMark, MarkLook};
use super::picture::{Item, Picture};
use super::{cut, glyphs, pending_text, Choice, FrameCtx, OnAir, OsdState, OsdStyle};

/// The table's lettering, and the number in the corner.
const GREEN: [f32; 4] = [0.24, 1.0, 0.24, 1.0];
/// The channel on screen and a bank's band.
const BRIGHT: [f32; 4] = [0.8, 1.0, 0.8, 1.0];
/// A line on the selection's bar.
const DARK: [f32; 4] = [0.0, 0.08, 0.0, 1.0];
/// The plate behind the table: dark enough that the session's text under it
/// does not tangle with its own, the session still showing faintly.
const BACKING: [f32; 4] = [0.0, 0.03, 0.0, 0.92];

pub const LOOK: MarkLook = MarkLook {
    color: GREEN,
    number_scale: 0.1,
    height_ratio: 1,
    shadow: Some([0.0, 0.0, 0.0, 0.8]),
};

/// The header's title.
const TITLE: &str = "PROGRAMME TABLE";
/// The header's clock.
const CLOCK: ClockFormat = ClockFormat::HoursMinutes;
/// The cells the header takes: the title, a gap, and the clock flush right.
const HEADER_CELLS: usize = TITLE.len() + 3 + 5;
/// The cells before a row's title: the mark of the channel on screen, the
/// number, as wide as 99, and the gap.
const MARK_CELLS: usize = 1;
const NUMBER_CELLS: usize = 2;
const GAP_CELLS: usize = 2;
const ENTRY_CELLS: usize = MARK_CELLS + NUMBER_CELLS + GAP_CELLS;
/// What marks the channel on screen.
const ON_SCREEN: char = '►';

/// How many times the face's pixels are magnified at a scale factor of 1.
const TYPE_TIMES: f64 = 3.0;
/// The face pixels between one row's type and the next's.
const LEADING: u32 = 2;
/// The rows that hold no slot: the header, the foot, and half a row above
/// the header, below the foot and either side of the list.
const FRAME_ROWS: i32 = 4;
/// The rows kept clear above the table and below it.
const MARGIN_ROWS: i32 = 1;

/// The trinitron's half of the OSD: the mark it shows, and while the table
/// is up its clock's turns.
#[derive(Debug, Default)]
pub struct Trinitron {
    mark: Option<ChannelMark>,
    clock: ClockTurns,
}

impl OsdStyle for Trinitron {
    /// As many slots as the glass holds rows of the table's type.
    fn page_rows(&self, glass: &Glass, cell: CellMetrics) -> i32 {
        Table::on(glass, cell).rows as i32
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
            return Some(table_picture(ctx));
        }
        if let Some(digits) = ctx.pending {
            return pending_picture(digits, ctx, &LOOK);
        }
        self.mark?.picture(ctx, &LOOK)
    }

    /// While the table is up, a frame each time the header clock turns;
    /// down, the mark's own changes, one frame more to draw it gone, then
    /// nothing.
    fn frame_drawn(&mut self, now: Instant, wall: chrono::NaiveDateTime, state: &OsdState) -> Option<Instant> {
        if state.is_up() {
            return Some(self.clock.next(now, wall, CLOCK));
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

/// The table on the glass: its top-left, the face's magnification, the
/// pitch of its rows, how many slots it lists, and how many cells its lines
/// may take across the glass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Table {
    x: i32,
    y: i32,
    cell: CellMetrics,
    scale: u32,
    pitch: i32,
    rows: usize,
    room: usize,
}

impl Table {
    /// The table a row in from the top and a cell in from the left of what
    /// the glass shows whole, the face magnified three times at the
    /// display's scale, or fewer where the header would not fit across, and
    /// listing as many slots as the rows left below the header hold, and
    /// never fewer than one.
    fn on(glass: &Glass, cell: CellMetrics) -> Table {
        let [ix, iy, iw, ih] = glass.inset_rect();
        let (cw, ch) = (cell.width.max(1), cell.height.max(1));
        let across = |scale: u32| (iw / f64::from(cw * scale)).floor().max(0.0) as usize;
        let mut scale = (TYPE_TIMES * glass.scale_factor).round().max(1.0) as u32;
        while scale > 1 && across(scale) < HEADER_CELLS + 4 {
            scale -= 1;
        }
        let pitch = ((ch + LEADING) * scale) as i32;
        let held = (ih / f64::from(pitch)).floor() as i32;
        Table {
            x: (ix + f64::from(cw * scale)).ceil() as i32,
            y: iy.ceil() as i32 + MARGIN_ROWS * pitch,
            cell,
            scale,
            pitch,
            rows: (held - FRAME_ROWS - 2 * MARGIN_ROWS).max(1) as usize,
            room: across(scale).saturating_sub(4),
        }
    }

    fn cell_width(&self) -> i32 {
        (self.cell.width * self.scale) as i32
    }

    /// `text` from cell `column` of the row whose top is `top`, set in the
    /// middle of the row's pitch.
    fn text(&self, column: usize, top: i32, text: &str, color: [f32; 4]) -> Item {
        let x = self.x + (1 + column as i32) * self.cell_width();
        Item::Text {
            origin: (x, top + (LEADING * self.scale / 2) as i32),
            glyphs: glyphs(text).collect(),
            cell: self.cell,
            scale: (self.scale, self.scale),
            color,
        }
    }

    /// A plate of `fill` from cell `column`, `cells` across, from `top`,
    /// `height` tall.
    fn plate(&self, column: f32, cells: f32, top: i32, height: i32, fill: [f32; 4]) -> Item {
        let w = self.cell_width() as f32;
        Item::Plate {
            rect: [self.x as f32 + (1.0 + column) * w, top as f32, cells * w, height as f32],
            fill,
            radius: 0.0,
            border: None,
        }
    }
}

/// The table on the glass: the dark plate, the header with the clock, or in
/// its place a number being typed, a
/// rule under it, the page's lines, the selection on a green bar, and the
/// page on view and the page count at the foot.
fn table_picture(ctx: &FrameCtx) -> Picture {
    let table = Table::on(ctx.glass, ctx.cell);
    let title_cells = ctx.title_cells.min(table.room.saturating_sub(ENTRY_CELLS));
    let width = HEADER_CELLS.max(ENTRY_CELLS + title_cells);
    let half = table.pitch / 2;
    let header = table.y + half;
    let list = header + table.pitch + half;
    let foot = list + table.rows as i32 * table.pitch + half;
    let bottom = foot + table.pitch + half;

    let mut items = vec![table.plate(-1.0, width as f32 + 2.0, table.y, bottom - table.y, BACKING)];
    items.push(table.text(0, header, TITLE, GREEN));
    let (clock, color) = match ctx.pending {
        Some(digits) => (pending_text(digits), BRIGHT),
        None => (CLOCK.text(ctx.wall), GREEN),
    };
    items.push(table.text(width - clock.len(), header, &clock, color));
    let rule = table.scale as i32;
    items.push(table.plate(0.0, width as f32, list - half / 2 - rule / 2, rule, GREEN));

    let lines = entry_lines(ctx.page, ctx.selection, title_cells);
    for (i, line) in lines.iter().take(table.rows).enumerate() {
        let top = list + i as i32 * table.pitch;
        let color = if line.selected {
            items.push(table.plate(-0.5, width as f32 + 1.0, top, table.pitch, GREEN));
            DARK
        } else if line.bright {
            BRIGHT
        } else {
            GREEN
        };
        items.push(table.text(0, top, &line.text, color));
    }

    let count = format!("{}/{}", ctx.page.index + 1, ctx.page.count);
    items.push(table.text(width.saturating_sub(count.len()), foot, &count, GREEN));
    Picture { items }
}

/// One line of the table's list, from its first cell.
#[derive(Clone, Debug, PartialEq, Eq)]
struct EntryLine {
    text: String,
    /// The channel on screen, or a bank's band.
    bright: bool,
    selected: bool,
}

/// The band where the bank has one, then each row: the mark where it is the
/// channel on screen, its number, and its title cut to `title_cells` cells.
fn entry_lines(page: &Page, selection: Option<(BankId, u32)>, title_cells: usize) -> Vec<EntryLine> {
    let band = page.band.iter().map(|band| EntryLine {
        text: format!("{:w$}{}", "", cut(band, NUMBER_CELLS + GAP_CELLS + title_cells), w = MARK_CELLS),
        bright: true,
        selected: false,
    });
    let rows = page.rows.iter().map(|row| {
        let mark = if row.current { ON_SCREEN } else { ' ' };
        let number = format!("{mark}{:>w$}", row.number, w = NUMBER_CELLS);
        let title = cut(&row.title, title_cells);
        EntryLine {
            text: if title.is_empty() { number } else { format!("{number}{:w$}{title}", "", w = GAP_CELLS) },
            bright: row.current,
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

    const EGA: CellMetrics = CellMetrics { width: 8, height: 8, baseline: 7 };
    const ON_AIR: OnAir = OnAir { bank: 0, slot: 2 };

    fn wall() -> chrono::NaiveDateTime {
        chrono::NaiveDate::from_ymd_opt(2026, 12, 21).unwrap().and_hms_milli_opt(10, 42, 58, 500).unwrap()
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
            cell: EGA,
            title_cells: 12,
            on_air: ON_AIR,
            pending: None,
        }
    }

    /// Each line of type as its text and colour, top to bottom.
    fn lines(picture: &Picture) -> Vec<(String, [f32; 4])> {
        picture
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Text { glyphs, color, .. } => Some((glyphs.iter().map(|&(_, c)| c).collect(), *color)),
                Item::Plate { .. } => None,
            })
            .collect()
    }

    /// The green bars' tops.
    fn bars(picture: &Picture, table: &Table) -> Vec<f32> {
        picture
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Plate { rect, fill, .. } if *fill == GREEN && rect[3] == table.pitch as f32 => Some(rect[1]),
                _ => None,
            })
            .collect()
    }

    /// On a glass 720 x 673 the 8 x 8 face is magnified three times, each
    /// row 30 px, and the table lists the 22 rows the glass holds less
    /// `FRAME_ROWS` and a row clear above and below.
    #[test]
    fn the_table_lists_what_the_glass_holds() {
        let glass = glass(720.0, 673.0);
        let table = Table::on(&glass, EGA);
        assert_eq!((table.x, table.y, table.scale, table.pitch), (24, 30, 3, 30));
        assert_eq!(table.rows, 22 - 6);
        assert_eq!(Trinitron::default().page_rows(&glass, EGA), 16);
        let taller = self::glass(720.0, 1400.0);
        assert_eq!(Trinitron::default().page_rows(&taller, EGA), 46 - 6, "no cap");
        assert_eq!(Trinitron::default().page_rows(&self::glass(720.0, 100.0), EGA), 1, "never fewer than one");
    }

    /// The header reads the table's title and the clock, the rows their
    /// numbers and titles, the channel on screen marked and brighter, and
    /// the foot the page and the page count.
    #[test]
    fn the_table_reads_as_a_programme_table() {
        let glass = glass(720.0, 673.0);
        let page = page(16);
        let picture = table_picture(&ctx(&glass, &page, Some(3)));
        let lines = lines(&picture);
        assert_eq!(lines[0], ("PROGRAMME TABLE".to_string(), GREEN));
        assert_eq!(lines[1], ("10:42".to_string(), GREEN));
        assert_eq!(lines[2], ("  1  shell 1".to_string(), GREEN));
        assert_eq!(lines[3], ("► 2  shell 2".to_string(), BRIGHT));
        assert_eq!(lines[4], ("  3  shell 3".to_string(), DARK), "on the bar");
        assert_eq!(lines[5], ("  4".to_string(), GREEN));
        assert_eq!(lines[18], ("1/2".to_string(), GREEN));
        assert_eq!(lines.len(), 2 + 16 + 1);
        let Item::Plate { rect, fill, .. } = &picture.items[0] else { panic!() };
        assert_eq!(*fill, BACKING);
        let [x, y, w, h] = *rect;
        assert!(w < 720.0 / 2.0 + 300.0 && h < 673.0, "a plate, not the whole glass: {rect:?}");
        assert!(x >= 0.0 && y >= 0.0 && x + w <= 720.0 && y + h <= 673.0, "{rect:?}");
    }

    /// A number being typed stands in the clock's place, brighter, and with
    /// the table down in the corner where the number shows after a choice.
    #[test]
    fn a_number_being_typed_shows_in_the_header_or_the_corner() {
        let glass = glass(720.0, 673.0);
        let page = page(16);
        let typing = FrameCtx { pending: Some("1"), ..ctx(&glass, &page, Some(3)) };
        let picture = table_picture(&typing);
        let header = &lines(&picture)[..2];
        assert_eq!(header, [("PROGRAMME TABLE".to_string(), GREEN), ("1-".to_string(), BRIGHT)]);
        let right = |picture: &Picture, i: usize| match &picture.items[i] {
            Item::Text { origin, glyphs, .. } => origin.0 + glyphs.len() as i32 * 24,
            Item::Plate { .. } => panic!(),
        };
        let clock = table_picture(&ctx(&glass, &page, Some(3)));
        assert_eq!(right(&picture, 2), right(&clock, 2), "flush right, as the clock stands");

        let tv = Trinitron::default();
        let corner = tv.frame(&OsdState::Down, &typing).expect("the number being typed");
        let shown: Vec<_> = lines(&corner).into_iter().filter(|(_, color)| *color == GREEN).collect();
        assert_eq!(shown, [("1-".to_string(), GREEN)]);
        assert_eq!(tv.frame(&OsdState::Down, &ctx(&glass, &page, None)), None, "nothing once it settles");
    }

    /// The bar stands under the selection's row and moves with it, and the
    /// selection on another page draws none.
    #[test]
    fn the_bar_follows_the_selection() {
        let glass = glass(720.0, 673.0);
        let page = page(16);
        let table = Table::on(&glass, EGA);
        let list = (table.y + table.pitch * 2) as f32;
        let at = |slot| bars(&table_picture(&ctx(&glass, &page, Some(slot))), &table);
        assert_eq!(at(2), [list + 30.0]);
        assert_eq!(at(3), [list + 60.0]);
        assert_eq!(at(30), [] as [f32; 0]);
    }

    /// A title is cut to `general.led_characters`, or to what the glass
    /// holds across.
    #[test]
    fn titles_are_cut_to_the_led_characters_or_the_glass() {
        let glass = glass(720.0, 673.0);
        let mut page = page(2);
        page.rows[0].title = "x".repeat(60);
        let mut shown = ctx(&glass, &page, None);
        let first = |shown: &FrameCtx| lines(&table_picture(shown))[2].0.clone();
        assert_eq!(first(&shown), format!("  1  {}", "x".repeat(12)));
        shown.title_cells = 99;
        // 720 px holds 30 cells of 24 px: a margin and a padding each side,
        // and the five before the title.
        assert_eq!(first(&shown), format!("  1  {}", "x".repeat(30 - 4 - 5)));
    }

    /// A bank's band heads the list, brighter, before the rows.
    #[test]
    fn a_band_heads_the_list() {
        let glass = glass(720.0, 673.0);
        let mut page = page(3);
        page.band = Some("work".to_string());
        let lines = lines(&table_picture(&ctx(&glass, &page, None)));
        assert_eq!(lines[2], (" work".to_string(), BRIGHT));
        assert_eq!(lines[3].0, "  1  shell 1");
    }

    /// The chord raises the table, which takes the keys; a choice made with
    /// it up takes it down at once and shows the number in the corner, and
    /// one made with it down shows the number too.
    #[test]
    fn a_choice_takes_the_table_down_and_shows_the_number() {
        let glass = glass(1200.0, 800.0);
        let page = page(20);
        let at = Instant::now();
        let mut osd = Osd::for_chassis(config::OsdChassis::Trinitron);
        osd.raise(at, ON_AIR);
        assert_eq!(osd.state(), OsdState::Up { bank: 0, slot: 2 });
        osd.choice_landed(at, Choice::Brought, OnAir { bank: 0, slot: 7 });
        assert_eq!(osd.state(), OsdState::Down);
        let shown = osd.picture(&FrameCtx { now: at, ..ctx(&glass, &page, None) }).expect("the mark");
        // 0.1 of 800 is 80, the 8 px cell ten times.
        let numbers: Vec<_> = shown
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Text { glyphs, scale, color, .. } if *color == GREEN => Some((glyphs.clone(), *scale)),
                _ => None,
            })
            .collect();
        assert_eq!(numbers, [(vec![(0, '7')], (10, 10))]);

        let mut tv = Trinitron::default();
        tv.choice_landed(at, false, Choice::Brought, OnAir { bank: 0, slot: 4 });
        assert_eq!(tv.mark, Some(ChannelMark::new(at, 4)));
        tv.raised(at, ON_AIR);
        assert_eq!(tv.mark, None, "the table covers it");
        tv.choice_landed(at, true, Choice::Brought, ON_AIR);
        tv.lowered(at);
        assert_eq!(tv.mark, None);
    }

    /// While up, a frame each time the header clock turns, a minute apart,
    /// and none between; down with nothing shown, none; down with the mark,
    /// the mark's, one more to draw it gone, then none.
    #[test]
    fn it_wakes_once_a_minute_while_up_and_never_once_the_mark_has_gone() {
        let at = Instant::now();
        let up = OsdState::Up { bank: 0, slot: 1 };
        let mut tv = Trinitron::default();
        tv.raised(at, ON_AIR);
        let later = |ms| wall() + chrono::TimeDelta::milliseconds(ms);
        let turn = at + Duration::from_millis(1500);
        assert_eq!(tv.frame_drawn(at, wall(), &up), Some(turn), "the clock's next turn");
        assert_eq!(tv.frame_drawn(at + Duration::from_millis(500), later(500), &up), Some(turn), "nothing between");
        assert_eq!(tv.frame_drawn(turn, later(1500), &up), Some(turn), "owed as it turns");
        let frame = turn + Duration::from_millis(16);
        assert_eq!(tv.frame_drawn(frame, later(1516), &up), Some(frame + Duration::from_millis(59_984)));

        tv.lowered(frame);
        assert_eq!(tv.frame_drawn(frame, wall(), &OsdState::Down), None);

        tv.choice_landed(at, true, Choice::Brought, ON_AIR);
        assert_eq!(tv.frame_drawn(at, wall(), &OsdState::Down), Some(at + NOTICE_HOLD));
        let gone = at + NOTICE_HOLD + NOTICE_FADE;
        assert_eq!(tv.frame_drawn(gone, wall(), &OsdState::Down), Some(gone), "the frame that draws it gone");
        assert_eq!(tv.frame_drawn(gone, wall(), &OsdState::Down), None);
    }

    #[test]
    fn its_face_is_the_egas_eight_by_eight() {
        let mut cfg = config::Config::default();
        cfg.chassis = config::presets::chassis_kit(config::ChassisName::Trinitron);
        let face = crate::osd::face(&cfg);
        assert_eq!(face.name, "IBM_EGA_8x8");
        let cell = crate::osd::cell(face);
        assert_eq!((cell.width, cell.height), (8, 8));
    }
}
