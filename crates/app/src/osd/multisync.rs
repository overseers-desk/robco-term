//! The multisync, a 90s NEC MultiSync monitor's on-screen menu: the page as
//! a column of numbered titles on a dark plate at the glass's left, the
//! selection boxed. After a choice comes its stay: the rest of the column
//! fades at once and the chosen row holds as long as a notice, then fades.

use std::time::Instant;

use term::CellMetrics;

use crate::bank::Page;
use crate::channels::BankId;
use crate::overlay::{hold_then_fade, NOTICE_FADE, NOTICE_HOLD};

use super::glass::Glass;
use super::picture::{Item, Picture};
use super::{cut, glyphs, pending_text, type_scale, AfterChoice, FrameCtx, OnAir, OsdState, OsdStyle};

/// The multisync's half of the OSD.
#[derive(Debug, Default)]
pub struct MultiSync {
    /// After a choice: the rest of the column has not yet been drawn gone.
    rest_shown: bool,
}

impl OsdStyle for MultiSync {
    /// As many rows as the glass holds.
    fn page_rows(&self, glass: &Glass, cell: CellMetrics) -> i32 {
        rows_held(glass.height() as u32, cell.height * type_scale(glass.scale_factor))
    }

    fn raised(&mut self, _: Instant, _: OnAir) {}

    fn choice_landed(&mut self, _: Instant, was_up: bool, _: OnAir) -> AfterChoice {
        if was_up {
            self.rest_shown = true;
        }
        AfterChoice::Stay
    }

    fn lowered(&mut self, _: Instant) {}

    fn frame(&self, state: &OsdState, ctx: &FrameCtx) -> Option<Picture> {
        let (held, rest) = strengths(state, ctx.now)?;
        let pending = ctx.pending.filter(|_| state.is_up());
        let column = column(ctx.page, ctx.selection, ctx.title_cells, pending);
        Some(column_picture(
            &column,
            ctx.glass,
            ctx.cell,
            type_scale(ctx.glass.scale_factor),
            held,
            rest,
        ))
    }

    /// Through each fade, the rest's at once and the chosen row's after its
    /// hold, a frame is owed each time it is asked; once the rest's fade is
    /// over one more frame draws it gone, and nothing is owed until the hold
    /// ends.
    fn frame_drawn(&mut self, now: Instant, _: chrono::NaiveDateTime, state: &OsdState) -> Option<Instant> {
        let OsdState::After { since } = *state else {
            return None;
        };
        if self.rest_shown {
            if now >= since + NOTICE_FADE {
                self.rest_shown = false;
            }
            return Some(now);
        }
        if now < since + NOTICE_HOLD {
            return Some(since + NOTICE_HOLD);
        }
        (hold_then_fade(since, now) > 0.0).then_some(now)
    }
}

/// How strongly the row of the channel on screen and the rest of the column
/// are drawn at `now`: [`OPACITY`] while up; after a choice, the row held and
/// faded as a notice is and the rest fading at once. `None` while nothing is
/// drawn.
fn strengths(state: &OsdState, now: Instant) -> Option<(f32, f32)> {
    match *state {
        OsdState::Down => None,
        OsdState::Up { .. } => Some((OPACITY, OPACITY)),
        OsdState::After { since } => {
            let held = hold_then_fade(since, now);
            let gone = now.saturating_duration_since(since).as_secs_f32() / NOTICE_FADE.as_secs_f32();
            (held > 0.0).then(|| (OPACITY * held, OPACITY * (1.0 - gone).clamp(0.0, 1.0)))
        }
    }
}

/// The rows of the glass the foot takes.
const FOOT_ROWS: usize = 1;
/// The plate's padding, in rows of the OSD type: half a row above its
/// first line and half below its last.
pub const PADDING_ROWS: usize = 1;
/// The rows kept clear above the plate, and as many below.
const MARGIN_ROWS: usize = 1;

/// How many rows of a page a glass `height` physical pixels tall holds, in
/// rows `row_height` pixels tall: what is left once the foot, the plate's
/// padding and the margin above and below are taken, and one row however
/// short the glass.
pub fn rows_held(height: u32, row_height: u32) -> i32 {
    let rows = (height / row_height.max(1)) as usize;
    let taken = FOOT_ROWS + PADDING_ROWS + 2 * MARGIN_ROWS;
    (i32::try_from(rows.saturating_sub(taken)).unwrap_or(i32::MAX)).max(1)
}

/// How strongly the column is drawn while up, plate and lines as one.
/// Stronger than a notice's: the column is text laid over the session's, and
/// at a notice's strength the text under it reads through and tangles with
/// its own.
pub const OPACITY: f32 = 0.92;

