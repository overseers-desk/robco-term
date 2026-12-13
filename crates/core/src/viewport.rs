//! Scrollback viewport.
//!
//! rio-vt owns the authoritative line count (`Grid::display_offset`, in
//! whole lines above the bottom), and `Line` indexing folds it in, so this
//! type is not a second copy of that state. It is the policy layer: how a
//! wheel notch, a touchpad's pixels or a Shift-PageUp turn into a position,
//! whether the view follows new output, and the one thing rio-vt cannot
//! hold, a position between two lines.
//!
//! The position is [`ScrollPosition::pos`], rows above the bottom as a
//! float (VTE keeps the same number as `scroll_delta`). rio-vt's offset is
//! held at `ceil(pos)`, and the remainder `ceil(pos) - pos` is the
//! [`shift`](ScrollPosition::shift): the fraction of a row the picture is
//! drawn shifted *up*, with one spare row filled below the last. Ceil rather
//! than floor, because `display_offset == 0` is rio-vt's own definition of
//! "live": with the offset at 0 nothing holds the view against output
//! arriving, and under floor a position of 0.3 rows would leave it there,
//! so the first line of output would yank the picture a whole row in the
//! middle of a gesture. Under ceil any position above 0 pins the view at
//! once; the picture is continuous at 0 (a position of 0.001 is offset 1
//! drawn shifted up by 0.999 of a row, the same pixels as offset 0); and
//! every row index the renderer and the damage path use keeps its meaning.
//!
//! A screen taller than the glass has rows below it, and the position counts
//! those too: it measures the glass's bottom above the screen's bottom, and
//! rio-vt's offset holds only what lies past those rows. The viewport is
//! then part of the screen, and while live it answers to its [`Align`]: it
//! moves when the row it is aligned to moves, so a pan by hand holds until
//! then.
//!
//! How a viewport row relates to the terminal's lines is known here and
//! nowhere else. The renderer, the pointer and the caret ask in viewport
//! rows ([`line`](ScrollPosition::line), [`row_of`](ScrollPosition::row_of),
//! [`absolute_line`](ScrollPosition::absolute_line),
//! [`changed_rows`](ScrollPosition::changed_rows)), so a viewport that moved
//! is nothing any of them has to be told. A change of shift alone moves the
//! picture, not the rows, and changes none of them, except that it shows or
//! hides the spare row: the pointer's gestures and the links under it ask
//! [`window`](ScrollPosition::window), which counts that row while it shows.

use crate::grid::GridView;
use crate::rio_grid::{self, RioGrid};
use crate::selection;
use rio_vt::crosswords::grid::{Dimensions, Scroll};
use rio_vt::crosswords::pos::Line;
use rio_vt::crosswords::{Crosswords, TermDamage};
use rio_vt::event::EventListener;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// The next [`ScrollPosition::screen`] to hand out.
static SCREENS: AtomicU64 = AtomicU64::new(0);

/// Lines per wheel notch.
pub const WHEEL_LINES: i32 = 3;

/// How long a wheel notch takes to arrive. Long enough for the eye to follow
/// the lines on their way, short enough that a run of notches never feels
/// behind the hand.
pub const WHEEL_GLIDE: Duration = Duration::from_millis(120);

/// A glide in progress: from one position to another, on the clock the
/// caller passes in.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Glide {
    from: f32,
    to: f32,
    started: Instant,
}

/// Which row of a screen taller than the glass the viewport keeps in view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    /// The cursor, moving the viewport the least that shows it.
    #[default]
    Cursor,
    /// The lowest row anything is drawn on, on the glass's last row.
    Bottom,
    /// The screen's first row, on the glass's first.
    Top,
}

/// Where the viewport sits, the rows of the screen and its scrollback that
/// the glass shows, and whether it follows output.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollPosition {
    /// Rows above the bottom, fractional. rio-vt holds `ceil(pos)`.
    pos: f32,
    /// True while the view is pinned to the bottom, so new output scrolls it.
    /// Set by reaching the bottom, cleared by scrolling up, exactly as every
    /// terminal behaves.
    follow: bool,
    glide: Option<Glide>,
    /// Rows the glass shows, 0 for as many as the screen has.
    glass: usize,
    /// Screen rows below the glass when the view is live, as last measured.
    hidden: usize,
    align: Align,
    /// The row the viewport last answered to, as `align` names it.
    anchor: Option<i32>,
    /// See [`screen`](Self::screen).
    screen: u64,
}

impl Default for ScrollPosition {
    fn default() -> Self {
        Self {
            pos: 0.0,
            follow: true,
            glide: None,
            glass: 0,
            hidden: 0,
            align: Align::Cursor,
            anchor: None,
            screen: SCREENS.fetch_add(1, Ordering::Relaxed),
        }
    }
}

