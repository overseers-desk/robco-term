//! The channel mark: the number of the channel on screen, and the clock
//! where a chassis shows one, set large in the glass's top-right corner as a
//! TV's own lettering was. It holds and fades as a notice does. Each chassis
//! that shows one gives its [`MarkLook`].

use std::time::{Duration, Instant};

use chrono::Timelike;
use term::CellMetrics;

use crate::overlay::{hold_then_fade, NOTICE_FADE, NOTICE_HOLD};

use super::glass::Glass;
use super::picture::{Item, Picture};
use super::FrameCtx;

/// How the clock under the number reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockFormat {
    /// `10:42`
    HoursMinutes,
    /// `10:42:07`
    HoursMinutesSeconds,
}

impl ClockFormat {
    /// The clock at `wall`, on the 24-hour dial.
    pub fn text(self, wall: chrono::NaiveDateTime) -> String {
        match self {
            ClockFormat::HoursMinutes => format!("{:02}:{:02}", wall.hour(), wall.minute()),
            ClockFormat::HoursMinutesSeconds => {
                format!("{:02}:{:02}:{:02}", wall.hour(), wall.minute(), wall.second())
            }
        }
    }

    /// How long after `wall` the clock next reads differently.
    pub(super) fn until_change(self, wall: chrono::NaiveDateTime) -> Duration {
        // A leap second's nanoseconds run past a whole second.
        let into_second = Duration::from_nanos(u64::from(wall.nanosecond().min(999_999_999)));
        let second = Duration::from_secs(1) - into_second;
        match self {
            ClockFormat::HoursMinutes => second + Duration::from_secs(u64::from(59 - wall.second().min(59))),
            ClockFormat::HoursMinutesSeconds => second,
        }
    }
}

/// How one chassis letters its mark.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MarkLook {
    /// Straight RGBA at full strength.
    pub color: [f32; 4],
    /// How tall the number's cell stands, as a share of the glass's height;
    /// the face is magnified by the nearest whole multiple.
    pub number_scale: f64,
    /// The same for the clock's.
    pub clock_scale: f64,
    /// How many times the face is magnified down for each time across: 1
    /// for square, 2 for Teletext's double height.
    pub height_ratio: u32,
    /// A copy of each line one face pixel down and right, under it.
    pub shadow: Option<[f32; 4]>,
}

/// One showing of the mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChannelMark {
    /// When it was put up; it holds and fades from here.
    pub since: Instant,
    /// The slot number it shows.
    pub number: u32,
    /// The clock under it, or none.
    pub clock: Option<ClockFormat>,
    /// The instant the clock was last found to turn next, while it is held.
    clock_due: Option<Instant>,
}

impl ChannelMark {
    /// The mark put up at `since`, showing `number` and, where `clock` says,
    /// the clock.
    pub fn new(since: Instant, number: u32, clock: Option<ClockFormat>) -> Self {
        ChannelMark { since, number, clock, clock_due: None }
    }

    /// How strongly it is drawn at `now`, [`hold_then_fade`].
    pub fn alpha(&self, now: Instant) -> f32 {
        hold_then_fade(self.since, now)
    }

    /// The mark on the glass at `ctx.now`, lettered as `look` says, or `None`
    /// once it has faded.
    ///
    /// The number stands over the clock, each line flush right, the box they
    /// make kept one of the number's cells in from the grid's right and top
    /// edges where the glass shows them over the box.
    pub fn picture(&self, ctx: &FrameCtx, look: &MarkLook) -> Option<Picture> {
        let alpha = self.alpha(ctx.now);
        let cell = ctx.cell;
        if alpha <= 0.0 || cell.width == 0 || cell.height == 0 {
            return None;
        }
        let height = ctx.glass.height();
        let scale = |share: f64| {
            let ratio = look.height_ratio.max(1);
            let across = magnification(share / f64::from(ratio), height, cell);
            (across, across * ratio)
        };
        let number = Line::new(self.number.to_string(), scale(look.number_scale), cell);
        let clock = self.clock.map(|format| Line::new(format.text(ctx.wall), scale(look.clock_scale), cell));
        let gap = clock.as_ref().map_or(0, |clock| clock.height / 2);
        let width = number.width.max(clock.as_ref().map_or(0, |clock| clock.width));
        let box_height = number.height + clock.as_ref().map_or(0, |clock| gap + clock.height);
        let margin = (number.width / number.text.chars().count().max(1) as i32, number.height);
        let (x, y) = top_right(ctx.glass, (width, box_height), margin);

        let mut items = Vec::new();
        let mut top = y;
        for line in std::iter::once(&number).chain(clock.as_ref()) {
            let origin = (x + width - line.width, top);
            if let Some(shadow) = look.shadow {
                let (dx, dy) = (line.scale.0 as i32, line.scale.1 as i32);
                items.push(line.item((origin.0 + dx, origin.1 + dy), cell, faded(shadow, alpha)));
            }
            items.push(line.item(origin, cell, faded(look.color, alpha)));
            top += line.height + gap;
        }
        Some(Picture { items })
    }

