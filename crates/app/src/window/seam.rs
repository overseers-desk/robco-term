//! The seam between the bank column and the glass, and the bank's own keys.
//!
//! Three claims on a pointer event that the grid never sees. The grab strip
//! over the bank's right edge is the narrowest one and gets first refusal;
//! a press inside one of the drawn windows below it is the second, and one
//! on a key of the pager at the bank's foot is the third.
//!
//! Fields touched: `chassis`, which owns the geometry and the hit tests and
//! takes a drag on the spot; `seam_press`, the press the seam is holding;
//! `strip_held` and `strip_target`, a window of the bank being carried and
//! where it would drop; `strip_hover` and `strip_rolled`, the window the
//! pointer rests on and how far its title has rolled;
//! `pending_led_characters`, what a drag has landed and the settings file
//! does not carry yet; `seam_cursor`, whether the seam claims the pointer's shape; and
//! `window_host_events`, because the bank's width is the window's minimum-width
//! hint and only the window host can apply one.

use std::time::Instant;

use chassis::SeamUpdate;
use config::toml::Scalar;
use winit::dpi::PhysicalPosition;
use winit::event::MouseButton;

use super::standing::SeamPointer;
use super::TerminalSurface;

impl TerminalSurface {
    /// A window x in the logical pixels every chassis measure is in
    /// (`chassis::chassis`'s "which pixel").
    fn logical_x(&self, position: PhysicalPosition<f64>) -> f64 {
        position.x / self.well.scale_factor().max(f64::EPSILON)
    }

    /// The pointer as the chassis's seam is asked about it: its place in the
    /// window, and its column among those the chassis took on the glass.
    fn seam_pointer(&self, position: PhysicalPosition<f64>) -> SeamPointer {
        let glass = self.well.term_size();
        SeamPointer {
            x: self.logical_x(position),
            glass_column: self.aside_point_at(position).map(|(col, _)| col),
            glass_room: (glass.cols() + self.well.aside_cols)
                .saturating_sub(term::size::FLOOR_COLS),
        }
    }

    /// A left press on the grab strip is the seam's and nobody else's.
    /// Returns whether it took it.
    pub(super) fn seam_pressed(&mut self, button: MouseButton, position: PhysicalPosition<f64>) -> bool {
        if button != MouseButton::Left {
            return false;
        }
        let at = self.seam_pointer(position);
        self.seam_press = self.chassis.seam_pressed(&at);
        self.seam_press
    }

    /// The window itself is the key: pressing it reaches the channel, so the
    /// row carries no separate button. A left press inside one of the bank's
    /// drawn windows is that key going down.
    ///
    /// Returns whether it took the press. The hit test is the furniture's
    /// ([`chassis::Chassis::strip_at`], over the same rectangles it drew):
    /// the window *is* the key, and only whoever drew it knows where it is.
    /// What to do about it is the bank's ([`TerminalSurface::press_slot`]):
    /// a dark slot starts a session and an open one comes to the screen.
    pub(super) fn strip_pressed(&mut self, button: MouseButton, position: PhysicalPosition<f64>) -> bool {
        if button != MouseButton::Left {
            return false;
        }
        let Some(row) = self.strip_under(position) else {
            return false;
        };
        // The band is a label: no slot stands behind it.
        if row.channel == 0 {
            self.press_band();
            return true;
        }
        // A dark slot's press starts a session and carries nothing. The
        // hold is taken after the press, whose own move of the air would
        // otherwise drop it.
        self.press_slot(row.channel);
        self.strip_held = row.open;
        true
    }

    /// The bank's row whose drawn window is under `position`; the band's,
    /// slot 0, where the band is.
    fn strip_under(&self, position: PhysicalPosition<f64>) -> Option<chassis::StripRow> {
        let scale = self.well.scale_factor().max(f64::EPSILON);
        let (x, y) = (position.x / scale, position.y / scale);
        let mut strips = self.bank_strips();
        let hit = self.chassis.strip_at(&strips, x, y)?;
        match hit {
            chassis::StripHit::Band => strips.band_row(),
            chassis::StripHit::Row(row) => Some(strips.rows.swap_remove(row)),
        }
    }

    /// The pointer resting on a bank window rolls its title from the moment
    /// it arrived; moving off it, or onto another, starts over.
    pub(super) fn strip_hovered(&mut self, position: Option<PhysicalPosition<f64>>) {
        let channel = position
            .and_then(|p| self.strip_under(p))
            .map(|row| row.channel)
            .filter(|&channel| channel != 0);
        if channel == self.strip_hover.map(|(c, _)| c) {
            return;
        }
        self.strip_hover = channel.map(|c| (c, Instant::now()));
        if let Some(window) = self.window.as_ref() {
            window.request_redraw();
        }
    }

