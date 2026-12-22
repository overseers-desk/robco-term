//! The pointer path, from a window pixel to what the event means.
//!
//! The order is the module doc's, and every step of it is here:
//!
//! 1. the position is measured from the well's left edge and pushed back
//!    through [`term::distortion`], because the click landed on bent glass;
//! 2. the corrected point divides by the cell into an *absolute* grid cell,
//!    which is the coordinate [`term::selection`] works in;
//! 3. [`term::pointer`] says what the event means, because that depends on
//!    terminal state rather than on the window;
//! 4. only then does anything happen -- a selection, a [`crate::mouse`]
//!    report down the wire, a [`crate::clipboard`] paste, or, for the wheel
//!    on the alternate screen, the arrow keys [`crate::input`] encodes.
//!
//! The seam gets first refusal on every press, drag and hover before any of
//! it ([`super::seam`]).
//!
//! Fields touched: `pointer`, where the pointer was last over the grid, and
//! `modifiers`, what was held with it, from which the cell and the link under
//! it are worked out afresh; `gesture` ([`PointerGesture`]), what a gesture
//! leaves for the events after it; and `well` and `settings`, which together
//! are the whole of the click-to-grid transform.

use std::time::{Duration, Instant};

use term::distortion::{self, correct_distortion, DistortionParams};
use term::pointer::{self, on_press, opens_link, PointerAction, PointerContext};
use term::rio_vt::crosswords::grid::Dimensions;
use term::rio_vt::crosswords::pos::Side;
use term::rio_vt::crosswords::Mode;
use term::selection;
use term::TermSize;
use winit::dpi::PhysicalPosition;
use winit::event::{MouseButton, MouseScrollDelta};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::CursorIcon;

use crate::input::{encode_winit_key, KeyAction, Modifiers};
use crate::settings;
use crate::window_host::WindowHostEvent;
use crate::{clipboard, mouse};

use super::keys::modifiers_from;
use super::TerminalSurface;

/// Two clicks inside this window on the same cell are a double click.
/// winit does not expose the platform's own double-click interval, so this
/// is the X11/GTK desktop default an application would otherwise be handed.
const DOUBLE_CLICK_INTERVAL: Duration = Duration::from_millis(400);

/// What a pointer gesture leaves for the events after it. All of it is about
/// the grid on the air at its geometry, so a channel switch, a lost focus and
/// a resize each end it whole ([`TerminalSurface::end_gesture`]).
#[derive(Debug, Default)]
pub(super) struct PointerGesture {
    /// The left button is down and a move extends the selection.
    pub(super) dragging: bool,
    /// The left press that is down was Control-held and became a secondary
    /// click ([`pointer::control_click_is_secondary`]), so the release that
    /// closes it is a secondary release too.
    ///
    /// Held rather than recomputed because the modifiers are read afresh at
    /// the release: a Control let go while the button is still down would
    /// otherwise send a program a right press and a left release.
    pub(super) secondary_press: bool,
    /// Keep the release local even if Shift comes up before the button.
    settings_press: bool,
    /// The button a press over the columns a chassis set aside brought down,
    /// so its release is the chassis's too, wherever it comes up.
    aside_press: Option<MouseButton>,
    /// When and where the last left press landed, with the grid's
    /// `lines_evicted()` its cell is numbered under ([`rebased`]), and how
    /// many presses deep the run is: 1 a click, 2 a double, 3 a triple. A
    /// fourth press on the same cell starts a new run at 1, which is what
    /// every terminal does.
    pub(super) last_click: Option<(Instant, (usize, usize), u64, u8)>,
    /// A left press that landed on a link with the chord held: the cell it
    /// landed on, with the `lines_evicted()` it is numbered under, and the
    /// link, opened if the button comes up on that cell.
    pub(super) link_press: Option<((usize, usize), u64, String)>,
    /// Pixels of wheel travel not yet worth a line, for the trackpads
    /// that report in pixels rather than notches.
    pub(super) wheel_pixels: f64,
}

