//! The channel commands and the bank in front of them: opening, closing,
//! cycling and moving a channel, the digit chord that names one, and
//! everything that follows the pair on the air moving.
//!
//! The paging arithmetic is [`crate::bank::BankPager`]'s and the chord's own
//! state machine is [`crate::chord`]'s; what is here is what those two mean
//! for this window's channels.
//!
//! Fields touched: `channels`, the model every command moves; `pager`, which
//! resolves the numerals against it; `chord`, the digits typed against those
//! numerals, and `chord_modifier`, whose release commits them; `on_air`, the
//! pair the glass was last showing, so a switch's work runs on a switch;
//! `degauss`, the flinch a switch triggers; `selection`, which a switch
//! clears; `find`, which comes down with the switch and ahead of a store;
//! `picker` and the question on `banks`, whose slots a store may not move;
//! `strip_held`, `strip_target` and `strip_hover`, the bank window held or
//! rested on, which a switch, a store or a page turn lets go; `chassis`,
//! which the pager keys ask about because a page nobody can see is not
//! worth turning; and `osd`, whose selection the view follows while it is
//! up and which a choice that lands sends to its stay.

use std::time::Instant;

use chassis::ChannelIndicator;

use crate::bank::Page;
use crate::channels::{BankId, Close, Manager, CHANNEL_CAP};
use crate::chord::Chord;

use super::TerminalSurface;

impl TerminalSurface {
    /// `Ctrl+Shift+T`. A new channel is another of whatever the bank on view
    /// is: on an SSH bank another channel of that connection, on a tmux
    /// attachment another window of that session, which is its gateway's to
    /// give, and on a bank this program manages itself whatever a fresh
    /// window would open on -- the `[ssh]` table's default connection where
    /// there is one, dialled on a bank of its own, and otherwise a shell in
    /// the slot [`Channels::next_slot`](crate::channels::Channels::next_slot)
    /// names. The default is what "where sessions start" means, and it means
    /// the same thing for the second session as for the first.
    pub fn new_channel(&mut self) {
        // On an SSH bank, another of what you are looking at is another
        // channel of that connection, resolved locally: channel numbering
        // is the client's, so unlike a tmux window there is no round trip
        // to wait on.
        let view = self.pager.view(&self.channels).bank;
        if self.channels.manager_of(view).is_some_and(Manager::is_ssh) {
            self.open_ssh_channel(view, self.channels.next_slot(view));
            self.channel_changed();
            return;
        }
        // A tmux attachment answers for its own bank, so the default has no
        // say there: the channel asked for below is a window of that
        // session. Only where this program is the manager is the question
        // "what does a session start as" the config's to answer -- and a
        // default naming a vanished row, or none at all, is a local shell.
        if !self.is_tmux(view) {
            if let Some(req) = crate::ssh::default_request(&self.live_config()) {
                self.connect_ssh(&req);
                self.channel_changed();
                return;
            }
        }
        let (config, size) = (self.session_now(), self.well.term_size());
        let mut refused = false;
        let asked = self
            .channels
            .new_channel(view, || super::spawn_or_note(&config, size, &mut refused));
        if let Some((bank, slot)) = asked {
            self.send_window_request(bank, slot);
        }
        if refused {
            self.notice.raise(super::NO_SHELL, Instant::now());
        }
        self.channel_changed();
    }

    /// A press on a dark slot of a bank this program does not run shells on:
    /// the channel it asks for is that bank's, landing on the slot pressed.
    /// False on a bank whose dark slot takes a shell.
    pub(super) fn open_managed_slot(&mut self, bank: BankId, slot: u32) -> bool {
        match self.channels.manager_of(bank) {
            Some(Manager::Ssh { .. }) => self.open_ssh_channel(bank, slot),
            Some(Manager::Tmux { .. }) => self.send_window_request(bank, slot),
            Some(Manager::Home) | None => return false,
        }
        self.channel_changed();
        true
    }