/// The whole lines rio-vt is asked to hold for a position: the ceiling,
/// per the module doc.
fn lines_for(pos: f32) -> usize {
    pos.ceil().max(0.0) as usize
}

impl ScrollPosition {
    /// Whole lines above the bottom of the scrollback that the top of the
    /// screen sits at: rio-vt's own `display_offset`. Zero means "showing
    /// live output".
    pub fn offset(&self) -> usize {
        lines_for(self.pos).saturating_sub(self.hidden)
    }

    /// The screen line (0 at the screen's top, negative into history) on
    /// the glass's top row.
    pub fn top(&self) -> i32 {
        self.hidden as i32 - lines_for(self.pos) as i32
    }

    /// The screen this position is over, as a number no other position in
    /// the process carries. A position is made with the screen it scrolls
    /// and kept beside it, so a renderer that records this beside the
    /// [`top`](Self::top) it drew can tell another screen put under it.
    pub fn screen(&self) -> u64 {
        self.screen
    }

    pub fn align(&self) -> Align {
        self.align
    }

    /// Which row the viewport keeps in view; the next sync places it there.
    pub fn set_align(&mut self, align: Align) {
        if self.align != align {
            self.align = align;
            self.anchor = None;
        }
    }

    /// The rows the glass shows of this terminal's screen.
    pub fn glass_rows<L: EventListener>(&self, term: &Crosswords<L>) -> usize {
        term.screen_lines() - hidden(self.glass, term)
    }

    /// The rows the glass shows any of: its own, and while the picture is
    /// shifted the spare row under them, which the shift brings up into
    /// view. A shifted position is above the bottom, so that row has a line.
    pub fn visible_rows<L: EventListener>(&self, term: &Crosswords<L>) -> usize {
        self.glass_rows(term) + usize::from(self.shift() > 0.0)
    }

    /// The window a pointer gesture over the glass happens in: the absolute
    /// line on the top row, the [`visible_rows`](Self::visible_rows), and the
    /// grid's columns.
    pub fn window<L: EventListener>(&self, term: &Crosswords<L>) -> selection::Window {
        selection::Window {
            top_line: self.absolute_line(term, 0),
            lines: self.visible_rows(term),
            columns: term.grid.columns(),
        }
    }

    /// The terminal line viewport row `row` shows, and `None` past the screen's
    /// last: the spare row has no line while the viewport is at the bottom.
    pub fn line<L: EventListener>(&self, term: &Crosswords<L>, row: usize) -> Option<Line> {
        let line = self.top() + row as i32;
        (line < term.screen_lines() as i32).then_some(Line(line))
    }

    /// The viewport row screen line `line` is on, `None` above the viewport.
    pub fn row_of(&self, line: Line) -> Option<usize> {
        usize::try_from(line.0 - self.top()).ok()
    }

    /// The absolute line ([`crate::grid`]'s, 0 at the oldest in scrollback)
    /// viewport row `row` shows.
    pub fn absolute_line<L: EventListener>(&self, term: &Crosswords<L>, row: usize) -> usize {
        rio_grid::absolute_line(term, Line(self.top())) + row
    }

    /// The row a mouse report names to the program for absolute line
    /// `line`: its row on the screen, or on the viewport while that reaches
    /// into scrollback.
    pub fn program_row<L: EventListener>(&self, term: &Crosswords<L>, line: usize) -> usize {
        line.saturating_sub(self.absolute_line(term, 0)) + self.top().max(0) as usize
    }

    /// The viewport rows whose lines changed since the caller drew `drawn`,
    /// the [`screen`](Self::screen) and [`top`](Self::top) it last drew from,
    /// and `None` for every row: the terminal damaged them all, the viewport
    /// moved by whatever route, or what was drawn was another screen or
    /// nothing.
    pub fn changed_rows<L: EventListener>(
        &mut self,
        term: &mut Crosswords<L>,
        drawn: Option<(u64, i32)>,
    ) -> Option<Vec<usize>> {
        self.sync(term, self.glass);
        let moved = drawn != Some((self.screen, self.top()));
        // rio-vt names a damaged screen line with its display offset added.
        let offset = term.grid.display_offset() as i32;
        let rows = match term.damage() {
            TermDamage::Full => None,
            TermDamage::Partial(lines) => Some(
                lines
                    .filter(|l| l.damaged)
                    .filter_map(|l| self.row_of(Line(l.line as i32 - offset)))
                    .collect(),
            ),
        };
        term.reset_damage();
        rows.filter(|_| !moved)
    }

    /// Rows above the bottom, fractional.
    pub fn position(&self) -> f32 {
        self.pos
    }

    /// The fraction of a row (0 inclusive to 1 exclusive) the picture is
    /// drawn shifted up from the whole-line layout rio-vt holds. Zero when
    /// the position is a whole number of lines, the bottom included.
    pub fn shift(&self) -> f32 {
        let shift = self.pos.ceil() - self.pos;
        if shift >= 1.0 {
            0.0
        } else {
            shift
        }
    }