impl TerminalSurface {
    /// Someone is here. Stamped by every path a hand reaches the glass
    /// through, and it drops the standing effects deadline: a throttled one
    /// can be a fifth of a second out, which is long enough to watch the
    /// picture catch up rather than simply find it running.
    pub(super) fn attended(&mut self) {
        self.last_input = Instant::now();
        self.next_effects_frame = None;
    }

    /// [`settings::distortion_params`] for this window's well, under the
    /// settings the glass is drawn from, so a click is un-bent by the
    /// curvature the picture was bent by.
    pub(super) fn distortion_params(&self, grid: TermSize) -> DistortionParams {
        settings::distortion_params(&self.live_config(), &self.well, grid)
    }

    /// The cell under the pointer, and which half of it the pointer is on.
    ///
    /// The side is what the rio selection model anchors on: it points at the
    /// seam between two cells, so a drag begun on the right half of a
    /// character starts after that character. The Konsole model ignores it.
    fn cell_side_at(&self, position: PhysicalPosition<f64>) -> Option<((usize, usize), Side)> {
        let size = self.on_air_size()?;
        let point = self.grid_point(position, size);
        let (column, side) = size.column_side_at(point.x);
        // The picture is drawn shifted up by the position's fraction of a
        // row, so a point on the glass is that much further down the grid.
        let y = point.y + f64::from(self.shift_physical());
        let row = (y / f64::from(size.cell_height)).floor();
        // The spare row under the last one is on the glass while the picture
        // is shifted, and a point on it is on that line.
        let win = self.selection_window()?;
        let row = row.clamp(0.0, win.lines.saturating_sub(1) as f64) as usize;
        Some(((column, win.top_line + row), side))
    }

    /// The absolute cell under the pointer as the glass shows it now, which
    /// is not the cell it was over when it last moved if the view or the
    /// text has moved since.
    fn pointer_cell(&self) -> Option<(usize, usize)> {
        self.cell_side_at(self.pointer).map(|(cell, _)| cell)
    }

    /// A window pixel in the grid's own space: past the bank column and
    /// through the curvature map, measured from the grid's corner.
    ///
    /// The bank column is subtracted first because every term after it is the
    /// glass's own: the distortion is the curvature of a tube that starts where
    /// the casting ends, and a click 200 px into a window with a 247 px bank is
    /// not on the glass at all.
    fn grid_point(&self, position: PhysicalPosition<f64>, grid: TermSize) -> distortion::Point {
        let x = position.x - f64::from(self.bank_physical());
        let mut point = correct_distortion(x, position.y, &self.distortion_params(grid));
        point.x -= self.aside_shift();
        point
    }

    /// How far right of the well's centre the grid stands, in physical
    /// pixels, for the columns set aside at its left: half their width, as
    /// the frame draws it.
    pub(super) fn aside_shift(&self) -> f64 {
        f64::from(self.well.aside_width() / 2)
    }

    /// A window pixel among the columns set aside: its column, in cells from
    /// their left, fractional and past them on either side, and its row.
    /// `None` where none are set aside or the pixel is off the glass's rows.
    /// The same map the grid is read through, so a point on the bent glass
    /// is the cell drawn under it.
    pub(super) fn aside_point_at(&self, position: PhysicalPosition<f64>) -> Option<(f64, usize)> {
        let aside = f64::from(self.well.aside_width());
        if aside == 0.0 {
            return None;
        }
        let glass = self.well.term_size();
        let size = self.on_air_size().unwrap_or(glass);
        let point = self.grid_point(position, size);
        let (cell_w, cell_h) = (f64::from(size.cell_width), f64::from(size.cell_height));
        // The columns are centred on the glass by their own height, which a
        // grid shorter or taller than the glass does not share.
        let y = point.y + (glass.rows() as f64 - size.rows() as f64) * cell_h / 2.0;
        let row = (y / cell_h).floor();
        (0.0..glass.rows() as f64).contains(&row).then(|| ((point.x + aside) / cell_w, row as usize))
    }

