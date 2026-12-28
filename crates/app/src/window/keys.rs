//! The keyboard: what a key press means before the emulation ever sees it.
//!
//! One order, and it is not a matter of taste. The OSD bank, while it is up,
//! takes every key first, the window's own shortcuts included. Then the
//! window's own shortcuts run, because they are the window's; then whatever
//! is standing on the glass and holding the keyboard (the picker, a
//! question, the find line);
//! then the keytab, which is the authority on every key it binds;
//! and only then the plain text the platform decoded.
//!
//! Fields touched: `modes`, the keyboard modes the keytab encodes against;
//! and `channels`, whose session takes the bytes and whose scroll position
//! the keytab's four scrolling actions move and a typed byte snaps to the
//! bottom.

use crate::bindings::{Action, Bound};
use crate::instance::NewWindow;
use crate::window_host::WindowHostEvent;
use std::time::Instant;
use term::{Align, ChannelSession};
use winit::keyboard::{Key, KeyCode, ModifiersState, PhysicalKey};

use crate::clipboard;
use crate::input::{encode_winit_key, KeyAction, KeyboardModes, Modifiers};

use super::TerminalSurface;

impl TerminalSurface {
    /// One key press, reduced to the three things anything downstream reads:
    /// the logical key, the text winit decoded for it, and the modifiers.
    ///
    /// `text` is the text the platform produced with **every** modifier
    /// applied, Control included: winit's `text_with_all_modifiers`.
    /// [`key_text`] is where that is picked, and why; a
    /// caller passing winit's plain `text` field instead would hand `"c"` to
    /// the child where the user pressed `Ctrl+C`.
    ///
    /// [`Surface::key_pressed`] is this with a `winit::event::KeyEvent` around
    /// it. The split is not decoration: `KeyEvent` carries a crate-private
    /// platform field, so no test outside winit can build one, and the wiring
    /// below -- which key reaches the pty and which one moves the viewport --
    /// would otherwise be reachable only from a running window.
    pub fn key_input(
        &mut self,
        logical: &winit::keyboard::Key,
        text: Option<&str>,
        modifiers: ModifiersState,
    ) {
        self.key_input_as(logical, logical, text, modifiers);
    }

    /// Try the logical key before the fallback chord key. For number-row
    /// shortcuts the fallback is the engraved digit. For Ctrl+Shift+comma
    /// it is the comma before Shift. The picker reads only the fallback.
    pub fn key_input_as(
        &mut self,
        chord_key: &winit::keyboard::Key,
        logical: &winit::keyboard::Key,
        text: Option<&str>,
        modifiers: ModifiersState,
    ) {
        // The OSD bank while it is up, ahead of the window's own shortcuts:
        // it takes every key, and the few it runs as shortcuts it runs
        // itself.
        if self.osd_key(chord_key, logical, modifiers) {
            return;
        }
        // The shortcut layer next: these are window-level keys that run
        // before the emulation ever sees the event, so the keytab is not the
        // authority on them.
        if self.shortcut_key(chord_key, logical, modifiers) {
            return;
        }
        // The destination picker's keyboard, when its page is on the air:
        // a digit connects, Esc steps back, everything else is swallowed
        // so the page stays put.
        if self.picker_key(chord_key) {
            return;
        }
        // Then a question the connection on the air is waiting on. Same
        // shape, same reason: while it stands it holds the keyboard, so
        // nothing typed at a password reaches a wire or a keytab.
        if self.prompt_key(logical, text) {
            return;
        }
        // Then the find line, on the same terms: while it stands it holds
        // every key that is not a window shortcut, because a find line is
        // typed into and Enter means "the next one" rather than a newline
        // for the child.
        if self.find_key(logical, text, modifiers) {
            return;
        }
        let mods = modifiers_from(modifiers);
        let modes = self.keyboard_modes();
        // The keytab next: it is the authority on every key it binds.
        if let Some(action) = encode_winit_key(logical, mods, modes) {
            match action {
                KeyAction::Bytes(bytes) => self.type_bytes(&bytes),
                other => self.scroll_key(other),
            }
            return;
        }
        // Everything the keytab does not bind is ordinary text, which is
        // the path winit's own `text` field already decoded for us. Alt puts
        // an ESC in front of it, which is the whole of Meta for a printable
        // key: `Alt+.` is readline's last argument, `Alt+f` its word
        // forward. The chords the window keeps are already gone above, so
        // this only ever prefixes a key the appliance has no use for.
        if let Some(text) = text {
            if !text.is_empty() {
                let mut bytes = Vec::with_capacity(text.len() + 1);
                if mods.alt && modes.alt_is_meta {
                    bytes.push(0x1b);
                }
                bytes.extend_from_slice(text.as_bytes());
                self.type_bytes(&bytes);
            }
        }
    }

