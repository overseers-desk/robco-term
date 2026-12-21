//! The OSD bank's keys and what a choice made on it does.
//!
//! Its state and its picture are [`crate::osd`]'s, and its pages are the
//! pager's as they stand with no bank drawn. What is here is what needs the
//! window: raising it, reading its keys ahead of everything else, the press
//! and store a choice makes, which are the bank's own
//! ([`TerminalSurface::press_slot`], `store`), and the glass and the cell
//! its picture is laid out on.
//!
//! Fields touched: `osd`, the state; `osd_cell`, its type's cell; `pager`,
//! which a page key turns;
//! `output_pending`, set by each change so a frame shows it; and through the
//! shared lookup, `bindings`, whose rows the OSD bank reads to find the digit
//! chords, the page actions and `fold_bank`.

use std::time::Instant;

use winit::keyboard::{Key, ModifiersState, NamedKey};

use term::{CellMetrics, FontContext, GlyphAtlas};

use crate::bindings::{Action, Bound};
use crate::osd::{multisync, Glass, OsdBank, Picture};
use crate::overlay::{NOTICE_FADE, NOTICE_HOLD};

use super::TerminalSurface;

/// The OSD bank's own type in one window: the atlas its column is struck
/// from, in its face ([`crate::osd::face`]), and the context that strikes
/// it. The terminal's atlas holds one drawing per character in the screen's
/// face, so the column keeps its own. Built the first time the OSD bank is
/// drawn in the window, built again when its face changes, and kept with
/// its glass after.
pub(super) struct OsdType {
    face: &'static term::FontEntry,
    font: FontContext,
    pub(super) atlas: GlyphAtlas,
}

impl OsdType {
    /// The OSD bank's type in `slot`, in `face` and holding every one of
    /// `chars`: built if the window has none in that face yet, and given
    /// each character it does not hold. `cell` is the cell the picture was
    /// laid out in ([`crate::osd::cell`]), which is the atlas's own.
    pub(super) fn ready<'a>(
        slot: &'a mut Option<OsdType>,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        face: &'static term::FontEntry,
        cell: CellMetrics,
        chars: &[char],
    ) -> Option<&'a OsdType> {
        if slot.as_ref().is_none_or(|held| held.face.name != face.name) {
            let request = crate::osd::type_request();
            let (_, font, atlas) = term::build_font(device, queue, face, &request);
            log::info!(
                "OSD bank type: {} in a {}x{} atlas",
                face.name,
                atlas.width,
                atlas.height
            );
            *slot = Some(OsdType { face, font, atlas });
        }
        let held = slot.as_mut()?;
        debug_assert_eq!(held.atlas.cell, cell, "a picture laid out in another cell than its atlas's");
        for &c in chars {
            held.atlas.glyph_for(device, queue, &mut held.font, c, false);
        }
        slot.as_ref()
    }
}

impl TerminalSurface {
    /// Raise the OSD bank on the page of the channel on screen, the
    /// selection on that channel. Nothing is raised while a chassis is
    /// drawn, its bank standing or folded, nor on a surface that stands in
    /// no chassis the settings name (a headless one never given one).
    pub fn raise_osd_bank(&mut self) {
        if !self.mounted || self.chassis_turned_on() {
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

    /// Whether a chassis is drawn around the tube, its bank standing or
    /// folded. The window holds one exactly while the settings name a drawn
    /// chassis ([`TerminalSurface::set_chassis`] says when that is not so).
    pub(super) fn chassis_turned_on(&self) -> bool {
        self.chassis.is_some()
    }

    /// The face the OSD bank is lettered in, as the settings say now.
    pub(super) fn osd_face(&self) -> &'static term::FontEntry {
        match self.settings.as_ref() {
            Some(handle) => handle.with(crate::osd::face),
            None => crate::osd::face(&self.base),
        }
    }

    /// The cell of the OSD bank's face ([`crate::osd::cell`]), measured
    /// once for each face it is lettered in.
    pub(super) fn osd_cell(&mut self) -> CellMetrics {
        let face = self.osd_face();
        match self.osd_cell {
            Some((name, cell)) if name == face.name => cell,
            _ => {
                let cell = crate::osd::cell(face);
                self.osd_cell = Some((face.name, cell));
                cell
            }
        }
    }

    /// The glass as the OSD places things on it: the well beside the drawn
    /// bank, and the grid on the air as the curvature in use shows it.
    pub(super) fn osd_glass(&self) -> Glass {
        let size = self.on_air_size().unwrap_or_else(|| self.well.term_size());
        Glass {
            left: f64::from(self.bank_physical()),
            params: self.distortion_params(size),
            scale_factor: self.well.scale_factor(),
        }
    }

    /// The OSD bank's picture at `now` in cells `cell`, or `None` while it
    /// is off the glass. It is built afresh from the pager's page on each
    /// call, as the drawn bank's strips are ([`Self::bank_strips`]), so a
    /// frame shows the model as that frame finds it.
    pub(super) fn osd_picture(&self, now: Instant, cell: CellMetrics) -> Option<Picture> {
        if !self.osd.shown_at(now) {
            return None;
        }
        let title_cells = match self.settings.as_ref() {
            Some(handle) => handle.with(|cfg| cfg.general.led_characters),
            None => self.base.general.led_characters,
        };
        let page = self.pager.page(&self.channels);
        let column = multisync::column(&page, self.osd.selection(), title_cells.max(0) as usize);
        Some(multisync::column_picture(
            &column,
            &self.osd_glass(),
            cell,
            crate::osd::type_scale(self.well.scale_factor()),
            self.osd.opacity_at(now),
            self.osd.rest_opacity_at(now),
        ))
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

    /// The stay's own clock, which nothing else wakes for: through each
    /// fade, the rest of the column's at once and the chosen row's after
    /// its hold, a frame is owed each time it is asked, and once a fade is
    /// over one more frame draws it gone; after the second the OSD bank is
    /// down. Answers when to wake next while it stays.
    pub(super) fn osd_stay(&mut self, now: Instant) -> Option<Instant> {
        let OsdBank::Staying { since, rest_shown } = self.osd else {
            return None;
        };
        if rest_shown {
            self.output_pending = true;
            if now < since + NOTICE_FADE {
                return Some(since + NOTICE_FADE);
            }
            self.osd = OsdBank::Staying { since, rest_shown: false };
        }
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