    /// The cell of the columns set aside under a window pixel, as its column
    /// and row among them.
    fn aside_cell_at(&self, position: PhysicalPosition<f64>) -> Option<(usize, usize)> {
        let (col, row) = self.aside_point_at(position)?;
        (0.0..self.well.aside_cols as f64).contains(&col).then_some((col as usize, row))
    }

    /// A press on the columns a chassis set aside is the chassis's: a left
    /// press on a slot's row is that slot pressed, a right press opens the
    /// settings as it does anywhere on the glass, and nothing of either
    /// reaches the program. Answers whether the press was there.
    fn aside_pressed(&mut self, button: MouseButton, position: PhysicalPosition<f64>) -> bool {
        let Some((col, row)) = self.aside_cell_at(position) else {
            return false;
        };
        self.gesture.aside_press = Some(button);
        match button {
            MouseButton::Left => {
                let page = self.pager.page(&self.channels);
                if let Some(slot) = self.chassis.glass_slot_at(&page, col, row) {
                    self.press_slot(slot);
                }
            }
            MouseButton::Right => {
                self.gesture.settings_press = true;
                self.ask_window_host(WindowHostEvent::OpenSettings);
            }
            _ => {}
        }
        true
    }

    /// Whether a window pixel lands outside the grid's rectangle: on the
    /// margin, the bezel, or the bank's casting. The picture slides inside
    /// that rectangle while scrolled, so the test is on the rectangle, not
    /// the row. With no channel on the air there is no grid to be on.
    fn off_grid(&self, position: PhysicalPosition<f64>) -> bool {
        let Some(size) = self.on_air_size() else {
            return true;
        };
        let point = self.grid_point(position, size);
        let (width, height) = size.pixel_size();
        !(0.0..f64::from(width)).contains(&point.x) || !(0.0..f64::from(height)).contains(&point.y)
    }

    /// How far up the picture is drawn from the grid's rectangle, in
    /// physical pixels: the scrollback position's fraction of a row, rounded
    /// to whole raster pixels exactly as the renderer rounds it, so a point
    /// on the glass maps to the cell drawn under it.
    pub(super) fn shift_physical(&self) -> i32 {
        let scale = self
            .glass
            .as_ref()
            .map_or(1, |glass| glass.resolved.integer_scale)
            .max(1) as f32;
        let cell_h = f32::from(self.well.term_size().cell_height) / scale;
        let shift = self.channels.current().map_or(0.0, |row| row.scroll.shift());
        (shift * cell_h).round() as i32 * scale as i32
    }

    /// The grid's eviction count, which the absolute lines it is asked in
    /// are numbered under ([`rebased`]).
    fn lines_evicted(&self) -> u64 {
        self.channels.session().map_or(0, |s| s.term().lines_evicted())
    }

    /// The window the glass shows of the grid on the air, as the scroll
    /// position answers it, the spare row counted while it shows.
    pub(super) fn selection_window(&self) -> Option<selection::Window> {
        let on_air = self.channels.current()?;
        Some(on_air.scroll.window(on_air.session.term()))
    }

    pub(super) fn mode_contains(&self, mode: Mode) -> bool {
        self.channels
            .session()
            .is_some_and(|s| s.term().mode().contains(mode))
    }

    /// Whether the program below asked for the pointer.
    ///
    /// Public because it is also what the pointer *shape* is set from: an
    /// I-beam shows exactly while the program is not listening, which is
    /// the renderer's to apply.
    pub fn terminal_uses_mouse(&self) -> bool {
        self.channels
            .session()
            .is_some_and(|s| s.term().mode().intersects(Mode::MOUSE_MODE))
    }

    fn pointer_context(&self) -> PointerContext {
        PointerContext {
            terminal_uses_mouse: self.terminal_uses_mouse(),
        }
    }