    /// When the mark next looks different, asked at `now` with the clock on
    /// the wall reading `wall`: while held, the clock's next turn where it
    /// shows one and otherwise the hold's end; every frame through the fade;
    /// `None` once it has gone. Asked as [`super::OsdStyle::frame_drawn`] is:
    /// the turn it gave, once reached, is answered with `now`, a frame owed
    /// to draw the clock's new reading, and the turn after it is given next.
    pub fn next_change(&mut self, now: Instant, wall: chrono::NaiveDateTime) -> Option<Instant> {
        let hold_end = self.since + NOTICE_HOLD;
        if now >= hold_end + NOTICE_FADE {
            return None;
        }
        if now >= hold_end {
            return Some(now);
        }
        let Some(format) = self.clock else {
            return Some(hold_end);
        };
        if let Some(due) = self.clock_due.filter(|&due| due > now) {
            return Some(hold_end.min(due));
        }
        let owed = self.clock_due.is_some();
        let due = now + format.until_change(wall);
        self.clock_due = Some(due);
        Some(if owed { now } else { hold_end.min(due) })
    }
}

/// A line of the mark, its size in the window's pixels.
struct Line {
    text: String,
    /// Across and down.
    scale: (u32, u32),
    width: i32,
    height: i32,
}

impl Line {
    fn new(text: String, scale: (u32, u32), cell: CellMetrics) -> Self {
        let cells = text.chars().count() as i32;
        let (width, height) = (cells * (cell.width * scale.0) as i32, (cell.height * scale.1) as i32);
        Line { text, scale, width, height }
    }

    fn item(&self, origin: (i32, i32), cell: CellMetrics, color: [f32; 4]) -> Item {
        Item::Text {
            origin,
            glyphs: self.text.chars().enumerate().collect(),
            cell,
            scale: self.scale,
            color,
        }
    }
}

/// The whole multiple that brings a cell `cell` nearest to `share` of a glass
/// `height` tall, and never less than one.
fn magnification(share: f64, height: f64, cell: CellMetrics) -> u32 {
    (share * height / f64::from(cell.height.max(1))).round().max(1.0) as u32
}

fn faded(color: [f32; 4], alpha: f32) -> [f32; 4] {
    [color[0], color[1], color[2], color[3] * alpha]
}

/// The points along a side of the box the glass's edge is read at.
const BOX_SAMPLES: usize = 8;