    /// Ask a tmux bank's gateway for a window for `slot`: the window tmux
    /// makes for the request lands there and takes the air
    /// (`open_tmux_window`).
    fn send_window_request(&mut self, bank: BankId, slot: u32) {
        match self.gateway_mut(bank) {
            Some(gateway) => gateway.new_window(slot),
            None => {
                log::warn!("bank {bank} asked for a window with no gateway standing");
                self.notice.raise("no tmux client standing here", Instant::now());
            }
        }
    }

    /// `Ctrl+Shift+W`.
    pub fn close_channel(&mut self) {
        let (bank, channel) = self.channels.on_air();
        match self.channels.close_channel(bank, channel, self.rows_on_show()) {
            // The last channel anywhere switches the appliance off, which
            // for this surface is the same end its child's exit has.
            Close::CloseWindow => self.eof = true,
            // A tmux window is tmux's to kill; its row goes when the close
            // notification lands, not here.
            Close::KillWindow { bank, window } => {
                if let Some(gateway) = self.gateway_mut(bank) {
                    gateway.kill_window(&window);
                }
            }
            // The picker's page went with its row; left standing, it would
            // take the keys of the next channel opened on its slot.
            Close::Removed if self.picker_on(bank, channel) => self.picker = None,
            Close::Removed | Close::Nothing => {}
        }
        self.channel_changed();
    }

    /// `Alt+Shift+D`: the bank on view lets go of what it runs on. A tmux
    /// attachment detaches, tmux keeping the session; an SSH bank's record
    /// goes, and the dropped link is the disconnect. With a carrier on the
    /// air and its own bank in view, the attachment it carries is the bank
    /// meant, not the bank it stands on, so the key on a carrier over SSH
    /// detaches tmux and leaves the link up. Declines on the home bank, so
    /// the key reaches the program there.
    pub fn detach_bank(&mut self) -> bool {
        let (air, channel) = self.channels.on_air();
        let view = match self.pager.view(&self.channels).bank {
            view if view == air => self.channels.carried_bank(air, channel).unwrap_or(view),
            view => view,
        };
        match self.channels.manager_of(view) {
            Some(Manager::Tmux { .. }) => {
                if let Some(gateway) = self.gateway_mut(view) {
                    gateway.detach();
                }
            }
            Some(Manager::Ssh { .. }) => drop(self.banks.remove(&view)),
            Some(Manager::Home) | None => return false,
        }
        self.channel_changed();
        true
    }

    /// A press on the band: a label, so it names the key that lets the bank go.
    pub(super) fn press_band(&mut self) {
        let card = match self.channels.manager_of(self.pager.view(&self.channels).bank) {
            Some(Manager::Tmux { .. }) => super::BAND_DETACH,
            Some(Manager::Ssh { .. }) => super::BAND_DISCONNECT,
            Some(Manager::Home) | None => return,
        };
        self.notice.raise(card, Instant::now());
    }

    /// `Ctrl+PgUp` / `Ctrl+PgDown`.
    ///
    /// A step that brings another channel to the screen is the user's
    /// choice and lands as one, so a chassis that marks a choice marks it.
    /// With the OSD up the page keeps its own say over the keys, so the
    /// step lands nothing there and the page stands as it did.
    pub fn cycle_channel(&mut self, direction: i32) {
        let before = self.channels.on_air();
        self.channels.cycle_open(direction);
        self.channel_changed();
        if self.channels.on_air() != before && !self.osd.is_up() {
            self.landed();
        }
    }

    /// `Ctrl+Shift+Left` / `Ctrl+Shift+Right`. The session on screen takes
    /// the slot beside its own and swaps with whoever sits there, which is
    /// the `Alt+Shift+<digit>` store aimed at a neighbour rather than at a
    /// numeral. The ends of the bank are walls: slot 1 has nothing to its
    /// left and the cap has nothing to its right, and a step into either
    /// leaves the bank as it stands.
    ///
    /// Unlike the chord, this names no numeral, so it stands whether or not
    /// the bank is on show.
    pub fn move_channel(&mut self, direction: i32) {
        let (bank, channel) = self.channels.on_air();
        // Slot 0 does not exist, and the cap is the model's to enforce:
        // `move_current_to` answers false for either and nothing moves.
        let Some(target) = channel.checked_add_signed(direction) else {
            return;
        };
        self.store(bank, target);
        self.channel_changed();
    }