    pub fn is_following(&self) -> bool {
        self.follow
    }

    /// A wheel glide is under way: the picture moves on every frame until
    /// [`advance`](Self::advance) says it has arrived.
    pub fn is_gliding(&self) -> bool {
        self.glide.is_some()
    }

    /// Positive `delta` scrolls back into history, matching rio-vt's
    /// `Scroll::Delta` sign. Whole lines, at once, no glide: the keyboard's
    /// repeat would otherwise restart a glide thirty times a second and
    /// crawl.
    pub fn scroll<L: EventListener>(&mut self, term: &mut Crosswords<L>, delta: i32) {
        self.glide = None;
        self.settle(term, self.pos.round() + delta as f32);
    }

    /// A wheel notch: the view sets off for `notches * WHEEL_LINES` lines
    /// further than where it was already going, and arrives over
    /// [`WHEEL_GLIDE`]. Notches during a glide move the destination, not the
    /// picture, so a run of them reads as one motion.
    pub fn scroll_wheel<L: EventListener>(
        &mut self,
        term: &mut Crosswords<L>,
        notches: i32,
        now: Instant,
    ) {
        let going_to = self.glide.map_or(self.pos.round(), |g| g.to);
        let to = clamp(going_to + (notches * WHEEL_LINES) as f32, term, self.hidden);
        if to == self.pos {
            self.glide = None;
            return;
        }
        self.glide = Some(Glide {
            from: self.pos,
            to,
            started: now,
        });
    }

    /// A touchpad's pixels, applied as they arrive: `pixels` up the screen
    /// (into history) over a cell of `cell_height` pixels. No glide; the
    /// fingers are the motion.
    pub fn scroll_pixels<L: EventListener>(
        &mut self,
        term: &mut Crosswords<L>,
        pixels: f32,
        cell_height: f32,
    ) {
        self.glide = None;
        let rows = pixels / cell_height.max(1.0);
        self.settle(term, self.pos + rows);
    }

    /// Move the view the least it can to put an absolute line on the
    /// screen, and leave it where it is when the line is already there.
    ///
    /// The least it can, because the line a search found is not the only
    /// thing the eye is reading: a hit two rows above the top of the view
    /// should bring those two rows down, not jump the hit to the middle of
    /// a screen the user has to re-read. Absolute lines are
    /// [`crate::grid`]'s, 0 at the oldest line still in scrollback.
    pub fn reveal<L: EventListener>(&mut self, term: &mut Crosswords<L>, line: usize) {
        let history = term.history_size() as i64;
        let glass = self.glass_rows(term) as i64;
        let line = i64::from(rio_grid::rio_line(term, line).0);
        // The glass shows screen lines `top` to `top + glass - 1`, so the
        // tops that show this one run from "on the bottom row" to "on the
        // top row", and the view is already right at any of them.
        let here = i64::from(self.top());
        let there = here
            .clamp(line - glass + 1, line)
            .clamp(-history, hidden(self.glass, term) as i64);
        if there != here {
            self.scroll(term, (here - there) as i32);
        }
    }

    /// A glassful further back, counted from the whole line the view is held
    /// at (a position between two lines rounds up first).
    pub fn page_up<L: EventListener>(&mut self, term: &mut Crosswords<L>) {
        self.glide = None;
        let page = self.glass_rows(term) as f32;
        self.settle(term, self.pos.ceil() + page);
    }

    pub fn page_down<L: EventListener>(&mut self, term: &mut Crosswords<L>) {
        self.glide = None;
        let page = self.glass_rows(term) as f32;
        self.settle(term, self.pos.ceil() - page);
    }

    pub fn to_top<L: EventListener>(&mut self, term: &mut Crosswords<L>) {
        self.glide = None;
        self.settle(term, f32::MAX);
    }

    /// Straight to the live screen, where its alignment puts the viewport,
    /// in one step: what a keystroke does, and it is a jump on purpose, so the
    /// user sees that something changed.
    pub fn to_bottom<L: EventListener>(&mut self, term: &mut Crosswords<L>) {
        self.glide = None;
        self.hidden = hidden(self.glass, term);
        let pos = self.at_align(term, self.anchor_row(term));
        self.settle(term, pos);
    }

    /// The screen row the alignment answers to.
    fn anchor_row<L: EventListener>(&self, term: &Crosswords<L>) -> i32 {
        match self.align {
            Align::Cursor => term.grid.cursor.pos.row.0,
            Align::Bottom => lowest_drawn(term),
            Align::Top => 0,
        }
    }