/// Where a box `size` stands in the glass's top-right corner, `margin` in
/// from the grid's right edge over the box's rows and its top edge over its
/// columns: its top-left, in the window. Curved glass draws its corner in
/// furthest, so the box is placed from the inset rectangle and placed again
/// from the edges where it then stands.
fn top_right(glass: &Glass, (width, height): (i32, i32), (margin_x, margin_y): (i32, i32)) -> (i32, i32) {
    let [inset_x, inset_y, inset_w, _] = glass.inset_rect();
    let (w, h) = (f64::from(width), f64::from(height));
    let (mx, my) = (f64::from(margin_x), f64::from(margin_y));
    let mut x = inset_x + inset_w - mx - w;
    let mut y = inset_y + my;
    let along = |from: f64, extent: f64| (0..=BOX_SAMPLES).map(move |i| from + extent * i as f64 / BOX_SAMPLES as f64);
    for _ in 0..2 {
        let right = along(y, h).map(|at| glass.right_edge(at)).fold(f64::INFINITY, f64::min);
        let top = along(x, w).map(|at| glass.top_edge(at)).fold(0.0, f64::max);
        x = (right - mx - w).max(inset_x);
        y = top + my;
    }
    (x.floor() as i32, y.ceil() as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bank::Page;
    use crate::osd::OnAir;

    const EGA: CellMetrics = CellMetrics { width: 8, height: 8, baseline: 7 };

    const LOOK: MarkLook = MarkLook {
        color: [0.24, 1.0, 0.24, 1.0],
        number_scale: 0.1,
        clock_scale: 0.05,
        height_ratio: 1,
        shadow: Some([0.0, 0.0, 0.0, 0.75]),
    };

    fn wall(h: u32, m: u32, s: u32, ms: u32) -> chrono::NaiveDateTime {
        chrono::NaiveDate::from_ymd_opt(2026, 12, 21)
            .unwrap()
            .and_hms_milli_opt(h, m, s, ms)
            .unwrap()
    }

    fn glass(curvature: f64) -> Glass {
        Glass {
            left: 40.0,
            params: term::DistortionParams {
                width: 1200.0,
                height: 800.0,
                frame_size: 0.0,
                screen_curvature: curvature,
                screen_curvature_size: term::distortion::SCREEN_CURVATURE_SIZE,
                normalized_screen_scale: 1.0,
                total_width: 1200.0,
                total_height: 800.0,
            },
            scale_factor: 1.0,
        }
    }

    fn page() -> Page {
        Page { bank: 0, rows: Vec::new(), band: None, index: 0, count: 1 }
    }

    fn ctx<'a>(now: Instant, glass: &'a Glass, page: &'a Page) -> FrameCtx<'a> {
        FrameCtx {
            now,
            wall: wall(10, 42, 7, 300),
            page,
            selection: None,
            glass,
            cell: EGA,
            title_cells: 12,
            on_air: OnAir { bank: 0, slot: 12 },
        }
    }

    fn mark(since: Instant, clock: Option<ClockFormat>) -> ChannelMark {
        ChannelMark::new(since, 12, clock)
    }

    /// Each line's text and magnification, shadows left out.
    fn lines(picture: &Picture) -> Vec<(String, u32)> {
        picture
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Text { glyphs, scale, color, .. } if color[1] > 0.5 => {
                    Some((glyphs.iter().map(|&(_, c)| c).collect(), scale.0))
                }
                _ => None,
            })
            .collect()
    }

    /// Every line's box in the window, shadows included.
    fn boxes(picture: &Picture) -> Vec<[f64; 4]> {
        picture
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Text { origin, glyphs, cell, scale, .. } => Some([
                    f64::from(origin.0),
                    f64::from(origin.1),
                    f64::from(glyphs.len() as u32 * cell.width * scale.0),
                    f64::from(cell.height * scale.1),
                ]),
                Item::Plate { .. } => None,
            })
            .collect()
    }

    #[test]
    fn the_number_stands_over_the_clock() {
        let (glass, page, at) = (glass(0.0), page(), Instant::now());
        let shown = mark(at, Some(ClockFormat::HoursMinutes)).picture(&ctx(at, &glass, &page), &LOOK).unwrap();
        assert_eq!(lines(&shown), [("12".to_string(), 10), ("10:42".to_string(), 5)]);
        let alone = mark(at, None).picture(&ctx(at, &glass, &page), &LOOK).unwrap();
        assert_eq!(lines(&alone), [("12".to_string(), 10)]);
        assert_eq!(ClockFormat::HoursMinutesSeconds.text(wall(9, 5, 3, 0)), "09:05:03");
    }

    /// On flat glass the number's right edge stands one of its cells in from
    /// the grid's, and its top one cell down; on curved glass the box stays
    /// inside the rectangle the glass shows whole.
    #[test]
    fn it_stands_in_the_top_right_corner_inside_the_glass() {
        let (page, at) = (page(), Instant::now());
        let flat = glass(0.0);
        let shown = mark(at, Some(ClockFormat::HoursMinutes)).picture(&ctx(at, &flat, &page), &LOOK).unwrap();
        let Item::Text { origin, .. } = &shown.items[1] else { panic!() };
        assert_eq!(*origin, (40 + 1200 - 80 - 2 * 80, 80));

        for curvature in [0.0, 0.3, 0.6] {
            let glass = glass(curvature);
            let [ix, iy, iw, ih] = glass.inset_rect();
            let shown = mark(at, Some(ClockFormat::HoursMinutes)).picture(&ctx(at, &glass, &page), &LOOK).unwrap();
            for [x, y, w, h] in boxes(&shown) {
                assert!(x >= ix && y >= iy && x + w <= ix + iw && y + h <= iy + ih, "{curvature}: {x} {y} {w} {h}");
                assert!(x + w > ix + iw / 2.0 && y < iy + ih / 2.0, "{curvature}: in the top-right");
            }
        }
    }

    #[test]
    fn it_holds_and_fades_as_a_notice() {
        let (glass, page, at) = (glass(0.0), page(), Instant::now());
        let shown = mark(at, None);
        for later in [Duration::ZERO, NOTICE_HOLD, NOTICE_HOLD + NOTICE_FADE / 2, NOTICE_HOLD + NOTICE_FADE] {
            assert_eq!(shown.alpha(at + later), hold_then_fade(at, at + later));
        }
        let half = shown.picture(&ctx(at + NOTICE_HOLD + NOTICE_FADE / 2, &glass, &page), &LOOK).unwrap();
        let Item::Text { color, .. } = &half.items[1] else { panic!() };
        assert!((color[3] - 0.5).abs() < 0.01, "{color:?}");
        assert_eq!(shown.picture(&ctx(at + NOTICE_HOLD + NOTICE_FADE, &glass, &page), &LOOK), None);
    }

    /// Held, it wakes when the clock turns or the hold ends, whichever is
    /// first, and with no clock at the hold's end; fading, every frame;
    /// faded, never.
    #[test]
    fn it_wakes_when_it_next_looks_different() {
        let at = Instant::now();
        let mut minutes = mark(at, Some(ClockFormat::HoursMinutes));
        assert_eq!(minutes.next_change(at, wall(10, 42, 58, 500)), Some(at + Duration::from_millis(1500)));
        assert_eq!(mark(at, Some(ClockFormat::HoursMinutes)).next_change(at, wall(10, 42, 7, 0)), Some(at + NOTICE_HOLD));
        let mut seconds = mark(at, Some(ClockFormat::HoursMinutesSeconds));
        assert_eq!(seconds.next_change(at, wall(10, 42, 7, 250)), Some(at + Duration::from_millis(750)));
        assert_eq!(mark(at, None).next_change(at, wall(10, 42, 59, 900)), Some(at + NOTICE_HOLD));

        let fading = at + NOTICE_HOLD + NOTICE_FADE / 2;
        assert_eq!(minutes.next_change(fading, wall(10, 42, 7, 0)), Some(fading));
        assert_eq!(minutes.next_change(at + NOTICE_HOLD + NOTICE_FADE, wall(10, 42, 7, 0)), None);
    }

    /// Woken when the clock turns, it owes the frame that draws the new
    /// reading, and asked again after that frame it gives the turn after.
    #[test]
    fn the_clocks_turn_owes_a_frame() {
        let at = Instant::now();
        let mut minutes = mark(at, Some(ClockFormat::HoursMinutes));
        let turn = at + Duration::from_millis(1500);
        assert_eq!(minutes.next_change(at, wall(10, 42, 58, 500)), Some(turn));
        assert_eq!(minutes.next_change(at + Duration::from_millis(500), wall(10, 42, 59, 0)), Some(turn), "nothing between");
        assert_eq!(minutes.next_change(turn, wall(10, 43, 0, 0)), Some(turn), "owed as it turns");
        let frame = turn + Duration::from_millis(16);
        assert_eq!(minutes.next_change(frame, wall(10, 43, 0, 16)), Some(at + NOTICE_HOLD), "then the hold's end");

        let mut seconds = mark(at, Some(ClockFormat::HoursMinutesSeconds));
        let tick = at + Duration::from_millis(750);
        assert_eq!(seconds.next_change(at, wall(10, 42, 7, 250)), Some(tick));
        assert_eq!(seconds.next_change(tick, wall(10, 42, 8, 0)), Some(tick), "owed as it turns");
        let frame = tick + Duration::from_millis(16);
        assert_eq!(seconds.next_change(frame, wall(10, 42, 8, 16)), Some(frame + Duration::from_millis(984)));
    }
}
