//! The multisync, a 90s NEC MultiSync monitor's on-screen menu: the page as
//! a column of numbered titles on a dark plate at the glass's left, the
//! selection boxed. A choice made on it fades it out at once, the chosen
//! row last. A choice made with the column down puts up a small plate in the
//! top-right corner, the number and title of the channel on screen; so does
//! a move to another slot, which changes nothing else on the screen. NEC's
//! MultiSync XP37 Plus did the like: a control changed by its own key on the
//! remote, with no menu up, showed a display of its own for three seconds.

use std::time::{Duration, Instant};

use term::CellMetrics;

use crate::bank::Page;
use crate::channels::BankId;
use crate::overlay::{hold_then_fade, next_change, NOTICE_FADE};

use super::glass::Glass;
use super::picture::{Item, Picture};
use super::mark::top_right;
use super::{cells_of, cut, glyphs, pending_text, type_scale, Choice, FrameCtx, OnAir, OsdState, OsdStyle};

/// How long the chosen row takes to fade once a choice is made, the rest of
/// the column going in [`NOTICE_FADE`].
const ROW_FADE: Duration = Duration::from_millis(500);

/// The multisync's half of the OSD.
#[derive(Debug, Default)]
pub struct MultiSync {
    /// When a choice took the column down, while it fades.
    leaving: Option<Instant>,
    /// When the plate was put up, while it stands.
    plate: Option<Instant>,
}

impl OsdStyle for MultiSync {
    /// As many rows as the glass holds.
    fn page_rows(&self, glass: &Glass, cell: CellMetrics) -> i32 {
        rows_held(glass.height() as u32, cell.height * type_scale(glass.scale_factor))
    }

    fn raised(&mut self, _: Instant, _: OnAir) {
        *self = MultiSync::default();
    }

    fn choice_landed(&mut self, now: Instant, was_up: bool, choice: Choice, _: OnAir) {
        self.leaving = was_up.then_some(now);
        self.plate = (!was_up || choice == Choice::Moved).then_some(now);
    }

    fn lowered(&mut self, _: Instant) {
        *self = MultiSync::default();
    }

    fn frame(&self, state: &OsdState, ctx: &FrameCtx) -> Option<Picture> {
        if state.is_up() {
            return Some(self.column(ctx, ctx.pending, OPACITY, OPACITY));
        }
        let mut items = Vec::new();
        if let Some(since) = self.leaving {
            let left = |fade| OPACITY * faded(since, ctx.now, fade);
            items.extend(self.column(ctx, None, left(ROW_FADE), left(NOTICE_FADE)).items);
        }
        if let Some(since) = self.plate {
            items.extend(plate_picture(ctx, OPACITY * hold_then_fade(since, ctx.now)).items);
        }
        (!items.is_empty()).then_some(Picture { items })
    }

    /// Down, a frame each time it is asked while the column or the plate
    /// fades, and one more to draw it gone; while only the plate stands, none
    /// until its hold ends.
    fn frame_drawn(&mut self, now: Instant, _: chrono::NaiveDateTime, state: &OsdState) -> Option<Instant> {
        if state.is_up() {
            return None;
        }
        if let Some(since) = self.leaving {
            self.leaving = (now < since + ROW_FADE).then_some(since);
            return Some(now);
        }
        let next = next_change(self.plate?, now);
        if next.is_none() {
            self.plate = None;
            return Some(now);
        }
        next
    }
}

impl MultiSync {
    /// The page as [`column_picture`] draws it, the row of the channel on
    /// screen at `row` and the rest at `rest`.
    fn column(&self, ctx: &FrameCtx, pending: Option<&str>, row: f32, rest: f32) -> Picture {
        let column = column(ctx.page, ctx.selection, ctx.title_cells, pending);
        column_picture(&column, ctx.glass, ctx.cell, type_scale(ctx.glass.scale_factor), row, rest)
    }
}