    /// Whether a store would take the session on the air to `channel` of
    /// `bank`: the model's answer, less a store from or onto a slot the
    /// picker's page or a connection's question holds. Both know their row
    /// by its slot alone, so a store that renumbered it would leave a
    /// password typed at the question to fall through to the wire. A drag
    /// asks this before the drop, to show only a store that will land.
    pub(super) fn can_store(&self, bank: BankId, channel: u32) -> bool {
        let from = self.channels.current_channel();
        let held = |slot| self.picker_on(bank, slot) || self.question_on(bank, slot);
        self.channels.can_store(bank, channel) && !held(from) && !held(channel)
    }

    /// The store the chord, the arrows and a drop all make. The find line
    /// comes down first, while its pair still names the row it was raised
    /// on.
    pub(super) fn store(&mut self, bank: BankId, channel: u32) {
        if !self.can_store(bank, channel) {
            return;
        }
        self.close_find();
        if self.channels.move_current_to(bank, channel) {
            // The window under a still pointer now shows another title.
            self.strip_hover = None;
            self.landed();
        }
    }

    /// The press of a slot, whatever showed it: a strip of the drawn bank
    /// pressed, or `Enter` on the OSD bank's selection. The `channel` is the
    /// absolute slot on the bank on view, so the caller never has to know
    /// where the pager stands. A dark slot starts a session on it -- a shell
    /// at home, a window of the session on a tmux bank, a channel of the
    /// connection on an SSH one -- and an open one comes to the screen.
    pub fn press_slot(&mut self, channel: u32) {
        let view = self.pager.view(&self.channels).bank;
        let landed = if self.channels.slot_title(view, channel).is_none()
            && self.open_managed_slot(view, channel)
        {
            true
        } else {
            let (config, size) = (self.session_now(), self.well.term_size());
            let pager = self.pager.clone();
            let mut refused = false;
            let landed = pager.press(&mut self.channels, channel, || {
                super::spawn_or_note(&config, size, &mut refused)
            });
            if refused {
                self.notice.raise(super::NO_SHELL, Instant::now());
            }
            landed
        };
        if landed {
            self.landed();
        }
        self.channel_changed();
    }

    /// Whether a bank stands in this window: a chassis drawn and its bank
    /// unfolded. The two pager shortcuts are the only keys that need one: a
    /// page nobody can see is not worth turning. Every other shortcut stands
    /// with or without it, the digit chord included.
    pub(super) fn has_bank(&self) -> bool {
        self.chassis.as_ref().is_some_and(|c| c.is_shown())
    }

    /// The page length a close reads to find the channel the air lands on
    /// ([`crate::channels::Channels::close_channel`]): the pager's while a
    /// drawn bank or the OSD bank shows its pages, and the whole bank while
    /// nothing shows a page, so the next channel up takes the air wherever
    /// a page would end.
    pub(super) fn rows_on_show(&self) -> i32 {
        if self.has_bank() || self.osd.shows_page() {
            self.pager.rows_visible()
        } else {
            CHANNEL_CAP as i32
        }
    }

    /// The bank folds away and the well takes the whole window, or it
    /// comes back at its configured count. This window's runtime state,
    /// like fullscreen: no setting is written, and a reload leaves it as it
    /// stands. With no chassis drawn nothing folds and the OSD bank is raised
    /// instead, or taken down while it is up. Answers whether the chord was
    /// taken, which it always is.
    pub fn toggle_bank_fold(&mut self) -> bool {
        if self.osd.is_up() {
            self.lower_osd_bank();
            return true;
        }
        let Some(chassis) = self.chassis.as_mut() else {
            self.raise_osd_bank();
            return true;
        };
        let folded = !chassis.is_folded();
        chassis.set_folded(folded);
        self.relayout();
        true
    }