    /// The modes the keytab is read under, off the channel on the air.
    ///
    /// Asked at the key rather than held, the way the pointer asks for its
    /// own modes (`mode_contains`): a mode is one screen's, and a window
    /// that kept a copy would answer for the channel that set it long after
    /// another one came to the glass. `ansi` is true because rio-vt has no
    /// VT52 mode to leave.
    pub(super) fn keyboard_modes(&self) -> KeyboardModes {
        use term::rio_vt::crosswords::Mode;
        KeyboardModes {
            ansi: true,
            application_cursor_keys: self.mode_contains(Mode::APP_CURSOR),
            new_line_mode: self.mode_contains(Mode::LINE_FEED_NEW_LINE),
            app_screen: self.mode_contains(Mode::ALT_SCREEN),
            alt_is_meta: crate::input::alt_is_meta(),
        }
    }

    /// Bytes the user produced on purpose -- a key, a paste, a composition
    /// committed -- as opposed to a report the pointer path sends on a
    /// program's behalf. The view snaps to the live screen first, in one
    /// step rather than a glide: what was typed lands at the bottom, and
    /// the user has to see it land. A modifier alone and a shortcut the
    /// window keeps never reach here, so they move nothing.
    ///
    /// Typing at a row is also the user having read why its attachment
    /// ended: the record goes, and the session's own title comes back.
    ///
    /// Nothing is typed while the OSD bank is up: a composition committed
    /// or a middle-click paste is held here as a key is held ahead of the
    /// keytab.
    pub(super) fn type_bytes(&mut self, bytes: &[u8]) {
        if self.chassis.takes_keys() {
            return;
        }
        self.gesture.wheel_pixels = 0.0;
        if let Some(row) = self.channels.current_mut() {
            row.attachment_ended = None;
            row.scroll.to_bottom(row.session.term_mut());
        }
        self.refresh_hover();
        self.write(bytes);
    }

    /// The keytab's non-byte actions: `scrollLineUp`, `scrollLineDown`,
    /// `scrollPageUp`, `scrollPageDown` and `scrollLock`, which the keytab
    /// binds to Shift+Up/Down/PageUp/PageDown and the Scroll Lock key
    /// (`app::input`'s table, from `default.keytab`).
    ///
    /// The four that move go to the same [`ScrollPosition`] the wheel moves,
    /// with the same sign: positive is up and into history. Routing them
    /// anywhere else would give the keyboard a second idea of where the view
    /// is, and rio-vt's display offset is the only authority there is.
    fn scroll_key(&mut self, action: KeyAction) {
        let Some(row) = self.channels.current_mut() else {
            return;
        };
        let (scroll, term) = (&mut row.scroll, row.session.term_mut());
        match action {
            KeyAction::ScrollLineUp => scroll.scroll(term, 1),
            KeyAction::ScrollLineDown => scroll.scroll(term, -1),
            KeyAction::ScrollPageUp => scroll.page_up(term),
            KeyAction::ScrollPageDown => scroll.page_down(term),
            // Not a movement, and not a hold either. Konsole holds output
            // on Scroll Lock; that hold is not ported, so the keytab names
            // the action and the action does nothing. The keytab row stays,
            // because the keytab is
            // transcribed as written and the key really is bound to an
            // action that really does nothing.
            //
            // The XON/XOFF hold is a different mechanism and already exists:
            // Ctrl+S/Ctrl+Q reach the pty's `IXON` through the tty
            // discipline, not through this table.
            KeyAction::ScrollLock => {
                log::debug!("scroll lock is bound to nothing");
            }
            // `key_input` has already taken this arm.
            KeyAction::Bytes(_) => {}
        }
        // As on the wheel: the view moved under the pointer.
        self.refresh_hover();
    }

    /// The window-level chords, which run before the keytab. Answers
    /// whether the key was one of them.
    ///
    /// Which key does what is data, [`crate::bindings`]: the shipped set is
    /// `docs/controls.md`, and the config file's `[bindings]` rows lay over
    /// it. `F11` alone is the window host's (a window, not a channel), read off
    /// the physical key whatever is held, and never reaches here.
    fn shortcut_key(
        &mut self,
        chord_key: &winit::keyboard::Key,
        logical: &winit::keyboard::Key,
        modifiers: ModifiersState,
    ) -> bool {
        let Some((key, bound)) = self.binding(chord_key, logical, modifiers) else {
            return false;
        };
        match bound {
            Bound::Pass => false,
            Bound::Swallow => true,
            Bound::Esc(bytes) => {
                self.type_bytes(&bytes);
                true
            }
            Bound::Action(action) => self.run_action(action, key),
        }
    }