    /// The link under `cell` as the glass shows it now, or `None` off any.
    fn link_under(&mut self, cell: (usize, usize)) -> Option<(selection::MarkedRange, String)> {
        let win = self.selection_window()?;
        let session = self.channels.session()?;
        term::links::link_at(&mut self.links, session.term(), win, cell)
    }

    /// What the pointer is over, read afresh: a link while the chord that
    /// opens one is held and the pointer is in the window, nothing otherwise.
    /// Asked whenever the pointer, the chord, or the text under the pointer
    /// moves, so the underline stays on the text the pointer is over.
    pub(super) fn refresh_hover(&mut self) {
        let hover = match self.pointer_cell() {
            Some(cell) if opens_link(self.modifiers) && self.pointer_present => {
                self.link_under(cell)
            }
            _ => None,
        };
        self.set_hover(hover);
    }

    /// The link under the pointer changed. The renderer's underline moves
    /// with the next frame, asked for here since a motion asks for none of
    /// its own, and the pointer's shape changes now.
    pub(super) fn set_hover(&mut self, hover: Option<(selection::MarkedRange, String)>) {
        if hover == self.hover {
            return;
        }
        self.hover = hover;
        self.set_pointer_shape();
        if let Some(window) = self.window.as_ref() {
            window.request_redraw();
        }
    }

    /// The one writer of the pointer's shape, in claim order: the seam's
    /// resize arrows, the hand over a link, the platform's default. The
    /// window is told only when the shape changes.
    pub(super) fn set_pointer_shape(&mut self) {
        let shape = if self.seam_cursor {
            CursorIcon::EwResize
        } else if self.hover.is_some() {
            CursorIcon::Pointer
        } else {
            CursorIcon::Default
        };
        if shape == self.pointer_shape {
            return;
        }
        self.pointer_shape = shape;
        if let Some(window) = self.window.as_ref() {
            window.set_cursor(shape);
        }
    }

    /// The gesture in hand ends where it stands, with no release to follow:
    /// a drag marks nothing more, a press opens no link, the next press
    /// starts a run of clicks of its own.
    pub(super) fn end_gesture(&mut self) {
        if self.gesture.dragging {
            log::debug!("the drag ends unreleased");
        }
        self.gesture = PointerGesture::default();
    }

    /// The pointer left the window: nothing is under it, and a modifier
    /// pressed over another window raises no underline here.
    pub(super) fn on_cursor_left(&mut self) {
        self.pointer_present = false;
        self.pointer_at = None;
        self.strip_hovered(None);
        self.set_hover(None);
    }

    /// Report a button or wheel event to the program, in whichever of the
    /// two wire formats it asked for. Nothing is reported while the OSD bank
    /// is up, which holds the pointer back from the program as it holds the
    /// keys.
    fn report_mouse(
        &mut self,
        button: mouse::MouseButton,
        cell: (usize, usize),
        modifiers: Modifiers,
        pressed: bool,
    ) {
        if self.chassis.takes_keys() {
            return;
        }
        let column = cell.0.min(u16::MAX as usize) as u16;
        let on_air = self.channels.current();
        let row = on_air.map_or(0, |r| r.scroll.program_row(r.session.term(), cell.1));
        let row = row.min(u16::MAX as usize) as u16;
        let bytes = if self.mode_contains(Mode::SGR_MOUSE) {
            mouse::encode_sgr(button, column, row, modifiers, pressed)
        } else {
            // X10 has no per-button release code: every release is a 3.
            let button = if pressed {
                button
            } else {
                mouse::MouseButton::Release
            };
            mouse::encode_x10(button, column, row, modifiers)
        };
        self.write(&bytes);
    }

    /// What a gesture marked, at debug level: the range, how many characters
    /// it copied (never which), and the column counts the range is reckoned
    /// in, which ought to be one number.
    fn log_marked(&self, gesture: &str, cell: (usize, usize), text: &Option<String>) {
        if !log::log_enabled!(log::Level::Debug) {
            return;
        }
        let Some(session) = self.channels.session() else {
            return;
        };
        log::debug!(
            "{gesture} at {cell:?}: {:?}, {} characters; columns: window {}, grid {}, selection {}",
            self.selection.range(session.term()),
            text.as_ref().map_or(0, |t| t.chars().count()),
            self.selection_window().map_or(0, |win| win.columns),
            session.term().grid.columns(),
            self.selection.columns(),
        );
    }