    /// `Alt+PgUp` / `Alt+PgDown`: within one bank's stretch the pager views
    /// a page without stealing the air; landing on another bank's stretch
    /// brings back the channel that bank last had on the air
    /// ([`crate::channels::Channels::select_bank`] owns that rule), and a card
    /// names a managed bank. Answers whether there was a bank to step.
    pub fn step_bank(&mut self, direction: i32) -> bool {
        if !self.has_bank() {
            return false;
        }
        let before = self.pager.view(&self.channels).bank;
        self.pager.step(direction, &self.channels);
        let landed = self.pager.view(&self.channels).bank;
        if landed == before {
            self.settle_bank();
            return true;
        }
        self.channels.select_bank(landed);
        if let Some(name) = self.channels.bank_identity(landed) {
            self.notice.raise(name, Instant::now());
        }
        // `channel_changed` settles the bank and turns it to the channel it
        // just put on the air.
        self.channel_changed();
        true
    }

    /// One digit of a chord, and whatever it commits. The bank is drawn for
    /// the eye and the mouse; a chord names a channel with or without it.
    pub fn chord_digit(&mut self, digit: u8, store: bool) -> bool {
        self.chord_modifier = true;
        self.feed_chord(digit, store);
        true
    }

    /// One digit fed to the chord, by a digit chord or bare on the OSD's
    /// page, and whatever it commits. Digits waiting show on the glass.
    pub(super) fn feed_chord(&mut self, digit: u8, store: bool) {
        let (pager, channels) = (&self.pager, &self.channels);
        let committed = self
            .chord
            .feed_digit(digit, store, Instant::now(), |buf, store| {
                pager.slot_prefix_exists(channels, buf, store)
            });
        self.output_pending = true;
        self.apply_chord(committed);
    }

    /// The digits waiting are let go, uncommitted, and the glass stops
    /// showing them.
    pub(super) fn cancel_chord(&mut self) {
        if self.chord.is_pending() {
            self.chord.cancel();
            self.output_pending = true;
        }
    }

    /// The chord's own clock, which nothing else wakes for: digits typed and
    /// left alone commit at their deadline. Answers the deadline still
    /// waiting. Public for a test.
    pub fn chord_wake(&mut self, now: Instant) -> Option<Instant> {
        if let Some(chord) = self.chord.tick(now) {
            self.apply_chord(Some(chord));
        }
        self.chord.deadline()
    }

    /// The chord modifier came up, or the window went away under it: either
    /// way the chord commits.
    pub(super) fn commit_chord(&mut self) {
        let committed = self.chord.commit();
        self.apply_chord(committed);
    }

    /// The chord names a key on the page the bank is showing, as the
    /// numerals engraved beside those keys read; the pager turns it into a
    /// slot.
    pub(super) fn apply_chord(&mut self, committed: Option<Chord>) {
        let Some(chord) = committed else { return };
        self.output_pending = true;
        let view = self.pager.view(&self.channels);
        let slot = self.pager.absolute_slot(&self.channels, chord.slot());
        match chord {
            Chord::Select(_) => {
                if self.channels.select_channel(view.bank, slot) {
                    self.landed();
                }
            }
            Chord::Store(_) => self.store(view.bank, slot),
        }
        self.channel_changed();
    }