/// The strength of a line that is not set strong, as a grey on the black
/// plate.
const DIM: f32 = 0.55;

/// The cells a row's number takes: as many as the widest slot number, 99.
const NUMBER_CELLS: usize = 2;
/// The cells between a row's number and its title.
const GAP_CELLS: usize = 2;

/// One line of the column, in cells of the OSD type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    /// Set at full strength: the channel on screen, and a bank's band. Every
    /// other line is dimmer.
    pub strong: bool,
    /// The row of the channel on screen, which stays after a choice while
    /// the rest of the column fades.
    pub on_screen: bool,
    /// The selection's border is round this line.
    pub selected: bool,
}

impl Line {
    /// [`glyphs`] of its text.
    pub fn glyphs(&self) -> impl Iterator<Item = (usize, char)> + '_ {
        glyphs(&self.text)
    }
}

/// The column: the band heading the page where the bank has one, the page's
/// rows, and the foot, top to bottom; `width` is the cells the widest of
/// them may take.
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

/// The column of `page`: each row its number, then its title cut to
/// `title_cells` cells (`general.led_characters`, the measure a strip's
/// window cuts to), the channel on screen strong, a border round
/// `selection` where this page holds it, and the foot reading the page and
/// the page count, and at its left a number being typed, `pending`, the foot
/// then strong.
///
/// `page` is [`crate::bank::BankPager::page`], the value a drawn bank's
/// strips are built from too, and the window builds it afresh on every
/// frame: a title the model takes is in the next column as it is in the
/// next strip.
pub fn column(page: &Page, selection: Option<(BankId, u32)>, title_cells: usize, pending: Option<&str>) -> Column {
    let count = format!("{}/{}", page.index + 1, page.count);
    let typed = pending.map(pending_text).unwrap_or_default();
    let foot_cells = if typed.is_empty() { count.len() } else { typed.len() + 1 + count.len() };
    let width = (NUMBER_CELLS + GAP_CELLS + title_cells).max(foot_cells);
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
        text: format!("{typed}{count:>w$}", w = width - typed.len()),
        strong: pending.is_some(),
        on_screen: false,
        selected: false,
    };
    Column {
        lines: band.chain(rows).chain(std::iter::once(foot)).collect(),
        width,
    }
}