    pub(super) fn on_mouse_pressed(
        &mut self,
        button: MouseButton,
        position: PhysicalPosition<f64>,
        modifiers: ModifiersState,
    ) {
        self.attended();
        // A press the chassis took whose release never came is forgotten
        // here, so it claims no later release.
        self.gesture.aside_press = None;
        // macOS's secondary click, before anything downstream reads the
        // button: Control with the left button is a right press for the whole
        // window, the seam and the bank's strips included, exactly as the
        // right button itself is. Everywhere else this is the button that
        // arrived.
        let mods = modifiers_from(modifiers);
        let button = if button == MouseButton::Left && pointer::control_click_is_secondary(mods) {
            self.gesture.secondary_press = true;
            MouseButton::Right
        } else {
            button
        };

        // The seam first: a press it took is the chassis's and must not also
        // mark the screen (`chassis::chassis`'s wiring sketch). The bank's own
        // windows come next, for the same reason and in the same order: the
        // grab strip lies over the bank's right edge, so the seam is the
        // narrower claim and gets first refusal. The pager's keys at the
        // bank's foot are the third claim and the last before the grid: they
        // stand below the rows, so where a chassis rides its rail up into the
        // air above its own item, the row that owns that air keeps it.
        if self.seam_pressed(button, position)
            || self.strip_pressed(button, position)
            || self.pager_pressed(button, position)
            || self.aside_pressed(button, position)
        {
            log::debug!("{button:?} press at {position:?} taken by the chassis");
            return;
        }
        // The last claim before the grid: a left press on the chassis
        // anywhere else -- the margin, the bezel, the bank's casting -- is
        // the handle the window is picked up by. The window manager takes
        // the gesture from here, and may keep the release.
        if button == MouseButton::Left && self.off_grid(position) {
            log::debug!("{button:?} press at {position:?} off the grid; the window is dragged");
            if let Some(Err(e)) = self.window.as_ref().map(|window| window.drag_window()) {
                log::debug!("could not drag the window: {e}");
            }
            return;
        }
        let Some(button) = pointer_button(button) else {
            return;
        };
        let Some((cell, side)) = self.cell_side_at(position) else {
            return;
        };
        self.pointer = position;
        self.pointer_present = true;
        self.modifiers = mods;

        // The link under the press, asked only when the chord that opens
        // one is held: a plain press marks, whatever it lands on.
        let link = if opens_link(mods) {
            self.link_under(cell)
        } else {
            None
        };
        let action = on_press(self.pointer_context(), button, mods, link.is_some());
        // The OSD bank holds the glass's own presses as it holds the keys,
        // letting through only the right press that opens the settings.
        if self.chassis.takes_keys() && action != PointerAction::OpenSettings {
            return;
        }
        log::debug!("{button:?} press at {position:?}, cell {cell:?} {side:?}: {action:?}");
        match action {
            PointerAction::Mark | PointerAction::MarkAndActivateHotSpot => {
                self.retarget_selection(self.selection_kind());
                let now = Instant::now();
                let evicted = self.lines_evicted();
                let count = match self.gesture.last_click {
                    Some((at, at_cell, then, count))
                        if rebased(at_cell, then, evicted) == Some(cell)
                            && count < 3
                            && now.duration_since(at) < DOUBLE_CLICK_INTERVAL =>
                    {
                        count + 1
                    }
                    _ => 1,
                };
                match count {
                    // The word under the pointer, and word mode stays on
                    // so a drag afterwards extends by whole words.
                    2 => {
                        let text = self.select_word_at(cell, side);
                        self.log_marked("double click", cell, &text);
                        self.copy_on_select(text);
                    }
                    // The whole logical line, wrapping and all.
                    3 => {
                        let text = self.select_line_at(cell, side);
                        self.log_marked("triple click", cell, &text);
                        self.copy_on_select(text);
                    }
                    _ => self.begin_selection(cell, side, mods),
                }
                self.gesture.dragging = true;
                self.gesture.last_click = Some((now, cell, evicted, count));
                // A link opens when the button comes up on the cell it went
                // down on: a press that travels is a drag, and selects the
                // link's text instead of following it. The first press of a
                // run is the one that opens; the double and the triple that
                // may follow it select the word and the line.
                self.gesture.link_press =
                    link.filter(|_| count == 1).map(|(_, url)| (cell, evicted, url));
            }
            PointerAction::ReportToProgram => {
                self.report_mouse(report_button(button), cell, mods, true)
            }
            PointerAction::PastePrimary { bracketed } => {
                self.paste_from(clipboard::Target::Primary, bracketed)
            }
            PointerAction::OpenSettings => {
                self.gesture.settings_press = true;
                self.ask_window_host(WindowHostEvent::OpenSettings);
            }
        }
    }