    /// How many characters the hovered title has rolled at `now`, and when
    /// the next step falls, if the title has letters left to bring in.
    pub(super) fn strip_roll(&self, now: Instant) -> (u32, Option<Instant>) {
        let Some((channel, since)) = self.strip_hover else {
            return (0, None);
        };
        let step = chassis::displays::led::MARQUEE_STEP;
        let rolled = (now.duration_since(since).as_millis() / step.as_millis()) as u32;
        // The title's length bounds the roll; the window's own width, which
        // stops it sooner, is the display's to apply.
        let bank = self.pager.view(&self.channels).bank;
        let length = self
            .channels
            .slot_title(bank, channel)
            .map_or(0, |title| title.chars().count()) as u32;
        let next = (rolled < length).then(|| since + step * (rolled + 1));
        (rolled, next)
    }

    /// A motion while a window is held is the drag's: the slot under the
    /// pointer becomes the target where the store would land there. Answers
    /// whether a window was held.
    pub(super) fn strip_dragged(&mut self, position: PhysicalPosition<f64>) -> bool {
        if !self.strip_held {
            return false;
        }
        let bank = self.pager.view(&self.channels).bank;
        let target = self
            .strip_under(position)
            .map(|row| row.channel)
            .filter(|&channel| self.can_store(bank, channel));
        if target != self.strip_target {
            self.strip_target = target;
            if let Some(window) = self.window.as_ref() {
                window.request_redraw();
            }
        }
        true
    }

    /// The held window is let go of with no drop.
    pub(super) fn drop_strip(&mut self) {
        self.strip_held = false;
        self.strip_target = None;
    }

    /// The held window comes up: over a target the channel is stored there,
    /// as the store chord stores it, and anywhere else the bank stands as it
    /// was. Answers whether a window was held.
    pub(super) fn strip_released(&mut self) -> bool {
        if !std::mem::take(&mut self.strip_held) {
            return false;
        }
        if let Some(target) = self.strip_target.take() {
            let bank = self.pager.view(&self.channels).bank;
            self.store(bank, target);
            self.channel_changed();
        }
        true
    }

    /// The third claim: a left press on the pager's PREV or NEXT third makes
    /// [`TerminalSurface::step_bank`]'s step, the hit test being the
    /// furniture's ([`chassis::Chassis::pager_at`]). Answers whether it took
    /// the press.
    pub(super) fn pager_pressed(
        &mut self,
        button: MouseButton,
        position: PhysicalPosition<f64>,
    ) -> bool {
        if button != MouseButton::Left {
            return false;
        }
        let scale = self.well.scale_factor().max(f64::EPSILON);
        let (x, y) = (position.x / scale, position.y / scale);
        let Some(direction) = self.chassis.pager_at(x, y) else {
            return false;
        };
        self.step_bank(direction);
        true
    }

    /// A motion the seam claims: it is either dragging the boundary or hovering
    /// the strip, and either way the grid does not also see it.
    pub(super) fn seam_moved(&mut self, position: PhysicalPosition<f64>) -> bool {
        let at = self.seam_pointer(position);
        let (update, claimed) = self.chassis.seam_moved(&at);
        if let Some(update) = update {
            self.seam_landed(update);
        }
        // After the landing, whose relayout lets go of a seam cursor no bank
        // beside the glass holds.
        self.set_seam_cursor(claimed);
        claimed
    }

    /// The drag landed a new character count. The chassis has already taken it;
    /// what is left is the two obligations that are not the chassis's to
    /// discharge (`chassis::chassis`'s "Two obligations").
    fn seam_landed(&mut self, update: SeamUpdate) {
        // The write waits for the button to come up; the count is remembered
        // here so a drag that ends outside the strip still writes what it left.
        self.pending_led_characters = Some(update.led_characters);
        self.relayout();
        self.announce_bank_width();
        if let Some(window) = self.window.as_ref() {
            window.request_redraw();
        }
    }

    /// The button came up, or the window lost focus with it still down.
    pub(super) fn seam_released(&mut self) {
        self.seam_press = false;
        self.chassis.seam_released();
        let Some(characters) = self.pending_led_characters.take() else {
            return;
        };
        let Some(settings) = self.settings.as_ref() else {
            // No handle: `--default-settings`, or a headless surface that never
            // attached one. The drag stands on screen and is not persisted,
            // which is what "never touch the user's real config" means.
            log::debug!("the seam landed on {characters} characters with no config to write");
            return;
        };
        // The file is the source of truth, so this is the write that makes the
        // drag real; the watcher then delivers it back as an ordinary reload,
        // carrying the count the chassis already holds.
        if let Err(e) = settings.write_key(
            "general.led_characters",
            Scalar::Integer(i64::from(characters)),
        ) {
            log::error!("could not write general.led_characters = {characters}: {e}");
            self.notice.raise("could not save the bank's width", Instant::now());
        }
    }

    /// The shape is the only thing that says the seam is there, so it
    /// changes on hover and not only while dragging.
    pub(super) fn set_seam_cursor(&mut self, claimed: bool) {
        if claimed == self.seam_cursor {
            return;
        }
        self.seam_cursor = claimed;
        self.set_pointer_shape();
    }
}