/// The column on `glass`, in cells `cell` magnified `scale` times: a plate a
/// cell wider than the column on each side and as tall as its rows, centred
/// down the well, its left edge the grid's where that stands furthest in
/// over the plate's rows; its lines at two greys; and the selection's
/// border, a rounded rectangle with no fill over its line's own row. The row
/// of the channel on screen is drawn at `held` and the rest at `rest`; where
/// `held` is the stronger, a strip of plate behind that row makes up the
/// difference, so the row stands on a plate of its own as the rest fades.
pub fn column_picture(
    column: &Column,
    glass: &Glass,
    cell: CellMetrics,
    scale: u32,
    held: f32,
    rest: f32,
) -> Picture {
    let alpha = rest.clamp(0.0, 1.0);
    let held = held.clamp(0.0, 1.0);
    let scale = scale.max(1);
    if alpha.max(held) <= 0.0 || cell.width == 0 || cell.height == 0 {
        return Picture::default();
    }
    let (cell_w, cell_h) = (cell.width as i32 * scale as i32, cell.height as i32 * scale as i32);

    let plate_h = column.rows() as f64 * f64::from(cell_h);
    let top = ((glass.height() - plate_h) / 2.0).max(0.0);
    let rows = column.rows().max(1);
    let left = (0..=rows)
        .map(|row| glass.left_edge(top + plate_h * row as f64 / rows as f64))
        .fold(0.0, f64::max);
    let (x, y) = (left.ceil() as i32, top.round() as i32);

    let plate = [
        x as f32,
        y as f32,
        ((column.width as i32 + 2) * cell_w) as f32,
        (column.rows() as i32 * cell_h) as f32,
    ];
    let radius = crate::chrome::CORNER_RADIUS * glass.scale_factor.max(f64::EPSILON) as f32;
    let mut items = vec![Item::Plate {
        rect: plate,
        fill: [0.0, 0.0, 0.0, alpha],
        radius,
        border: None,
    }];

    let top = y + PADDING_ROWS as i32 * cell_h / 2;
    for (i, line) in column.lines.iter().enumerate() {
        let line_y = top + i as i32 * cell_h;
        let line_alpha = if line.on_screen { held } else { alpha };
        if line.on_screen && held > alpha {
            // Over the plate at `alpha`, a strip at this strength comes to
            // `held`: 1 - (1 - alpha)(1 - strip) = held.
            let strip_alpha = 1.0 - (1.0 - held) / (1.0 - alpha).max(f32::EPSILON);
            items.push(Item::Plate {
                rect: [plate[0], line_y as f32, plate[2], cell_h as f32],
                fill: [0.0, 0.0, 0.0, strip_alpha],
                radius,
                border: None,
            });
        }
        if line.selected {
            items.push(Item::Plate {
                rect: [
                    x as f32 + cell_w as f32 / 2.0,
                    line_y as f32,
                    plate[2] - cell_w as f32,
                    cell_h as f32,
                ],
                fill: [0.0; 4],
                radius,
                border: Some((glass.scale_factor.max(1.0).round() as f32, [1.0, 1.0, 1.0, alpha])),
            });
        }
        let grey = if line.strong { 1.0 } else { DIM };
        items.push(Item::Text {
            origin: (x + cell_w, line_y),
            glyphs: line.glyphs().collect(),
            cell,
            scale: (scale, scale),
            color: [grey, grey, grey, line_alpha],
        });
    }
    Picture { items }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bank::{BankPager, Numbering, PageRow};
    use crate::channels::Channels;
    use crate::osd::{cell, face, TYPE_SCALE};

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

    /// A flat glass 800 px wide and `height` tall.
    fn glass(height: f64) -> Glass {
        Glass {
            left: 0.0,
            params: term::DistortionParams {
                width: 800.0,
                height,
                frame_size: 0.0,
                screen_curvature: 0.0,
                screen_curvature_size: 0.6,
                normalized_screen_scale: 1.0,
                total_width: 800.0,
                total_height: height,
            },
            scale_factor: 1.0,
        }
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
        assert_eq!(cell(unifont).height, 16, "Unifont is 16 pixels tall");
        assert_eq!(type_scale(1.5), (1.5 * TYPE_SCALE as f64).round() as u32);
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
        let column = column(&page, Some((0, 15)), 12, None);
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

        let elsewhere = super::column(&page, Some((1, 15)), 12, None);
        assert!(elsewhere.lines.iter().all(|line| !line.selected), "another bank's slot");
        let staying = super::column(&page, None, 12, None);
        assert!(staying.lines.iter().all(|line| !line.selected), "no border in the stay");
    }

    /// A number being typed stands at the foot's left, the page count still
    /// at its right, and the foot strong while it waits.
    #[test]
    fn a_number_being_typed_shows_at_the_foot() {
        let page = Page { bank: 0, rows: vec![row(1, "vim", true)], band: None, index: 0, count: 2 };
        let column = column(&page, Some((0, 1)), 12, Some("1"));
        let foot = column.lines.last().unwrap();
        assert_eq!(foot.text, "1-           1/2");
        assert!(foot.strong);
        assert_eq!(column.width, 16, "the column keeps its width");

        let at = Instant::now();
        let (glass, cell) = (glass(900.0), CellMetrics { width: 8, height: 16, baseline: 14 });
        let shown = |state: &OsdState| {
            let ctx = FrameCtx {
                now: at,
                wall: chrono::NaiveDateTime::default(),
                page: &page,
                selection: state.selection(),
                glass: &glass,
                cell,
                title_cells: 12,
                on_air: OnAir { bank: 0, slot: 1 },
                pending: Some("1"),
            };
            MultiSync::default().frame(state, &ctx).map(|picture| picture.chars().collect::<String>())
        };
        assert!(shown(&OsdState::Up { bank: 0, slot: 1 }).unwrap().contains("1-"));
        assert!(!shown(&OsdState::After { since: at }).unwrap().contains("1-"), "not in the stay");
        assert_eq!(shown(&OsdState::Down), None, "nothing with the column down");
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
        let column = column(&page, Some((3, 1)), 12, None);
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
        let column = column(&page, None, 5, None);
        assert_eq!(texts(&column)[..2], [" 1  日本", " 2  abcde"]);
        let glyphs: Vec<(usize, char)> = column.lines[0].glyphs().collect();
        assert_eq!(glyphs, [(0, ' '), (1, '1'), (2, ' '), (3, ' '), (4, '日'), (6, '本')]);
    }

    /// The page length and the column are one rule: a page of as many rows
    /// as a glass holds, under a band, lays out to a plate that leaves a row
    /// of its type clear above and below.
    #[test]
    fn a_page_of_the_rows_held_fits_its_glass() {
        let line = cell(face(&config::Config::default())).height * TYPE_SCALE;
        for height in [5 * line, 12 * line + 7, 29 * line, 900] {
            let held = rows_held(height, line) as u32;
            let page = Page {
                bank: 1,
                rows: (1..held).map(|slot| row(slot, "sh", slot == 1)).collect(),
                band: Some("tmux".to_string()),
                index: 0,
                count: 1,
            };
            let column = column(&page, None, 12, None);
            let taken = (column.rows() + 2 * MARGIN_ROWS) as u32 * line;
            assert!(taken <= height && height - taken < line, "{height} pixels");
        }
    }

    /// The column follows a channel's title as live as the chassis does:
    /// both are built from the pager's page as the model stands, each frame,
    /// so a title the model takes while the OSD is up is in the next column
    /// with nothing called between but the build itself.
    #[test]
    fn a_title_set_while_up_is_in_the_next_column() {
        let (mut set, pager) = bank(13);
        let osd = OsdState::Up { bank: 0, slot: 3 };
        set.set_title(0, 3, "vim");
        let page = pager.page(&set);
        assert!(texts(&column(&page, osd.selection(), 12, None)).contains(&" 3  vim"));

        set.set_title(0, 3, "htop");
        let page = pager.page(&set);
        let lines = column(&page, osd.selection(), 12, None);
        assert!(texts(&lines).contains(&" 3  htop"), "{:?}", texts(&lines));
        assert!(lines.lines.iter().any(|line| line.selected && line.text == " 3  htop"));
    }

    /// The page is as many rows as the glass holds, however tall.
    #[test]
    fn a_page_is_what_the_glass_holds() {
        let unifont = CellMetrics { width: 8, height: 16, baseline: 14 };
        let osd = MultiSync::default();
        assert_eq!(osd.page_rows(&glass(900.0), unifont), 24);
        assert_eq!(osd.page_rows(&glass(10.0 * 32.0), unifont), 6);
        assert_eq!(osd.page_rows(&glass(2000.0), unifont), 58, "no cap");
    }

    /// The stay lasts as long as a notice: the chosen row holds, then fades.
    #[test]
    fn the_stay_lasts_as_long_as_a_notice() {
        let at = Instant::now();
        let after = OsdState::After { since: at };
        assert_eq!(strengths(&after, at), Some((OPACITY, OPACITY)));
        assert!(strengths(&after, at + NOTICE_HOLD).is_some());
        assert_eq!(strengths(&after, at + NOTICE_HOLD + NOTICE_FADE), None);
        assert_eq!(strengths(&OsdState::Down, at), None);
        assert_eq!(strengths(&OsdState::Up { bank: 0, slot: 1 }, at), Some((OPACITY, OPACITY)));
    }

    /// After a choice the chosen row holds while the rest of the column
    /// fades at once.
    #[test]
    fn the_rest_fades_at_once_and_the_chosen_row_holds() {
        let at = Instant::now();
        let after = OsdState::After { since: at };
        let (_, half) = strengths(&after, at + NOTICE_FADE / 2).unwrap();
        assert!(half > 0.0 && half < OPACITY, "{half}");
        assert_eq!(strengths(&after, at + NOTICE_FADE), Some((OPACITY, 0.0)), "the chosen row holds");
    }

    /// A frame is owed through the rest's fade and once more when it is
    /// over, none through the hold, and one each time through the chosen
    /// row's fade; after it, the multisync draws nothing more.
    #[test]
    fn the_stay_owes_frames_through_each_fade_and_none_through_the_hold() {
        let wall = chrono::NaiveDateTime::default();
        let at = Instant::now();
        let after = OsdState::After { since: at };
        let mut osd = MultiSync::default();
        let raised = OnAir { bank: 0, slot: 1 };
        assert_eq!(osd.choice_landed(at, true, raised), AfterChoice::Stay);
        let mid = at + NOTICE_FADE / 2;
        assert_eq!(osd.frame_drawn(mid, wall, &after), Some(mid));
        let faded = at + NOTICE_FADE;
        assert_eq!(osd.frame_drawn(faded, wall, &after), Some(faded), "the frame that draws the rest gone");
        assert_eq!(osd.frame_drawn(faded, wall, &after), Some(at + NOTICE_HOLD));
        let fading = at + NOTICE_HOLD + NOTICE_FADE / 2;
        assert_eq!(osd.frame_drawn(fading, wall, &after), Some(fading));
        assert_eq!(osd.frame_drawn(at + NOTICE_HOLD + NOTICE_FADE, wall, &after), None);
        assert_eq!(osd.frame_drawn(at, wall, &OsdState::Down), None);
    }
}