    pub(super) fn on_mouse_released(
        &mut self,
        button: MouseButton,
        position: PhysicalPosition<f64>,
        modifiers: ModifiersState,
    ) {
        // The other half of the press's substitution, and the reason it is
        // remembered rather than recomputed: the press went out as a right
        // one, so this release does too, whether or not Control is still
        // down.
        let button = if button == MouseButton::Left && std::mem::take(&mut self.gesture.secondary_press) {
            MouseButton::Right
        } else {
            button
        };

        // A press the chassis took over its columns on the glass comes up
        // as the chassis's, wherever the pointer has gone since.
        if self.gesture.aside_press.take_if(|pressed| *pressed == button).is_some() {
            self.gesture.settings_press = false;
            return;
        }
        if button == MouseButton::Right && std::mem::take(&mut self.gesture.settings_press) {
            return;
        }
        if self.seam_press && button == MouseButton::Left {
            self.seam_released();
            return;
        }
        if button == MouseButton::Left && self.strip_released() {
            return;
        }
        // A release on the chassis is the chassis's, as the press was: it
        // ends no mark and reaches no program. A drag that began on the
        // glass is the exception, and ends at the edge it ran off.
        if button == MouseButton::Left && !self.gesture.dragging && self.off_grid(position) {
            return;
        }
        let Some(button) = pointer_button(button) else {
            return;
        };
        let mods = modifiers_from(modifiers);
        let Some((cell, side)) = self.cell_side_at(position) else {
            return;
        };
        self.pointer = position;
        self.modifiers = mods;

        // Before the drag's own release below, which returns: the press
        // that put a link here also set `dragging`.
        if button == pointer::Button::Left {
            if let Some((pressed_at, then, url)) = self.gesture.link_press.take() {
                // Output may have rewritten the cell while the button was
                // down; only the link it still shows is opened.
                let still_there = self.link_under(cell).is_some_and(|(_, now)| now == url);
                let pressed_at = rebased(pressed_at, then, self.lines_evicted());
                if pressed_at == Some(cell) && still_there {
                    if let Err(why) = self.opener.open(&url) {
                        self.notice.raise(why, Instant::now());
                    }
                }
            }
        }

        if button == pointer::Button::Left && self.gesture.dragging {
            self.gesture.dragging = false;
            // The selection goes to the primary selection here, not on a
            // keystroke: it is what a middle click pastes the moment the
            // button comes up.
            let text = self.end_selection(side);
            self.log_marked("release", cell, &text);
            self.copy_on_select(text);
            return;
        }
        if self.terminal_uses_mouse() && !mods.shift {
            self.report_mouse(report_button(button), cell, mods, false);
        }
    }

