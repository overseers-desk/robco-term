//! The OSD bank's keys and what a choice made on it does.
//!
//! Its state and its column are [`crate::osd`]'s, and its pages are the
//! pager's as they stand with no bank drawn. What is here is what needs the
//! window: raising it, reading its keys ahead of everything else, the press
//! and store a choice makes, which are the bank's own
//! ([`TerminalSurface::press_slot`], `store`), and where its column stands
//! on the glass.
//!
//! Fields touched: `osd`, the state; `pager`, which a page key turns;
//! `output_pending`, set by each change so a frame shows it; and through the
//! shared lookup, `bindings`, whose rows the OSD bank reads to find the digit
//! chords, the page actions and `fold_bank`.

use std::time::Instant;

use winit::keyboard::{Key, ModifiersState, NamedKey};

use term::distortion;

use crate::bindings::{Action, Bound};
use crate::osd::{Column, OsdBank};
use crate::overlay::{NOTICE_FADE, NOTICE_HOLD};

use super::TerminalSurface;

impl TerminalSurface {
    /// Raise the OSD bank on the page of the channel on screen, the
    /// selection on that channel. Nothing is raised while the chassis is
    /// turned on, its bank standing or folded.
    pub fn raise_osd_bank(&mut self) {
        if self.chassis_turned_on() {
            return;
        }
        self.osd = OsdBank::raised(&self.channels);
        self.settle_bank();
        self.output_pending = true;
    }

    /// Take the OSD bank down at once, whatever it was showing.
    pub(super) fn lower_osd_bank(&mut self) {
        self.osd = OsdBank::Down;
        self.settle_bank();
        self.output_pending = true;
    }

    /// Whether the settings have the chassis on, its bank standing or
    /// folded. A surface with no chassis has none to turn on.
    pub(super) fn chassis_turned_on(&self) -> bool {
        self.chassis.is_some()
            && match self.settings.as_ref() {
                Some(handle) => handle.with(|cfg| cfg.chassis.shown),
                None => self.base.chassis.shown,
            }
    }

    /// The OSD bank's picture at `now` and how strongly it is drawn, `None`
    /// while it is off the glass. It is built afresh from the pager's page
    /// on each call, as the drawn bank's strips are ([`Self::bank_strips`]),
    /// so a frame shows the model as that frame finds it.
    pub fn osd_column(&self, now: Instant) -> Option<(Column, f32)> {
        if !self.osd.shown_at(now) {
            return None;
        }
        let title_cells = match self.settings.as_ref() {
            Some(handle) => handle.with(|cfg| cfg.general.led_characters),
            None => self.base.general.led_characters,
        };
        let page = self.pager.page(&self.channels);
        let column = crate::osd::column(&page, self.osd.selection(), title_cells.max(0) as usize);
        Some((column, self.osd.opacity_at(now)))
    }

    /// Where the OSD bank's plate stands in the window, its top-left in
    /// physical pixels. It is centred down the well. Its left edge is the
    /// grid's left edge where that stands furthest in over the plate's rows,
    /// mapped onto the glass by `distortion::forward_distort` as the input
    /// method's caret is ([`Self::ime_cursor_area`]), so the frame and the
    /// curvature of the screen in use place it.
    pub(super) fn osd_origin(&self, column: &Column) -> (i32, i32) {
        let size = self.on_air_size().unwrap_or_else(|| self.well.term_size());
        let params = self.distortion_params(size);
        let cell_h = f64::from(size.cell_height);
        let plate_h = column.rows() as f64 * cell_h;
        let grid_h = size.rows() as f64 * cell_h;
        let top = (grid_h - plate_h) / 2.0;
        let left = (0..=column.rows())
            .map(|row| distortion::forward_distort(0.0, top + row as f64 * cell_h, &params).x)
            .fold(0.0, f64::max);
        let well_top = (f64::from(self.well.height) - plate_h) / 2.0;
        (
            self.bank_physical() as i32 + left.ceil() as i32,
            well_top.max(0.0).round() as i32,
        )
    }

