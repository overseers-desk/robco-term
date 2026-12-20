//! The OSD bank's keys and what a choice made on it does.
//!
//! Its state is [`crate::osd`]'s, and its pages are the pager's as they stand
//! with no bank drawn. What is here is what needs the window: raising it,
//! reading its keys ahead of everything else, and the press and store a
//! choice makes, which are the bank's own ([`TerminalSurface::press_slot`],
//! `store`).
//!
//! Fields touched: `osd`, the state; `pager`, which a page key turns; and
//! through the shared lookup, `bindings`, whose rows the OSD bank reads to
//! find the digit chords, the page actions and `fold_bank`.

use std::time::Instant;

use winit::keyboard::{Key, ModifiersState, NamedKey};

use crate::bindings::{Action, Bound};
use crate::osd::OsdBank;

use super::TerminalSurface;

impl TerminalSurface {
    /// Raise the OSD bank on the page of the channel on screen, the
    /// selection on that channel. Nothing is raised while a bank is drawn.
    pub fn raise_osd_bank(&mut self) {
        if self.has_bank() {
            return;
        }
        self.osd = OsdBank::raised(&self.channels);
        self.settle_bank();
    }

    /// The OSD bank's state, for a test or for whoever draws it.
    pub fn osd_bank(&self) -> OsdBank {
        self.osd
    }

    /// A choice landed: a select, a press or a store. With the OSD bank up
    /// it goes to its stay and the next key is the program's.
    pub(super) fn landed(&mut self) {
        self.osd.landed(Instant::now());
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
            Key::Named(NamedKey::Escape) if plain => {
                self.osd = OsdBank::Down;
                self.settle_bank();
            }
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
    }

    /// The OSD bank's page turns, the selection with it, and nothing else
    /// moves until a choice: a page of another bank is only on view.
    fn osd_page(&mut self, direction: i32) {
        self.osd.turn_page(direction, &mut self.pager, &self.channels);
        self.settle_bank();
    }
}
