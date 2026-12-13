//! The two selections a terminal writes to, and the store that holds them.
//!
//! X11 and Wayland have had two of them since the beginning: CLIPBOARD, which
//! `Ctrl+Shift+C` fills and `Ctrl+Shift+V` reads, and PRIMARY, which filling
//! is what selecting text *is* and which the middle button pastes. Keeping
//! them apart is the whole point of the pair: a selection made to paste
//! somewhere with the middle button must not throw away what the user copied
//! ten minutes ago. gnome-terminal and Konsole both do it this way.
//!
//! macOS and Windows have one pasteboard and no PRIMARY. There the selection
//! is remembered here instead, so a middle click still pastes what this
//! window last selected while the pasteboard the rest of the machine shares
//! stays exactly where the user left it.
//!
//! Behind a window the store reaches the platform through rio-vt's
//! [`Clipboard`], of which the process has one: made from the event loop's
//! display above the windows and handed down to each, since on Wayland it
//! speaks over the application's own connection.
//!
//! A surface with no window ([`crate::window::TerminalSurface::headless`])
//! has no display to reach, so both targets are the in-memory slots. That is
//! also what a test reads.

use std::cell::RefCell;
use std::rc::Rc;

use term::rio_vt::clipboard::{Clipboard, ClipboardType};

/// Which of the two selections a copy or a paste means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// What `Ctrl+Shift+C` fills and `Ctrl+Shift+V` reads.
    Clipboard,
    /// What selecting fills and the middle button pastes.
    Primary,
}

/// Where the platform half of the store stands.
enum Backend {
    /// There is a display, and this is the process's clipboard on it.
    Platform(Rc<RefCell<Clipboard>>),
    /// There is not. The slots below are the whole store.
    Memory,
}

/// Both selections, and the platform handle behind them.
///
/// Every write lands in the in-memory slot as well as on the platform, so
/// `Ctrl+Shift+C` after a selection has something to copy without asking the
/// display for what this process just put there, and so a surface with no
/// display behaves the same way one slot at a time.
pub struct Store {
    backend: Backend,
    clipboard: Option<String>,
    primary: Option<String>,
}

impl Store {
    /// The store for a surface with a window on a display.
    pub fn platform(handle: Rc<RefCell<Clipboard>>) -> Self {
        Self {
            backend: Backend::Platform(handle),
            clipboard: None,
            primary: None,
        }
    }

    /// The store for a surface with no display to reach.
    pub fn memory() -> Self {
        Self {
            backend: Backend::Memory,
            clipboard: None,
            primary: None,
        }
    }

    /// What this process last wrote to `target`. The record a test reads, and
    /// what `Ctrl+Shift+C` copies after a selection.
    pub fn last(&self, target: Target) -> Option<&str> {
        match target {
            Target::Clipboard => self.clipboard.as_deref(),
            Target::Primary => self.primary.as_deref(),
        }
    }

    pub fn set(&mut self, target: Target, text: &str) {
        match target {
            Target::Clipboard => self.clipboard = Some(text.to_owned()),
            Target::Primary => self.primary = Some(text.to_owned()),
        }
        if let (Backend::Platform(handle), Some(ty)) = (&self.backend, platform_type(target)) {
            handle.borrow_mut().set(ty, text);
        }
    }

    pub fn get(&self, target: Target) -> String {
        match (&self.backend, platform_type(target)) {
            (Backend::Platform(handle), Some(ty)) => handle.borrow_mut().get(ty),
            // No display, or no PRIMARY on this platform: what this window
            // last wrote there is the answer.
            _ => self.last(target).unwrap_or_default().to_owned(),
        }
    }
}

/// The platform selection behind `target`. PRIMARY has one where
/// `crates/app/Cargo.toml` builds rio-vt with X11 and Wayland (the same cfg
/// as below); macOS and Windows have one pasteboard,
/// and writing a selection to it is the behaviour this pair exists to avoid,
/// so there the selection stays in the store's own slot.
fn platform_type(target: Target) -> Option<ClipboardType> {
    match target {
        Target::Clipboard => Some(ClipboardType::Clipboard),
        Target::Primary if cfg!(all(unix, not(target_os = "macos"))) => {
            Some(ClipboardType::Selection)
        }
        Target::Primary => None,
    }
}

/// The bytes a paste puts on the wire: what the clipboard held, shaped so
/// that the program on the other end reads it as one paste and cannot be
/// made to read part of it as a command.
///
/// Bracketed, the run is wrapped in DEC's markers (`\x1b[200~` ...
/// `\x1b[201~`) and `\x1b` and `\x03` come out of the middle first. Without
/// that, clipboard text carrying `\x1b[201~` closes the bracket early and
/// what follows arrives as typing; a shell then runs the rest of the line
/// on the newline after it. Unbracketed, a program cannot tell a paste from
/// typing at all, so the line endings become the `\r` the Enter key sends.
///
/// Pure and unit tested; a paste is expected to route its result through
/// this before writing to the pty.
pub fn bracket_paste(text: &str, bracketed_paste_enabled: bool) -> Vec<u8> {
    if !bracketed_paste_enabled {
        return text.replace("\r\n", "\r").replace('\n', "\r").into_bytes();
    }
    let filtered = text.replace(['\x1b', '\x03'], "");
    let mut out = Vec::with_capacity(filtered.len() + 12);
    out.extend_from_slice(b"\x1b[200~");
    out.extend_from_slice(filtered.as_bytes());
    out.extend_from_slice(b"\x1b[201~");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bracket_paste_disabled_passes_through() {
        assert_eq!(bracket_paste("hello", false), b"hello".to_vec());
    }

    #[test]
    fn bracket_paste_enabled_wraps() {
        assert_eq!(bracket_paste("hi", true), b"\x1b[200~hi\x1b[201~".to_vec());
    }

    #[test]
    fn bracket_paste_empty_string() {
        assert_eq!(bracket_paste("", true), b"\x1b[200~\x1b[201~".to_vec());
    }

    /// A pasted end marker must not be able to close the bracket: a copied
    /// web page could otherwise run a command.
    #[test]
    fn a_pasted_end_marker_cannot_close_the_bracket() {
        let out = bracket_paste("ls\x1b[201~\nrm -rf /\n", true);
        assert_eq!(
            out,
            b"\x1b[200~ls[201~\nrm -rf /\n\x1b[201~".to_vec(),
            "the pasted escape reached the program"
        );
    }

    #[test]
    fn unbracketed_line_endings_are_what_enter_sends() {
        assert_eq!(bracket_paste("one\ntwo\r\n", false), b"one\rtwo\r".to_vec());
    }

    /// The two targets are two slots, and writing one leaves the other
    /// standing: that separation is the whole reason the pair exists.
    #[test]
    fn the_two_targets_do_not_write_over_each_other() {
        let mut store = Store::memory();
        store.set(Target::Clipboard, "copied");
        store.set(Target::Primary, "selected");

        assert_eq!(store.get(Target::Clipboard), "copied");
        assert_eq!(store.get(Target::Primary), "selected");
        assert_eq!(store.last(Target::Clipboard), Some("copied"));
    }

    /// Nothing written yet reads as nothing, rather than as the other slot.
    #[test]
    fn an_unwritten_target_is_empty() {
        let mut store = Store::memory();
        store.set(Target::Primary, "selected");
        assert_eq!(store.get(Target::Clipboard), "");
        assert_eq!(store.last(Target::Clipboard), None);
    }
}