    /// The row bound to a key press, and which of the two keys it names. A
    /// row naming what the layout produced wins over a fallback chord key.
    pub(super) fn binding<'k>(
        &self,
        chord_key: &'k winit::keyboard::Key,
        logical: &'k winit::keyboard::Key,
        modifiers: ModifiersState,
    ) -> Option<(&'k winit::keyboard::Key, Bound)> {
        match self.bindings.lookup(logical, modifiers) {
            Some(bound) => Some((logical, bound.clone())),
            None => Some((chord_key, self.bindings.lookup(chord_key, modifiers)?.clone())),
        }
    }

    /// Answers whether the action took the key. An action may decline, and
    /// a declined action is as if the key were unbound: the press continues
    /// down the chain to the keytab, so `Alt+PageUp` with no bank drawn
    /// still reaches the program as its own escape, and a window key with
    /// no window host to send it to reaches the program the same way. The digit
    /// chords keep `chord_digit`'s side effect of arming the release edge.
    pub(super) fn run_action(&mut self, action: Action, logical: &winit::keyboard::Key) -> bool {
        match action {
            Action::SelectChannel | Action::StoreChannel => {
                let Key::Character(c) = logical else {
                    return false;
                };
                let Some(&digit) = c.as_bytes().first() else {
                    return false;
                };
                self.chord_digit(digit, action == Action::StoreChannel)
            }
            Action::PageBankUp => self.step_bank(-1),
            Action::PageBankDown => self.step_bank(1),
            Action::DetachBank => self.detach_bank(),
            Action::PrevChannel => {
                self.cycle_channel(-1);
                true
            }
            Action::NextChannel => {
                self.cycle_channel(1);
                true
            }
            Action::MoveChannelLeft => {
                self.move_channel(-1);
                true
            }
            Action::MoveChannelRight => {
                self.move_channel(1);
                true
            }
            Action::NewChannel => {
                self.new_channel();
                true
            }
            Action::CloseChannel => {
                self.close_channel();
                true
            }
            Action::OpenPicker => {
                self.open_picker();
                true
            }
            Action::Copy => {
                self.copy_selection();
                true
            }
            Action::Paste => {
                self.paste_from(clipboard::Target::Clipboard, false);
                true
            }
            Action::OpenFind => {
                self.open_find();
                true
            }
            Action::FoldBank => self.toggle_bank_fold(),
            Action::NextPane => self.next_pane(),
            Action::PreviewReflection => {
                // Start on the next frame, after live settings and focus settle.
                self.preview_requested = true;
                true
            }
            Action::NewWindow => self.ask_window_host(WindowHostEvent::NewWindow(NewWindow {
                fullscreen: false,
                ssh: None,
            })),
            Action::CloseWindow => self.ask_window_host(WindowHostEvent::CloseWindow),
            Action::ToggleFontMenu => self.ask_window_host(WindowHostEvent::ToggleFontMenu),
            Action::OpenSettings => self.ask_window_host(WindowHostEvent::OpenSettings),
            Action::ScreenHeight => match logical {
                Key::Character(c) => match c.as_bytes() {
                    [d @ b'1'..=b'4'] => self.screen_height(usize::from(d - b'0')),
                    _ => false,
                },
                _ => false,
            },
            Action::PanUp => self.pan(1),
            Action::PanDown => self.pan(-1),
        }
    }

    /// `Ctrl+Shift+digit`: the program on screen is told a screen `n`
    /// glassfuls tall, or, asked again for the height it has, the glass's
    /// alignment turns to the next. A card says the height and alignment. A
    /// tmux window's size is tmux's, so there it only says so.
    fn screen_height(&mut self, n: usize) -> bool {
        let glass = self.well.term_size();
        let Some(row) = self.channels.current_mut() else {
            return false;
        };
        // A page the terminal paints itself (the picker's) has no program
        // to tell, and is laid out to the glass.
        if row.tmux.is_none() && matches!(row.session, ChannelSession::TmuxPane(_)) {
            return false;
        }
        let card = if row.tmux.is_some() {
            "tmux sets this window's height".to_string()
        } else {
            if n != row.height {
                row.height = n;
                if let Err(e) = row.session.well_resized(glass.taller(n)) {
                    log::error!("could not resize the pty: {e}");
                }
            } else if n > 1 {
                row.scroll.set_align(match row.scroll.align() {
                    Align::Cursor => Align::Bottom,
                    Align::Bottom => Align::Top,
                    Align::Top => Align::Cursor,
                });
            }
            match (row.height, row.scroll.align()) {
                (1, _) => "1×".to_string(),
                (h, Align::Cursor) => format!("{h}× · follows the cursor"),
                (h, Align::Bottom) => format!("{h}× · bottom"),
                (h, Align::Top) => format!("{h}× · top"),
            }
        };
        self.notice.raise(card, Instant::now());
        true
    }

    /// `Ctrl+Shift+Up`/`Down`: the glass a line over the screen and its
    /// scrollback, whatever the program has claimed of the wheel and the
    /// Shift keys.
    fn pan(&mut self, lines: i32) -> bool {
        let Some(row) = self.channels.current_mut() else {
            return false;
        };
        row.scroll.scroll(row.session.term_mut(), lines);
        self.refresh_hover();
        true
    }

    /// A window key, or the settings window, is the window host's to act on; the
    /// surface only asks.
    pub(super) fn ask_window_host(&self, event: WindowHostEvent) -> bool {
        let Some(proxy) = self.window_host_events.as_ref() else {
            return false;
        };
        if proxy.send_event(event).is_err() {
            log::debug!("the window host is gone; a request to it has nowhere to go");
        }
        true
    }
}

