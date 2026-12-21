//! The OSD bank's keys and what a choice made on it does.
//!
//! Its state and its picture are [`crate::osd`]'s, and its pages are the
//! pager's as they stand with no bank drawn. What is here is what needs the
//! window: raising it, reading its keys ahead of everything else, the press
//! and store a choice makes, which are the bank's own
//! ([`TerminalSurface::press_slot`], `store`), and the glass and the cell
//! its picture is laid out on.
//!
//! Fields touched: `osd`, the OSD; `osd_cell`, its type's cell; `pager`,
//! which a page key turns; `chord`, which a bare digit feeds and whose
//! waiting digits the picture shows;
//! `output_pending`, set by each change so a frame shows it; and through the
//! shared lookup, `bindings`, whose rows the OSD bank reads to find the digit
//! chords, the page actions and `fold_bank`.

use std::time::Instant;

use winit::keyboard::{Key, ModifiersState, NamedKey};

use term::{CellMetrics, FontContext, GlyphAtlas};

use crate::bindings::{Action, Bound};
use crate::osd::{FrameCtx, Glass, OnAir, OsdState, Picture};

use super::{TerminalSurface, EFFECTS_BASE_FRAME};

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
        self.osd.raise(Instant::now(), OnAir::of(&self.channels));
        self.settle_bank();
        self.output_pending = true;
    }

    /// Take the OSD bank down at once, whatever it was showing.
    pub(super) fn lower_osd_bank(&mut self) {
        self.osd.lower(Instant::now());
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

    /// The OSD's picture at `now` in cells `cell`, or `None` for nothing
    /// on the glass. It is built afresh from the pager's page on each call,
    /// as the drawn bank's strips are ([`Self::bank_strips`]), so a frame
    /// shows the model as that frame finds it.
    pub(super) fn osd_picture(&self, now: Instant, cell: CellMetrics) -> Option<Picture> {
        let title_cells = match self.settings.as_ref() {
            Some(handle) => handle.with(|cfg| cfg.general.led_characters),
            None => self.base.general.led_characters,
        };
        let page = self.pager.page(&self.channels);
        self.osd.picture(&FrameCtx {
            now,
            wall: chrono::Local::now().naive_local(),
            page: &page,
            selection: self.osd.selection(),
            glass: &self.osd_glass(),
            cell,
            title_cells: title_cells.max(0) as usize,
            on_air: OnAir::of(&self.channels),
            pending: self.chord.digits(),
        })
    }

    /// Whether the OSD puts anything on the glass at `now`, for a test.
    pub fn osd_shown_at(&mut self, now: Instant) -> bool {
        let cell = self.osd_cell();
        self.osd_picture(now, cell).is_some()
    }

    /// Each line of type the OSD puts on the glass at `now`, for a test.
    pub fn osd_lines_at(&mut self, now: Instant) -> Vec<String> {
        let cell = self.osd_cell();
        let Some(picture) = self.osd_picture(now, cell) else {
            return Vec::new();
        };
        picture
            .items
            .iter()
            .filter_map(|item| match item {
                crate::osd::Item::Text { glyphs, .. } => Some(glyphs.iter().map(|&(_, c)| c).collect()),
                crate::osd::Item::Plate { .. } => None,
            })
            .collect()
    }

    /// The OSD's state, for a test.
    pub fn osd_state(&self) -> OsdState {
        self.osd.state()
    }

    /// A choice landed: a select, a press or a store. With the OSD up the
    /// next key is the program's. Only the user's own commands land one --
    /// a chord, a strip pressed or dropped, the OSD's `Enter`, a move --
    /// so a chassis that marks a choice marks nothing on a channel exiting
    /// or a tmux event.
    pub(super) fn landed(&mut self) {
        self.osd.choice_landed(Instant::now(), OnAir::of(&self.channels));
        self.output_pending = true;
    }

    /// The OSD's own clock, which nothing else wakes for: a frame owed now
    /// is asked for, and the OSD asked again a frame later; otherwise the
    /// instant it next needs one. Public for a test.
    pub fn osd_wake(&mut self, now: Instant) -> Option<Instant> {
        let next = self.osd.frame_drawn(now, chrono::Local::now().naive_local())?;
        if next > now {
            return Some(next);
        }
        self.output_pending = true;
        Some(now + EFFECTS_BASE_FRAME)
    }

    /// The OSD bank's keyboard, while it is up: every key is its own, and
    /// none reaches the program. Answers whether it took the key, which is
    /// whether it is up.
    ///
    /// Its own keys come first: a bare digit, the arrows, `PageUp` and
    /// `PageDown` alone, `Enter`, `Shift+Enter` and `Esc`. The digit chords,
    /// `fold_bank` and `open_settings` work as usual. The two page actions
    /// turn its page. All other keys are swallowed, including `pass` and
    /// escape bindings.
    ///
    /// A bare digit feeds the chord as `Alt+digit` does, the digits waiting
    /// shown on the page. While they wait, `Enter` commits them and `Esc`
    /// lets them go, the page staying up; any other key but a digit or a
    /// modifier alone lets them go and then does what it does.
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
        if let Some(digit) = bare_digit(chord_key).filter(|_| plain) {
            self.feed_chord(digit, false);
            return true;
        }
        // A modifier pressed on its own is a hand on its way to a chord, and
        // leaves a number being typed alone.
        if matches!(
            logical,
            Key::Named(NamedKey::Shift | NamedKey::Control | NamedKey::Alt | NamedKey::AltGraph | NamedKey::Super | NamedKey::Meta)
        ) {
            return true;
        }
        let bound = self.binding(chord_key, logical, modifiers);
        let digit_chord = matches!(bound, Some((_, Bound::Action(Action::SelectChannel | Action::StoreChannel))));
        if self.chord.is_pending() && !digit_chord {
            match logical {
                Key::Named(NamedKey::Enter) if plain => {
                    self.commit_chord();
                    return true;
                }
                Key::Named(NamedKey::Escape) if plain => {
                    self.cancel_chord();
                    return true;
                }
                _ => self.cancel_chord(),
            }
        }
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
            _ => match bound {
                Some((key, Bound::Action(
                    action @ (Action::SelectChannel | Action::StoreChannel | Action::FoldBank | Action::OpenSettings),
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

/// The digit a key types, `0` to `9`, as the digit chords read it.
fn bare_digit(chord_key: &Key) -> Option<u8> {
    match chord_key {
        Key::Character(c) => match c.as_bytes() {
            &[digit] if digit.is_ascii_digit() => Some(digit),
            _ => None,
        },
        _ => None,
    }
}