    /// Everything that follows the current pair moving, in order: the tube
    /// flinches, the bank turns to the channel on the air, and a stretch of
    /// numerals that moved under the chord abandons its digits.
    pub(super) fn channel_changed(&mut self) {
        if self.channels.take_degauss() {
            self.degauss.trigger(Instant::now());
        }
        let on_air = self.channels.on_air();
        if self.on_air != on_air {
            self.on_air = on_air;
            // A mark is a region of one grid, so it does not survive the
            // glass turning to another: it clears with the switch, the way
            // the drag state below does. Restoring it on the way back was
            // weighed and ruled out by the owner (GitHub issue #32), not
            // left over from the old parking scheme. What the mark had
            // already copied is safe regardless -- the release wrote it to
            // PRIMARY, and a middle click on any channel reads the string,
            // not the mark.
            self.selection.clear();
            self.settle_selection_columns();
            // The channel coming to the glass brings its own scroll position,
            // so it is shown where it was left, and a glide it left in flight
            // lands where it was going. Its terminal may have written since,
            // and this re-reads it at once rather than a tick later. The
            // position also names its screen, which is how the renderer knows
            // the cells it holds are the other channel's.
            self.sync_scroll();
            // The find line takes every key while it stands, so one left
            // behind on a channel nobody is looking at is a mode with no way
            // out: its own channel is the only one whose Escape it answers.
            // It comes down here, and the query it held is kept so it comes
            // back when the line is raised again.
            self.close_find();
            // A composition belongs to the channel it was being typed into.
            // Carried across, it would commit into whatever program the new
            // channel is running.
            self.ime.abandon();
            // The gesture the pointer is in the middle of belongs to the
            // grid it started on, exactly as the mark does. The pointer has
            // not moved, but the text under it is the new grid's, and so is
            // any link it is over.
            self.end_gesture();
            self.refresh_hover();
            // A held strip carries whatever is on the air, and digits
            // waiting on the chord's release commit against it too: once the
            // air has moved, a drop or a store would land a channel the user
            // never picked. The chord's own commit has emptied it already.
            self.drop_strip();
            self.cancel_chord();
            // This must run only when the air moves and at no other time:
            // `channel_changed` is also called from the pump, every 8ms, and
            // `ensure_visible` recomputes `page_index` from the channel on the
            // air with no memory of a manual step. Without this guard it put
            // the bank back on the air's own page within a frame of the user
            // paging away from it, which is Alt+PageUp doing nothing and a
            // chord spanning two pages never surviving to be committed.
            self.pager.ensure_visible(&self.channels);
        }
        // Outside the guard, deliberately: this is not a switch's work. The
        // bank on view is the one `Ctrl+Shift+T` acts on however it came to be
        // showing, and `BankPager::refresh` already answers true only when the
        // view really moved, so a pump that changed nothing cancels no chord.
        self.settle_bank();
    }

    /// The half of the above that a pager step also needs: a stretch of
    /// numerals that moved abandons the digits typed against the old ones,
    /// and the strip held or hovered, a window of the page that left. The
    /// next motion finds the hovered one again.
    pub(super) fn settle_bank(&mut self) {
        // With no bank drawn the view stands where the OSD bank anchors it:
        // on its selection while it is up, and otherwise on the channel on
        // screen. A bank collapsing shortens the flattened space and would
        // otherwise leave it on a neighbour's stretch, which `Ctrl+Shift+T`,
        // `Alt+Shift+D` and the digit chord all act on.
        if !self.has_bank() {
            let (bank, slot) = self.osd.anchor(&self.pager, &self.channels);
            self.pager.turn_to(bank, slot, &self.channels);
        }
        if self.pager.refresh(&self.channels) {
            self.cancel_chord();
            self.drop_strip();
            self.strip_hover = None;
        }
    }

    /// What the bank's furniture draws: one strip per engraved key of the page
    /// on view, built from the pager's page ([`strips_of`]) with what only a
    /// drawn bank has, the title rolling under the pointer and the ghost of
    /// a drop.
    /// Every frame draws this, so it reads the one setting it needs rather
    /// than taking a snapshot to get at it: `handle.current()` clones the
    /// whole `Config` under the settings mutex, and `redraw` has already
    /// cloned that same snapshot one call earlier in `apply_live_settings`.
    ///
    /// The no-handle arm reads `base` and not `Config::default()`, for the
    /// same reason `live_config` does: under `--default-settings --profile`
    /// the resolved profile is in `base` and nowhere else, and reading a
    /// default here showed the bank an indicator the profile had not asked
    /// for. It also built a whole `Config` per frame to do it.
    pub fn bank_strips(&self) -> chassis::BankStrips {
        let indicator = match self.settings.as_ref() {
            Some(handle) => handle.with(chassis::channel_indicator),
            None => chassis::channel_indicator(&self.base),
        };
        let on_screen = self.channels.current_bank();
        let mut strips = strips_of(self.pager.page(&self.channels), indicator, on_screen);
        if let Some((channel, _)) = self.strip_hover {
            let (rolled, _) = self.strip_roll(Instant::now());
            if let Some(row) = strips.rows.iter_mut().find(|row| row.channel == channel) {
                row.marquee = rolled;
            }
        }
        if let Some(target) = self.strip_target {
            self.ghost_drop(&mut strips, target);
        }
        strips
    }

