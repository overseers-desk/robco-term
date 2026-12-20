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
//! `shell_events`, because the bank's width is the window's minimum-width
//! hint and only the shell can apply one.

use std::time::Instant;

use chassis::{SeamCursor, SeamUpdate};
use config::toml::Scalar;
use winit::dpi::PhysicalPosition;
use winit::event::MouseButton;

use crate::shell::ShellEvent;

use super::TerminalSurface;

impl TerminalSurface {
    /// A window x in the logical pixels every chassis measure is in
    /// (`chassis::chassis`'s "which pixel").
    fn logical_x(&self, position: PhysicalPosition<f64>) -> f64 {
        position.x / self.well.scale_factor().max(f64::EPSILON)
    }

    /// A left press on the grab strip is the seam's and nobody else's.
    /// Returns whether it took it.
    pub(super) fn seam_pressed(&mut self, button: MouseButton, position: PhysicalPosition<f64>) -> bool {
        if button != MouseButton::Left {
            return false;
        }
        let x = self.logical_x(position);
        self.seam_press = self
            .chassis
            .as_mut()
            .is_some_and(|chassis| chassis.pointer_pressed(x));
        self.seam_press
    }

    /// The window itself is the key: pressing it reaches the channel, so the
    /// row carries no separate button. A left press inside one of the bank's
    /// drawn windows is that key going down.
    ///
    /// Returns whether it took the press. The hit test is the furniture's
    /// ([`chassis::Chassis::strip_at`], over the same rectangles it drew) and
    /// what to do about it is the bank's ([`crate::bank::BankPager::press`],
    /// through [`TerminalSurface::press_strip`]): a dark slot starts a session
    /// and an open one comes to the screen.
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
        self.press_strip(row.channel);
        self.strip_held = row.open;
        true
    }

    /// The bank's row whose drawn window is under `position`; the band's,
    /// slot 0, where the band is.
    fn strip_under(&self, position: PhysicalPosition<f64>) -> Option<chassis::StripRow> {
        let scale = self.well.scale_factor().max(f64::EPSILON);
        let (x, y) = (position.x / scale, position.y / scale);
        let mut strips = self.bank_strips();
        let hit = self.chassis.as_ref()?.strip_at(&strips, x, y)?;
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
        let Some(direction) = self.chassis.as_ref().and_then(|c| c.pager_at(x, y)) else {
            return false;
        };
        self.step_bank(direction);
        true
    }

    /// A motion the seam claims: it is either dragging the boundary or hovering
    /// the strip, and either way the grid does not also see it.
    pub(super) fn seam_moved(&mut self, position: PhysicalPosition<f64>) -> bool {
        let x = self.logical_x(position);
        let Some(chassis) = self.chassis.as_mut() else {
            return false;
        };
        let update = chassis.cursor_moved(x);
        let claimed = chassis.cursor() == SeamCursor::ResizeHorizontal;
        self.set_seam_cursor(claimed);
        if let Some(update) = update {
            self.seam_landed(update);
        }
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
        if let Some(proxy) = self.shell_events.as_ref() {
            // The drag re-based the configured count, so the bank's least
            // moved with it: dragging below the display's own floor takes the
            // hint down too, since the fit does not widen what a hand set.
            let minimum = self
                .chassis
                .as_ref()
                .map_or(update.bank_width, |c| c.min_bank_width());
            let _ = proxy.send_event(ShellEvent::SetBankWidth {
                width: update.bank_width,
                minimum,
            });
        }
        if let Some(window) = self.window.as_ref() {
            window.request_redraw();
        }
    }

    /// The button came up, or the window lost focus with it still down.
    pub(super) fn seam_released(&mut self) {
        self.seam_press = false;
        if let Some(chassis) = self.chassis.as_mut() {
            chassis.pointer_released();
        }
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

    /// A press on one of the bank's strips. The `channel` is
    /// [`chassis::StripRow::channel`], the absolute slot behind
    /// the engraved numeral, so the caller never has to know where the pager
    /// stands. A dark slot starts a session on it -- a shell at home, a window
    /// of the session on a tmux bank, a channel of the connection on an SSH
    /// one -- and an open one comes to the screen; either way the shell gets
    /// the keyboard back, which here it never gave up.
    ///
    /// The hit test is the furniture's: the window *is* the key, and
    /// only whoever drew it knows where it is.
    pub fn press_strip(&mut self, channel: u32) {
        let view = self.pager.view(&self.channels).bank;
        if self.channels.slot_title(view, channel).is_none()
            && self.open_managed_slot(view, channel)
        {
            return;
        }
        let (config, size) = (self.session_now(), self.well.term_size());
        let pager = self.pager.clone();
        let mut refused = false;
        pager.press(&mut self.channels, channel, || {
            super::spawn_or_note(&config, size, &mut refused)
        });
        if refused {
            self.notice.raise(super::NO_SHELL, Instant::now());
        }
        self.channel_changed();
    }
}