    /// The OSD bank's state, for a test or for whoever draws it.
    pub fn osd_bank(&self) -> OsdBank {
        self.osd
    }

    /// A choice landed: a select, a press or a store. With the OSD bank up
    /// it goes to its stay and the next key is the program's.
    pub(super) fn landed(&mut self) {
        if self.osd.is_up() {
            self.osd.landed(Instant::now());
            self.output_pending = true;
        }
    }

    /// The stay's own clock, which nothing else wakes for: through the fade
    /// a frame is owed at each turn, and once it is over the OSD bank is down
    /// and one more takes it off the glass. Answers when to wake next while
    /// it stays.
    pub(super) fn osd_stay(&mut self, now: Instant) -> Option<Instant> {
        let OsdBank::Staying { since } = self.osd else {
            return None;
        };
        if now < since + NOTICE_HOLD {
            return Some(since + NOTICE_HOLD);
        }
        self.output_pending = true;
        if self.osd.shown_at(now) {
            return Some(since + NOTICE_HOLD + NOTICE_FADE);
        }
        self.osd = OsdBank::Down;
        None
    }

    /// The OSD bank's keyboard, while it is up: every key is its own, and
    /// none reaches the program. Answers whether it took the key, which is
    /// whether it is up.
    ///
    /// Its own keys come first: the arrows, `PageUp` and `PageDown` alone,
    /// `Enter`, `Shift+Enter` and `Esc`. Then a bound row: the digit chords
    /// and `fold_bank` run as they would with it down, and the two page
    /// actions turn its page. Every other row, `pass` and an escape
    /// included, is swallowed with the unbound keys.
    pub(super) fn osd_key(&mut self, chord_key: &Key, logical: &Key, modifiers: ModifiersState) -> bool {
        if !self.osd.is_up() {
            return false;
        }
        // The view stands on the selection before any key reads it: a press
        // lands on the bank on view, and a store on the selection's bank.
        self.settle_bank();
        let Some((bank, slot)) = self.osd.selection() else {
            return false;
        };
        let plain = modifiers.is_empty();
        match logical {
            Key::Named(NamedKey::ArrowUp) if plain => self.osd_row(-1),
            Key::Named(NamedKey::ArrowDown) if plain => self.osd_row(1),
            Key::Named(NamedKey::PageUp) if plain => self.osd_page(-1),
            Key::Named(NamedKey::PageDown) if plain => self.osd_page(1),
            Key::Named(NamedKey::Enter) if plain => self.press_slot(slot),
            Key::Named(NamedKey::Enter) if modifiers == ModifiersState::SHIFT => {
                self.store(bank, slot);
                self.channel_changed();
            }
            Key::Named(NamedKey::Escape) if plain => self.lower_osd_bank(),
            _ => match self.binding(chord_key, logical, modifiers) {
                Some((key, Bound::Action(
                    action @ (Action::SelectChannel | Action::StoreChannel | Action::FoldBank),
                ))) => {
                    self.run_action(action, key);
                }
                Some((_, Bound::Action(Action::PageBankUp))) => self.osd_page(-1),
                Some((_, Bound::Action(Action::PageBankDown))) => self.osd_page(1),
                _ => {}
            },
        }
        true
    }

    /// The selection moves `rows` rows, and the view follows it.
    fn osd_row(&mut self, rows: i32) {
        self.osd.step_row(rows, &self.pager, &self.channels);
        self.settle_bank();
        self.output_pending = true;
    }

    /// The OSD bank's page turns, the selection with it, and nothing else
    /// moves until a choice: a page of another bank is only on view.
    fn osd_page(&mut self, direction: i32) {
        self.osd.turn_page(direction, &mut self.pager, &self.channels);
        self.settle_bank();
        self.output_pending = true;
    }
}