    /// The two windows a drop onto `target` would change, drawn as it would
    /// leave them: the carried title on the target, and on the slot it came
    /// from the title it swaps with, or nothing.
    fn ghost_drop(&self, strips: &mut chassis::BankStrips, target: u32) {
        let (bank, origin) = self.channels.on_air();
        for row in &mut strips.rows {
            let from = match row.channel {
                c if c == target => origin,
                c if c == origin => target,
                _ => continue,
            };
            let title = self.channels.slot_title(bank, from);
            row.open = title.is_some();
            row.ghost = title.is_some();
            row.title = title.map(String::from).unwrap_or_default();
            row.bright = false;
        }
    }
}

/// A page of the bank as the chassis's furniture is fed it: each row's
/// number as the stamp engraved beside it, its window lit by the indicator's
/// law, and the selector beside the channel on screen. `on_screen` is the
/// bank that channel belongs to.
fn strips_of(page: Page, indicator: ChannelIndicator, on_screen: BankId) -> chassis::BankStrips {
    let current_row = page.rows.iter().position(|row| row.current).map(|i| i as i32);
    let rows = page
        .rows
        .into_iter()
        .map(|row| chassis::StripRow {
            channel: row.channel,
            label: row.number,
            numeral: chassis::StripRow::numeral_text(row.number),
            title: row.title,
            open: row.open,
            current: row.current,
            // The brightness rule has one home: `chassis::strip`.
            bright: chassis::strip::bright(row.current, indicator),
            ghost: false,
            marquee: 0,
        })
        .collect();
    chassis::BankStrips {
        rows,
        band: page.band,
        page_index: page.index,
        page_count: page.count,
        indicator,
        current_row,
        pointer_shown: page.bank == on_screen,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bank::PageRow;

    fn page() -> Page {
        let row = |channel: u32, title: &str, current: bool| PageRow {
            channel,
            number: channel - 5,
            title: title.to_string(),
            open: !title.is_empty(),
            current,
        };
        Page {
            bank: 0,
            rows: vec![row(6, "vim", false), row(7, "bash", true), row(8, "", false)],
            band: None,
            index: 1,
            count: 3,
        }
    }

    #[test]
    fn a_strip_wears_the_rows_number_as_its_stamp() {
        let strips = strips_of(page(), ChannelIndicator::Glow, 0);
        assert_eq!(strips.rows[0].channel, 6);
        assert_eq!(strips.rows[0].label, 1);
        assert_eq!(strips.rows[0].numeral, "01");
        assert_eq!((strips.page_index, strips.page_count), (1, 3));
        assert!(strips.rows[0].open && !strips.rows[2].open);
    }

    #[test]
    fn the_glow_law_marks_the_channel_on_screen_by_light_alone() {
        let strips = strips_of(page(), ChannelIndicator::Glow, 0);
        assert_eq!(strips.current_row, Some(1));
        assert!(strips.rows[1].current && strips.rows[1].bright);
        assert!(!strips.rows[0].bright);
    }

    #[test]
    fn the_other_two_laws_drive_every_window_at_full() {
        for law in [ChannelIndicator::Pointer, ChannelIndicator::Switch] {
            let strips = strips_of(page(), law, 0);
            assert!(strips.rows.iter().all(|row| row.bright), "{law:?}");
        }
    }

    #[test]
    fn the_selector_leaves_the_rail_when_another_bank_is_on_screen() {
        let mut page = page();
        page.rows[1].current = false;
        let strips = strips_of(page, ChannelIndicator::Pointer, 4);
        assert_eq!(strips.current_row, None);
        assert!(!strips.pointer_shown);
    }
}