    /// The position whose viewport shows `row` as the alignment wants it:
    /// the cursor moved the least, the bottom on the last row, the top on
    /// the first. Kept on the live screen.
    fn at_align<L: EventListener>(&self, term: &Crosswords<L>, row: i32) -> f32 {
        let glass = (term.screen_lines() - self.hidden) as i32;
        let top = match self.align {
            Align::Cursor => self.top().clamp(row - glass + 1, row),
            Align::Bottom => row - glass + 1,
            Align::Top => row,
        };
        (self.hidden as i32 - top.clamp(0, self.hidden as i32)) as f32
    }

    /// Move the glide along to `now`. Returns true while it still runs.
    pub fn advance<L: EventListener>(&mut self, term: &mut Crosswords<L>, now: Instant) -> bool {
        let Some(glide) = self.glide else {
            return false;
        };
        let elapsed = now.saturating_duration_since(glide.started);
        let t = (elapsed.as_secs_f32() / WHEEL_GLIDE.as_secs_f32()).min(1.0);
        // Ease out: fast off the mark, settling into the destination, which
        // is where the eye wants to read.
        let eased = 1.0 - (1.0 - t) * (1.0 - t);
        let pos = glide.from + (glide.to - glide.from) * eased;
        if t >= 1.0 {
            self.glide = None;
            self.settle(term, glide.to);
            return false;
        }
        self.settle(term, pos);
        true
    }

    /// Put the position at `pos`, clamped to the history that exists, and
    /// bring rio-vt's whole-line offset to `ceil(pos)`.
    fn settle<L: EventListener>(&mut self, term: &mut Crosswords<L>, pos: f32) {
        self.hidden = hidden(self.glass, term);
        self.pos = clamp(pos, term, self.hidden);
        let want = self.offset() as i32;
        let have = term.grid.display_offset() as i32;
        if want != have {
            term.scroll_display(Scroll::Delta(want - have));
        }
        // The terminal clamps for itself as well; its answer is the one that
        // stands, so a position past what it would hold is pulled back.
        let held = term.grid.display_offset();
        if held != self.offset() {
            self.pos = (held + self.hidden) as f32;
        }
        self.follow = lines_for(self.pos) <= self.hidden;
    }

    /// Re-read the offset the terminal actually holds. Output written while
    /// the view is pinned to the bottom leaves the offset at zero; output
    /// written while it is scrolled up moves it, because the history under
    /// the view grew; a resize can shrink it. Either way the terminal is the
    /// authority: the shift is kept and the position re-derived from the
    /// lines the terminal holds. On a screen taller than a glass of
    /// `glass_rows` rows this is also where the viewport follows the row it
    /// is aligned to.
    pub fn sync<L: EventListener>(&mut self, term: &Crosswords<L>, glass_rows: usize) {
        self.glass = glass_rows;
        let was = std::mem::replace(&mut self.hidden, hidden(self.glass, term));
        if was != self.hidden {
            self.anchor = None;
        }
        let before = lines_for(self.pos).saturating_sub(self.hidden);
        let shift = self.shift();
        let held = term.grid.display_offset();
        if held != before {
            self.pos = if held == 0 {
                self.pos.min(self.hidden as f32)
            } else {
                (held + self.hidden) as f32 - shift
            };
            // History that grew under a scrolled view carried the lines it
            // shows up with it; a glide through them goes along.
            if let Some(glide) = self.glide.as_mut() {
                let carried = held as f32 - before as f32;
                glide.from += carried;
                glide.to = clamp(glide.to + carried, term, self.hidden);
            }
        }
        self.pos = clamp(self.pos, term, self.hidden);
        if held == 0 {
            self.follow = true;
        }
        if held == 0 && self.hidden > 0 {
            let row = self.anchor_row(term);
            if self.anchor != Some(row) {
                self.anchor = Some(row);
                let pos = self.at_align(term, row);
                if pos != self.pos {
                    self.pos = pos;
                    self.glide = None;
                }
            }
        }
    }
}

/// A position no further back than the history rio-vt holds, above the
/// `hidden` rows of the screen.
fn clamp<L: EventListener>(pos: f32, term: &Crosswords<L>, hidden: usize) -> f32 {
    pos.clamp(0.0, (term.history_size() + hidden) as f32)
}

/// The lowest screen row with a character on it, 0 for a blank screen.
fn lowest_drawn<L: EventListener>(term: &Crosswords<L>) -> i32 {
    let grid = RioGrid::new(term);
    let history = grid.history_lines();
    (0..grid.screen_lines())
        .rev()
        .find(|&row| (0..grid.columns()).any(|column| grid.cell(history + row, column) != ' '))
        .unwrap_or(0) as i32
}

/// Screen rows a glass of `glass` rows leaves below it, 0 for no glass size.
fn hidden<L: EventListener>(glass: usize, term: &Crosswords<L>) -> usize {
    if glass == 0 {
        0
    } else {
        term.screen_lines().saturating_sub(glass)
    }
}