/// How much is left at `now` of what began a fade `fade` long at `since`.
fn faded(since: Instant, now: Instant, fade: Duration) -> f32 {
    let gone = now.saturating_duration_since(since).as_secs_f32() / fade.as_secs_f32();
    (1.0 - gone).clamp(0.0, 1.0)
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
    /// The row of the channel on screen, which a choice leaves on the glass
    /// a little longer than the rest of the column.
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
/// of the channel on screen is drawn at `row` and the rest at `rest`; where
/// `row` is the stronger, a strip of plate behind that row makes up the
/// difference, so the row stands on a plate of its own as the rest fades.
pub fn column_picture(
    column: &Column,
    glass: &Glass,
    cell: CellMetrics,
    scale: u32,
    row: f32,
    rest: f32,
) -> Picture {
    let alpha = rest.clamp(0.0, 1.0);
    let row = row.clamp(0.0, 1.0);
    let scale = scale.max(1);
    if alpha.max(row) <= 0.0 || cell.width == 0 || cell.height == 0 {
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
        let line_alpha = if line.on_screen { row } else { alpha };
        if line.on_screen && row > alpha {
            // Over the plate at `alpha`, a strip at this strength comes to
            // `row`: 1 - (1 - alpha)(1 - strip) = row.
            let strip_alpha = 1.0 - (1.0 - row) / (1.0 - alpha).max(f32::EPSILON);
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

/// The plate in the glass's top-right corner at `alpha`: the number and title
/// of the channel on screen, set as its row in the column is, a cell in from
/// the grid's right edge and as far from its top.
fn plate_picture(ctx: &FrameCtx, alpha: f32) -> Picture {
    let cell = ctx.cell;
    let Some(row) = ctx.page.rows.iter().find(|row| row.current) else {
        return Picture::default();
    };
    if alpha <= 0.0 || cell.width == 0 || cell.height == 0 {
        return Picture::default();
    }
    let scale = type_scale(ctx.glass.scale_factor);
    let (cell_w, cell_h) = ((cell.width * scale) as i32, (cell.height * scale) as i32);
    let number = row.number.to_string();
    // The plate's own two cells and the margin's two leave the title the rest.
    let across = (ctx.glass.inset_rect()[2] as i32 / cell_w).max(0) as usize;
    let room = across.saturating_sub(4 + number.len() + GAP_CELLS);
    let title = cut(&row.title, ctx.title_cells.min(room));
    let text = if title.is_empty() { number } else { format!("{number}{:w$}{title}", "", w = GAP_CELLS) };
    let cells: usize = text.chars().map(cells_of).sum();
    let size = ((cells as i32 + 2) * cell_w, (1 + PADDING_ROWS as i32) * cell_h);
    let (x, y) = top_right(ctx.glass, size, (cell_w, cell_w));
    Picture {
        items: vec![
            Item::Plate {
                rect: [x as f32, y as f32, size.0 as f32, size.1 as f32],
                fill: [0.0, 0.0, 0.0, alpha],
                radius: crate::chrome::CORNER_RADIUS * ctx.glass.scale_factor.max(f64::EPSILON) as f32,
                border: None,
            },
            Item::Text {
                origin: (x + cell_w, y + PADDING_ROWS as i32 * cell_h / 2),
                glyphs: glyphs(&text).collect(),
                cell,
                scale: (scale, scale),
                color: [1.0, 1.0, 1.0, alpha],
            },
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bank::{BankPager, Numbering, PageRow};
    use crate::channels::Channels;
    use crate::osd::{cell, face, TYPE_SCALE};
    use crate::overlay::NOTICE_HOLD;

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
                grid_left: 0.0,
                grid_top: 0.0,
                total_width: 800.0,
                total_height: height,
            },
            scale_factor: 1.0,
        }
    }

    const UNIFONT: CellMetrics = CellMetrics { width: 8, height: 16, baseline: 14 };

    fn ctx<'a>(now: Instant, glass: &'a Glass, page: &'a Page) -> FrameCtx<'a> {
        FrameCtx {
            now,
            wall: chrono::NaiveDateTime::default(),
            page,
            selection: None,
            glass,
            cell: UNIFONT,
            title_cells: 12,
            on_air: OnAir { bank: 0, slot: 1 },
            pending: None,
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
        let chosen = super::column(&page, None, 12, None);
        assert!(chosen.lines.iter().all(|line| !line.selected), "no border once a choice is made");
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

        let glass = glass(900.0);
        let ctx = |state: &OsdState| FrameCtx {
            selection: state.selection(),
            pending: Some("1"),
            ..ctx(Instant::now(), &glass, &page)
        };
        let up = OsdState::Up { bank: 0, slot: 1 };
        let shown = MultiSync::default().frame(&up, &ctx(&up)).unwrap();
        assert!(shown.chars().collect::<String>().contains("1-"));
        assert_eq!(MultiSync::default().frame(&OsdState::Down, &ctx(&OsdState::Down)), None);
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
        let osd = MultiSync::default();
        assert_eq!(osd.page_rows(&glass(900.0), UNIFONT), 24);
        assert_eq!(osd.page_rows(&glass(10.0 * 32.0), UNIFONT), 6);
        assert_eq!(osd.page_rows(&glass(2000.0), UNIFONT), 58, "no cap");
    }

    /// Slots 1 to 4 of the home bank, the second on screen.
    fn page() -> Page {
        Page {
            bank: 0,
            rows: vec![row(1, "mail", false), row(2, "editor", true), row(3, "", false), row(4, "logs", false)],
            band: None,
            index: 0,
            count: 1,
        }
    }

    const ON_AIR: OnAir = OnAir { bank: 0, slot: 2 };

    /// Each line of type in `picture`, with how strongly it is drawn.
    fn lines(picture: Option<Picture>) -> Vec<(String, f32)> {
        let items = picture.map(|picture| picture.items).unwrap_or_default();
        items
            .iter()
            .filter_map(|item| match item {
                Item::Text { glyphs, color, .. } => Some((glyphs.iter().map(|&(_, c)| c).collect(), color[3])),
                Item::Plate { .. } => None,
            })
            .collect()
    }

    /// A choice made on the column fades all of it from that moment, the
    /// chosen row last, and leaves nothing: no plate, and no frame owed.
    #[test]
    fn a_choice_on_the_column_fades_it_at_once_the_chosen_row_last() {
        let (glass, page, at) = (glass(900.0), page(), Instant::now());
        let mut osd = MultiSync::default();
        osd.raised(at, ON_AIR);
        osd.choice_landed(at, true, Choice::Brought, ON_AIR);
        let strength = |osd: &MultiSync, now, text| {
            let lines = lines(osd.frame(&OsdState::Down, &ctx(now, &glass, &page)));
            lines.iter().find(|line| line.0 == text).expect("its row").1
        };
        let soon = at + NOTICE_FADE / 2;
        assert!(strength(&osd, soon, " 2  editor") < OPACITY, "it holds for nothing");
        assert!(strength(&osd, soon, " 4  logs") < strength(&osd, soon, " 2  editor"));
        let alone = at + NOTICE_FADE;
        assert_eq!(strength(&osd, alone, " 4  logs"), 0.0);
        assert!(strength(&osd, alone, " 2  editor") > 0.0);

        let wall = chrono::NaiveDateTime::default();
        assert_eq!(osd.frame_drawn(alone, wall, &OsdState::Down), Some(alone));
        let gone = at + ROW_FADE;
        assert_eq!(osd.frame_drawn(gone, wall, &OsdState::Down), Some(gone), "the frame that draws it gone");
        assert_eq!(osd.frame(&OsdState::Down, &ctx(gone, &glass, &page)), None);
        assert_eq!(osd.frame_drawn(gone, wall, &OsdState::Down), None);
    }

    /// A choice made with the column down puts up the plate alone: the
    /// number and title of the channel on screen, as long as a notice, a
    /// frame owed only at the hold's end and through the fade.
    #[test]
    fn a_choice_with_the_column_down_shows_the_plate() {
        let (glass, page, at) = (glass(900.0), page(), Instant::now());
        let mut osd = MultiSync::default();
        osd.choice_landed(at, false, Choice::Brought, ON_AIR);
        let shown = |osd: &MultiSync, now| osd.frame(&OsdState::Down, &ctx(now, &glass, &page));
        assert_eq!(lines(shown(&osd, at + NOTICE_HOLD)), [("2  editor".to_string(), OPACITY)]);
        let Item::Plate { rect: [x, y, w, h], .. } = shown(&osd, at).unwrap().items[0] else {
            panic!("the plate comes first");
        };
        assert_eq!([x + w, y], [800.0 - 16.0, 16.0], "a cell in from the corner");
        assert_eq!([w, h], [11.0 * 16.0, 2.0 * 32.0], "a cell either side, half a row above and below");

        let wall = chrono::NaiveDateTime::default();
        let hold_end = at + NOTICE_HOLD;
        assert_eq!(osd.frame_drawn(at, wall, &OsdState::Down), Some(hold_end));
        let gone = hold_end + NOTICE_FADE;
        assert_eq!(osd.frame_drawn(gone, wall, &OsdState::Down), Some(gone), "the frame that draws it gone");
        assert_eq!(shown(&osd, gone), None);
        assert_eq!(osd.frame_drawn(gone, wall, &OsdState::Down), None);
    }

    /// A move leaves the screen as it was, so the plate names the slot the
    /// channel now has, also for a move made on the column, which fades
    /// beside it. Raising the column again takes both away.
    #[test]
    fn a_move_shows_the_plate_and_raising_takes_it_away() {
        let (glass, page, at) = (glass(900.0), page(), Instant::now());
        let mut osd = MultiSync::default();
        osd.choice_landed(at, true, Choice::Moved, ON_AIR);
        let after = |osd: &MultiSync, now| lines(osd.frame(&OsdState::Down, &ctx(now, &glass, &page)));
        assert_eq!(after(&osd, at).len(), 6, "four rows, the foot and the plate");
        assert_eq!(after(&osd, at).last().unwrap().0, "2  editor");
        osd.raised(at, ON_AIR);
        assert!(after(&osd, at).is_empty());
    }

    /// The plate cuts its title to what a narrow glass holds.
    #[test]
    fn a_plate_stays_on_a_narrow_glass() {
        let mut narrow = glass(900.0);
        (narrow.params.width, narrow.params.total_width) = (160.0, 160.0);
        let (page, at) = (page(), Instant::now());
        let picture = plate_picture(&ctx(at, &narrow, &page), OPACITY);
        let Item::Plate { rect: [x, _, w, _], .. } = picture.items[0] else {
            panic!("the plate comes first");
        };
        assert!(x >= 0.0 && x + w <= 160.0, "{x} {w}");
        assert_eq!(lines(Some(picture))[0].0, "2  edi");
    }
}