    pub(super) fn on_cursor_moved(
        &mut self,
        position: PhysicalPosition<f64>,
        modifiers: ModifiersState,
    ) {
        let mods = modifiers_from(modifiers);
        self.modifiers = mods;
        self.pointer_at = Some(position);
        // A window of the bank held down takes every motion until it comes up.
        if self.strip_dragged(position) {
            return;
        }
        // Every motion goes to the seam, drag or no drag: it tracks the pointer
        // for the cursor's shape and moves nothing until it is held.
        if self.seam_moved(position) {
            return;
        }
        // A bank window under the pointer rolls its title.
        self.strip_hovered(Some(position).filter(|&p| self.off_grid(p)));
        // Over the chassis nothing is under the pointer: no link to
        // underline, no cell to report. A drag begun on the glass still
        // follows the pointer out, to the edge.
        if !self.gesture.dragging && self.off_grid(position) {
            self.pointer_present = false;
            self.set_hover(None);
            return;
        }
        let Some((cell, side)) = self.cell_side_at(position) else {
            return;
        };
        // Every pointer path is expressed in cells, so a move within one
        // cell of the glass has nothing to say, including to a program
        // tracking motion, which is addressed in cells too.
        let from = self.pointer_cell();
        self.pointer = position;
        if self.pointer_present && from == Some(cell) {
            return;
        }
        self.pointer_present = true;
        self.refresh_hover();

        if self.gesture.dragging {
            log::trace!("drag to {cell:?} {side:?}");
            self.drag_selection_to(cell, side);
            return;
        }
        if !mods.shift && self.mode_contains(Mode::MOUSE_MOTION) {
            self.report_mouse(mouse::MouseButton::Release, cell, mods, true);
        }
    }

    /// Whole notches from a wheel event: a trackpad's pixels are banked
    /// here until they add up to a line, because a program hears notches
    /// while the view itself takes pixels as they come.
    fn wheel_notches(&mut self, delta: MouseScrollDelta, cell_height: f64) -> i32 {
        match delta {
            MouseScrollDelta::LineDelta(_, lines) => f64::from(lines),
            MouseScrollDelta::PixelDelta(pixels) => {
                self.gesture.wheel_pixels += pixels.y;
                let lines = (self.gesture.wheel_pixels / cell_height).trunc();
                self.gesture.wheel_pixels -= lines * cell_height;
                lines
            }
        }
        .trunc() as i32
    }

    pub(super) fn on_mouse_wheel(&mut self, delta: MouseScrollDelta, modifiers: ModifiersState) {
        self.attended();
        // Over the columns a chassis set aside the program hears of no wheel,
        // and the view stays. Asked of the layout as it stands, which a fold
        // may have moved under a pointer at rest.
        if self.pointer_at.is_some_and(|at| self.aside_cell_at(at).is_some()) {
            return;
        }
        let mods = modifiers_from(modifiers);
        self.modifiers = mods;
        let cell_height = f64::from(self.well.term_size().cell_height).max(1.0);

        // Shift is the user's override: it scrolls the view even while a
        // program is tracking the mouse.
        if self.terminal_uses_mouse() && !mods.shift {
            let notches = self.wheel_notches(delta, cell_height);
            if notches == 0 {
                return;
            }
            let button = if notches > 0 {
                mouse::MouseButton::WheelUp
            } else {
                mouse::MouseButton::WheelDown
            };
            let Some(cell) = self.pointer_cell() else {
                return;
            };
            for _ in 0..notches.abs() {
                self.report_mouse(button, cell, mods, true);
            }
            return;
        }

        // The alternate screen has no history behind it, so there the wheel
        // is the arrow keys, and a pager moves under the same gesture that
        // moves the view on the primary screen. The keytab answers what an
        // arrow is, so a program that asked for application cursor keys gets
        // those; `WHEEL_LINES` is the distance the view itself would travel,
        // so one notch covers the same ground on either screen.
        if !mods.shift && self.mode_contains(Mode::ALT_SCREEN | Mode::ALTERNATE_SCROLL) {
            let notches = self.wheel_notches(delta, cell_height);
            // The arrows are keys, which the OSD bank holds while it is up.
            if notches == 0 || self.chassis.takes_keys() {
                return;
            }
            let arrow = if notches > 0 {
                NamedKey::ArrowUp
            } else {
                NamedKey::ArrowDown
            };
            let modes = self.keyboard_modes();
            let Some(KeyAction::Bytes(arrow)) =
                encode_winit_key(&Key::Named(arrow), Modifiers::NONE, modes)
            else {
                return;
            };
            let lines = notches.abs() * term::viewport::WHEEL_LINES;
            let mut out = Vec::with_capacity(arrow.len() * lines as usize);
            for _ in 0..lines {
                out.extend_from_slice(&arrow);
            }
            self.write(&out);
            return;
        }

        // Positive is up and into history, the sign `ScrollPosition` takes.
        // A notch sets the view gliding; a trackpad's pixels move it under
        // the fingers (`term::viewport`).
        let Some(row) = self.channels.current_mut() else {
            return;
        };
        let (scroll, term) = (&mut row.scroll, row.session.term_mut());
        match delta {
            MouseScrollDelta::LineDelta(_, lines) => {
                let notches = lines.trunc() as i32;
                if notches != 0 {
                    scroll.scroll_wheel(term, notches, Instant::now());
                }
            }
            MouseScrollDelta::PixelDelta(pixels) => {
                scroll.scroll_pixels(term, pixels.y as f32, cell_height as f32);
            }
        }
        // The view moved under the pointer, or set off gliding, which asks
        // again on every tick until it arrives.
        self.refresh_hover();
    }