/// The text a key press produced, with **every** modifier applied.
///
/// `KeyEvent::text` is not that: on the X11/Wayland backend it is
/// `keysym_to_utf8_raw(keysym)`, the text of the keysym the layout resolved,
/// which for `Ctrl+C` is `"c"`: Control is not in it (winit
/// `platform_impl/linux/common/xkb/mod.rs:315-327`, and the trait below says so
/// outright: "Identical to `KeyEvent::text` but this is affected by Ctrl").
/// `text_with_all_modifiers` is `get_utf8_raw(keycode)` against the live xkb
/// state, so `Ctrl+C` is `"\x03"`.
///
/// The second is what reaches Konsole. On X11 that text comes from
/// `XLookupString`, which folds Control into the ASCII control range, and
/// Konsole's keytab binds no `Ctrl+<letter>` at all: `Ctrl+C` reaches the
/// emulation as the *text* of the event and nowhere else. Taking winit's plain
/// `text` here sent a literal `c` to the child for every `Ctrl+<letter>` the
/// keytab does not bind (no interrupt, no `Ctrl+D`, no readline bindings)
/// on local channels and, once the diversion existed, through `send-keys` to
/// tmux panes as well.
///
/// winit implements the trait on Windows, macOS, X11 and Wayland
/// (`platform/mod.rs:44-52`), which is every platform this appliance builds
/// for; a target without it would fail to compile here rather than quietly lose
/// its control keys.
pub(super) fn key_text(event: &winit::event::KeyEvent) -> Option<&str> {
    use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
    event.text_with_all_modifiers()
}

/// Prefer the typed symbol in binding lookup, but also recognise the
/// layout's comma and period keys when Shift changes their symbols.
pub(super) fn chord_key(event: &winit::event::KeyEvent, modifiers: ModifiersState) -> Key {
    use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
    if modifiers == (ModifiersState::CONTROL | ModifiersState::SHIFT) {
        let base = event.key_without_modifiers();
        if base == "," || base == "." {
            return base;
        }
    }
    number_row_digit(event.physical_key).unwrap_or_else(|| event.logical_key.clone())
}

/// The digit a number-row key is engraved with, for the digit chords.
fn number_row_digit(physical: PhysicalKey) -> Option<Key> {
    let digit = match physical {
        PhysicalKey::Code(KeyCode::Digit0) => "0",
        PhysicalKey::Code(KeyCode::Digit1) => "1",
        PhysicalKey::Code(KeyCode::Digit2) => "2",
        PhysicalKey::Code(KeyCode::Digit3) => "3",
        PhysicalKey::Code(KeyCode::Digit4) => "4",
        PhysicalKey::Code(KeyCode::Digit5) => "5",
        PhysicalKey::Code(KeyCode::Digit6) => "6",
        PhysicalKey::Code(KeyCode::Digit7) => "7",
        PhysicalKey::Code(KeyCode::Digit8) => "8",
        PhysicalKey::Code(KeyCode::Digit9) => "9",
        _ => return None,
    };
    Some(Key::Character(digit.into()))
}

/// winit's modifier state as the routing tables and the mouse encoder read
/// it.
pub(super) fn modifiers_from(modifiers: ModifiersState) -> Modifiers {
    Modifiers {
        shift: modifiers.shift_key(),
        control: modifiers.control_key(),
        alt: modifiers.alt_key(),
        meta: modifiers.super_key(),
    }
}