    pub(super) fn on_focus_changed(&mut self, focused: bool) {
        self.focused = focused;
        if focused {
            // Back at the glass: the throttled deadline standing from a
            // moment ago would otherwise hold the picture for a fifth of a
            // second after the window is live again.
            self.attended();
        }
        if !focused {
            // A window that loses focus never sees the button come up, so a
            // drag left running would resume on the next move, a secondary
            // press would turn the next window's first ordinary press into a
            // right release, and the link a press landed on would open on a
            // release that goes to another window. The seam's release also
            // writes what its drag landed, which is why it is the same call
            // the button makes and not a flag cleared here.
            self.end_gesture();
            self.seam_released();
            // A bank strip held down as focus goes drops nowhere.
            self.drop_strip();
            // The underline goes too: the chord that raised it is being
            // held over another window now.
            self.set_hover(None);
            // A window that goes away under a half-typed chord commits it
            // rather than holding the digits for whenever it comes back.
            self.chord_modifier = false;
            self.commit_chord();
        }
        if self.mode_contains(Mode::FOCUS_IN_OUT) {
            let bytes: &[u8] = if focused { b"\x1b[I" } else { b"\x1b[O" };
            self.write(bytes);
        }
    }
}

/// `cell`, numbered when the grid had evicted `then` lines, in the numbering
/// it holds now that it has evicted `now`: the same text, one line earlier
/// for every line evicted since, and `None` once its line has left the ring.
fn rebased(cell: (usize, usize), then: u64, now: u64) -> Option<(usize, usize)> {
    let lines = usize::try_from(now.saturating_sub(then)).ok()?;
    Some((cell.0, cell.1.checked_sub(lines)?))
}

/// Which of the three buttons the routing table knows about this is.
/// Back and forward are not bound to anything.
fn pointer_button(button: MouseButton) -> Option<pointer::Button> {
    match button {
        MouseButton::Left => Some(pointer::Button::Left),
        MouseButton::Middle => Some(pointer::Button::Middle),
        MouseButton::Right => Some(pointer::Button::Right),
        _ => None,
    }
}

fn report_button(button: pointer::Button) -> mouse::MouseButton {
    match button {
        pointer::Button::Left => mouse::MouseButton::Left,
        pointer::Button::Middle => mouse::MouseButton::Middle,
        pointer::Button::Right => mouse::MouseButton::Right,
    }
}
