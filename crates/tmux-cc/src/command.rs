//! The commands a control client sends, and the quoting they need.
//!
//! # The set
//!
//! One variant per command, and no way to say anything else: a control client
//! is not a shell, and the closed set is what lets every reply be paired with
//! a known question.
//!
//! `resize-window` is deliberately absent: it sizes a window for every client,
//! while `refresh-client -C` speaks for this client alone, for its whole
//! screen or for one window (the client-size law in `app::channels`).
//!
//! # Quoting, measured against tmux 3.5a's own lexer
//!
//! A command line written to a control client's stdin is lexed by tmux, not by
//! a shell, and the rules were read off the server rather than the manual
//! (`tests/transcripts/09-quoting.txt`):
//!
//! * `#` **starts a comment**, anywhere on the line. `display-message -p
//!   #{host_short}` is not an error: the argument silently vanishes and tmux
//!   prints its default status line instead. This is why every format string
//!   is quoted, and why an unquoted one fails so quietly.
//! * Inside double quotes, `\"` is a quote, `\\` is a backslash, and
//!   `${VAR}` **is expanded** from tmux's environment. `#{...}` is untouched by
//!   the lexer and expanded later by the command itself.
//! * Single quotes suppress `$` expansion and backslash escapes, but **not**
//!   `#{...}`: format expansion happens in the command, after lexing.
//!   `'#{host_short}'` still expands.
//! * `;` inside quotes is literal; bare, it separates commands.
//!
//! So [`quote_format`] protects the quote, the backslash and the dollar and
//! leaves `#` alone, which is the whole point of quoting a format. Free user
//! text needs no quoting at all: the one command that carries it, `send-keys`,
//! carries it as hex ([`escape::hex_arguments`](crate::escape::hex_arguments)).
//!
//! # Replies
//!
//! A command that asks tmux a question names its answer's shape in a format
//! string, and the parser that reads one line of that answer sits beside the
//! format, at the bottom of this file: a field added to a format is a field
//! the parser beside it must read. A line that does not read as its format is
//! a [`ReplyError`] the host can say out loud, never a line quietly skipped.

use std::fmt;

use crate::escape::hex_arguments;
use crate::ids::{PaneId, SessionId, WindowId};

/// One command per chunk keeps a large paste from building one huge line.
pub const SEND_KEYS_CHUNK: usize = 256;

/// The window user option holding the slot a window's channel stands on.
/// It lives in the tmux server beside the window, so a bank arranged here
/// comes back arranged at the next attach, from whichever machine, and goes
/// when the window goes.
pub const CHANNEL_OPTION: &str = "@robco-term-channel";

/// One line of the control protocol, going out.
///
/// Every variant is exactly one wire line and therefore exactly one reply
/// block. That one-to-one is what the codec's pairing queue rests on, so a
/// command that would need two lines (a paste larger than
/// [`SEND_KEYS_CHUNK`]) is built as several variants by
/// [`Command::send_keys`] rather than as one variant that expands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// The server in one reply line: its socket, its pid, the session this
    /// client is attached to, and the host name the appliance titles the
    /// gateway with.
    Server,

    /// Every session on the server, one line each: id and name.
    ListSessions,

    /// The pane listing shared by the bootstrap and the `%window-add`
    /// re-query: one line per pane, across every window of the session, with
    /// the size tmux gave the pane and the window's [`CHANNEL_OPTION`], empty
    /// where none is set.
    ListPanes,

    /// The window listing behind the rename sweep.
    ListWindows,

    /// One window's panes, which is active and how big each is: the
    /// `%layout-change` re-query.
    ListWindowPanes(WindowId),

    /// A pane's screen and up to `history` lines of scrollback above it.
    /// `-p` to stdout, `-e` with escape sequences, `-q` quiet, `-J` joining
    /// wrapped lines.
    CapturePane { pane: PaneId, history: usize },

    /// Where that pane's cursor stands, and how tall the pane is. The height
    /// is asked for because a capture ends on the pane's bottom row, so the
    /// cursor is walked up from there rather than addressed absolutely.
    CursorPosition(PaneId),

    /// Keystrokes into a pane as hex bytes. Build with
    /// [`Command::send_keys`], which chunks.
    SendKeys { pane: PaneId, bytes: Vec<u8> },

    /// Another window in this session. The reply is its id, which is how
    /// this client tells the window it asked for from one another client or
    /// a hook made meanwhile; the window itself arrives later, as
    /// `%window-add`.
    NewWindow,

    /// Close a window. Its channel goes when the close notification lands,
    /// not here.
    KillWindow(WindowId),

    /// Make a window's next pane its active one, wrapping after the last, as
    /// tmux's own `C-b o` does.
    NextPane(WindowId),

    /// Ask tmux to let this client go. Teardown follows on `%exit`.
    DetachClient,

    /// Record the slot a window's channel stands on, as its
    /// [`CHANNEL_OPTION`].
    SetChannel { window: WindowId, channel: u32 },

    /// The client-size law: tell tmux how big this client's screen is. tmux
    /// sizes the windows this client creates from it.
    ClientSize { columns: u16, rows: u16 },

    /// This client's size for one window. tmux caps the window at it,
    /// whichever client its `window-size` rule follows.
    WindowSize {
        window: WindowId,
        columns: u16,
        rows: u16,
    },
}

impl Command {
    /// Split a keystroke or paste into as many `send-keys` lines as it takes.
    ///
    /// Empty input is no commands, not one empty command: `send-keys -H -t %1`
    /// with no bytes is a valid tmux command that does nothing, and a reply
    /// block for it would be a pending entry bought for nothing.
    pub fn send_keys(pane: &PaneId, bytes: &[u8]) -> Vec<Command> {
        bytes
            .chunks(SEND_KEYS_CHUNK)
            .map(|chunk| Command::SendKeys {
                pane: pane.clone(),
                bytes: chunk.to_vec(),
            })
            .collect()
    }

    /// The command as tmux reads it, without its terminating newline.
    pub fn to_wire(&self) -> String {
        match self {
            Command::Server => format!("display-message -p {}", quote_format(SERVER_FORMAT)),
            Command::ListSessions => {
                format!("list-sessions -F {}", quote_format(SESSION_FORMAT))
            }
            Command::ListPanes => format!("list-panes -s -F {}", quote_format(PANE_FORMAT)),
            Command::ListWindows => format!("list-windows -F {}", quote_format(WINDOW_FORMAT)),
            Command::ListWindowPanes(window) => format!(
                "list-panes -t {} -F {}",
                window,
                quote_format(LAYOUT_FORMAT)
            ),
            Command::CapturePane { pane, history } => {
                // `-S -N` counts backwards from the top of the screen, so the
                // sign is part of the number and not a flag.
                format!("capture-pane -peqJ -t {pane} -S -{history}")
            }
            Command::CursorPosition(pane) => format!(
                "display-message -p -t {} {}",
                pane,
                quote_format(CURSOR_FORMAT)
            ),
            Command::SendKeys { pane, bytes } => {
                format!("send-keys -H -t {}{}", pane, hex_arguments(bytes))
            }
            Command::NewWindow => format!("new-window -P -F {}", quote_format(NEW_WINDOW_FORMAT)),
            Command::KillWindow(window) => format!("kill-window -t {window}"),
            Command::NextPane(window) => format!("select-pane -t {window}.+"),
            Command::DetachClient => "detach-client".to_string(),
            Command::SetChannel { window, channel } => {
                format!("set-option -w -t {window} {CHANNEL_OPTION} {channel}")
            }
            Command::ClientSize { columns, rows } => {
                format!("refresh-client -C {columns}x{rows}")
            }
            Command::WindowSize {
                window,
                columns,
                rows,
            } => format!("refresh-client -C {window}:{columns}x{rows}"),
        }
    }
}

/// Wrap a tmux format string so the lexer hands it over whole.
///
/// Double quotes, because a format has to keep its `#{...}` live and double
/// quotes are what tmux's lexer passes `#` through unread. The quote, the
/// backslash and the dollar are escaped, in that order of concern: the first
/// two would end or corrupt the argument, and the third would be substituted
/// from the server's environment (`${VAR}` expands inside double quotes --
/// measured, not documented).
pub fn quote_format(format: &str) -> String {
    let mut out = String::with_capacity(format.len() + 2);
    out.push('"');
    for ch in format.chars() {
        if matches!(ch, '"' | '\\' | '$') {
            out.push('\\');
        }
        out.push(ch);
    }
    out.push('"');
    out
}

// ---- the replies, each read beside the format that asks for it ----------

/// A reply line that does not read as the format that asked for it: a field
/// missing, or one that does not parse.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplyError {
    /// The format the line was asked in.
    pub format: &'static str,
    pub line: String,
}

impl fmt::Display for ReplyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?} does not read as {:?}", self.line, self.format)
    }
}

impl std::error::Error for ReplyError {}

/// Read `line` with `read`, which answers `None` where the line is not
/// `format`'s.
fn reading<T>(
    format: &'static str,
    line: &str,
    read: impl FnOnce(&str) -> Option<T>,
) -> Result<T, ReplyError> {
    read(line).ok_or_else(|| ReplyError {
        format,
        line: line.to_string(),
    })
}

/// `0` or `1`, as tmux writes a flag.
fn flag(field: &str) -> Option<bool> {
    match field {
        "0" => Some(false),
        "1" => Some(true),
        _ => None,
    }
}

/// [`Command::Server`]: socket path, pid, the attached session's id, host name.
const SERVER_FORMAT: &str = "#{socket_path} #{pid} #{session_id} #{host_short}";

/// Read [`Command::Server`]'s line. Split from the right, because only the
/// socket can hold a space.
pub fn parse_server(line: &str) -> Result<(String, u32, SessionId, String), ReplyError> {
    reading(SERVER_FORMAT, line, |line| {
        let mut fields = line.trim().rsplitn(4, char::is_whitespace);
        let host = fields.next()?.to_string();
        let session = SessionId::parse(fields.next()?)?;
        let pid = fields.next()?.parse().ok()?;
        let socket = fields.next()?.to_string();
        (!socket.is_empty() && !host.is_empty()).then_some((socket, pid, session, host))
    })
}

/// [`Command::ListSessions`]: a session's id and its name.
const SESSION_FORMAT: &str = "#{session_id} #{session_name}";

/// Read one line of [`Command::ListSessions`]'s reply. The name is the
/// remainder and may hold spaces.
pub fn parse_session(line: &str) -> Result<(SessionId, String), ReplyError> {
    reading(SESSION_FORMAT, line, |line| {
        let (id, name) = line.split_once(' ')?;
        Some((SessionId::parse(id)?, name.to_string()))
    })
}

/// [`Command::ListPanes`]: a pane, its window, whether it is the window's
/// active pane, its size, and the window's slot and name.
const PANE_FORMAT: &str = "#{window_id} #{pane_id} #{pane_active} #{pane_width} #{pane_height} \
                           #{@robco-term-channel} #{window_name}";

/// One line of [`Command::ListPanes`]'s reply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListedPane {
    pub window: WindowId,
    pub pane: PaneId,
    /// The pane the window shows.
    pub active: bool,
    pub columns: u16,
    pub rows: u16,
    /// The window's [`CHANNEL_OPTION`]: `None` where tmux holds none, or
    /// holds something that is not a number.
    pub channel: Option<u32>,
    /// Format output, raw on the wire: only a notification's names are
    /// `vis(3)`-escaped.
    pub name: String,
}

/// Read one line of [`Command::ListPanes`]'s reply. The fields are split at
/// single spaces, because an unset channel is an empty field between two of
/// them, and the name is the remainder and may hold spaces.
pub fn parse_pane(line: &str) -> Result<ListedPane, ReplyError> {
    reading(PANE_FORMAT, line, |line| {
        let fields: Vec<&str> = line.splitn(7, ' ').collect();
        let [window, pane, active, columns, rows, channel, name] = fields[..] else {
            return None;
        };
        Some(ListedPane {
            window: WindowId::parse(window)?,
            pane: PaneId::parse(pane)?,
            active: flag(active)?,
            columns: columns.parse().ok()?,
            rows: rows.parse().ok()?,
            channel: channel.parse().ok(),
            name: name.to_string(),
        })
    })
}

/// [`Command::ListWindows`]: a window's id and its name.
const WINDOW_FORMAT: &str = "#{window_id} #{window_name}";

/// Read one line of [`Command::ListWindows`]'s reply. The name is the
/// remainder and may hold spaces.
pub fn parse_window(line: &str) -> Result<(WindowId, String), ReplyError> {
    reading(WINDOW_FORMAT, line, |line| {
        let (id, name) = line.split_once(' ')?;
        Some((WindowId::parse(id)?, name.to_string()))
    })
}

/// [`Command::ListWindowPanes`]: a pane of the window, whether it is the
/// active one, and its size.
const LAYOUT_FORMAT: &str = "#{pane_id} #{pane_active} #{pane_width} #{pane_height}";

/// One line of [`Command::ListWindowPanes`]'s reply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaidOutPane {
    pub pane: PaneId,
    /// The pane the window shows.
    pub active: bool,
    pub columns: u16,
    pub rows: u16,
}

/// Read one line of [`Command::ListWindowPanes`]'s reply.
pub fn parse_layout_pane(line: &str) -> Result<LaidOutPane, ReplyError> {
    reading(LAYOUT_FORMAT, line, |line| {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let [pane, active, columns, rows] = fields[..] else {
            return None;
        };
        Some(LaidOutPane {
            pane: PaneId::parse(pane)?,
            active: flag(active)?,
            columns: columns.parse().ok()?,
            rows: rows.parse().ok()?,
        })
    })
}

/// [`Command::NewWindow`]: the new window's id.
const NEW_WINDOW_FORMAT: &str = "#{window_id}";

/// Read [`Command::NewWindow`]'s line.
pub fn parse_new_window(line: &str) -> Result<WindowId, ReplyError> {
    reading(NEW_WINDOW_FORMAT, line, |line| WindowId::parse(line.trim()))
}

/// [`Command::CursorPosition`]: the cursor's column and row, and the pane's
/// height.
const CURSOR_FORMAT: &str = "#{cursor_x} #{cursor_y} #{pane_height}";

/// [`Command::CursorPosition`]'s answer, zero-based.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cursor {
    pub x: u16,
    pub y: u16,
    pub height: u16,
}

/// Read [`Command::CursorPosition`]'s line.
pub fn parse_cursor(line: &str) -> Result<Cursor, ReplyError> {
    reading(CURSOR_FORMAT, line, |line| {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let [x, y, height] = fields[..] else {
            return None;
        };
        Some(Cursor {
            x: x.parse().ok()?,
            y: y.parse().ok()?,
            height: height.parse().ok()?,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pane(n: &str) -> PaneId {
        PaneId::parse(n).unwrap()
    }

    #[test]
    fn the_bootstrap_pair_is_the_references_own_text() {
        assert_eq!(
            Command::Server.to_wire(),
            r##"display-message -p "#{socket_path} #{pid} #{session_id} #{host_short}""##
        );
        assert_eq!(
            Command::ListPanes.to_wire(),
            r##"list-panes -s -F "#{window_id} #{pane_id} #{pane_active} #{pane_width} #{pane_height} #{@robco-term-channel} #{window_name}""##
        );
        assert_eq!(
            Command::ListSessions.to_wire(),
            r##"list-sessions -F "#{session_id} #{session_name}""##
        );
    }

    #[test]
    fn the_rename_sweep_and_the_layout_requery() {
        assert_eq!(
            Command::ListWindows.to_wire(),
            r##"list-windows -F "#{window_id} #{window_name}""##
        );
        assert_eq!(
            Command::ListWindowPanes(WindowId::parse("@2").unwrap()).to_wire(),
            r##"list-panes -t @2 -F "#{pane_id} #{pane_active} #{pane_width} #{pane_height}""##
        );
    }

    #[test]
    fn the_attach_pair_carries_the_references_flags_and_the_callers_depth() {
        assert_eq!(
            Command::CapturePane {
                pane: pane("%5"),
                history: 10_000
            }
            .to_wire(),
            "capture-pane -peqJ -t %5 -S -10000"
        );
        assert_eq!(
            Command::CursorPosition(pane("%5")).to_wire(),
            r##"display-message -p -t %5 "#{cursor_x} #{cursor_y} #{pane_height}""##
        );
    }

    #[test]
    fn the_short_commands() {
        assert_eq!(Command::NewWindow.to_wire(), r##"new-window -P -F "#{window_id}""##);
        assert_eq!(Command::DetachClient.to_wire(), "detach-client");
        assert_eq!(
            Command::KillWindow(WindowId::parse("@7").unwrap()).to_wire(),
            "kill-window -t @7"
        );
        assert_eq!(
            Command::NextPane(WindowId::parse("@7").unwrap()).to_wire(),
            "select-pane -t @7.+"
        );
        assert_eq!(
            Command::SetChannel {
                window: WindowId::parse("@7").unwrap(),
                channel: 4
            }
            .to_wire(),
            "set-option -w -t @7 @robco-term-channel 4"
        );
        assert_eq!(
            Command::ClientSize {
                columns: 100,
                rows: 30
            }
            .to_wire(),
            "refresh-client -C 100x30"
        );
        assert_eq!(
            Command::WindowSize {
                window: WindowId::parse("@3").unwrap(),
                columns: 100,
                rows: 30
            }
            .to_wire(),
            "refresh-client -C @3:100x30"
        );
    }

    #[test]
    fn send_keys_is_hex_and_needs_no_quoting() {
        let cmds = Command::send_keys(&pane("%1"), b"a\"\\#\n");
        assert_eq!(cmds.len(), 1);
        assert_eq!(cmds[0].to_wire(), "send-keys -H -t %1 61 22 5c 23 0a");
    }

    #[test]
    fn a_paste_is_chunked_into_whole_commands() {
        let paste = vec![b'x'; SEND_KEYS_CHUNK * 2 + 1];
        let cmds = Command::send_keys(&pane("%1"), &paste);
        assert_eq!(cmds.len(), 3);
        // Every line is one command, so every line is one reply block.
        let bytes: usize = cmds
            .iter()
            .map(|c| match c {
                Command::SendKeys { bytes, .. } => bytes.len(),
                _ => 0,
            })
            .sum();
        assert_eq!(bytes, paste.len());
        assert_eq!(cmds[2].to_wire(), "send-keys -H -t %1 78");
    }

    #[test]
    fn nothing_to_send_is_no_command_at_all() {
        assert!(Command::send_keys(&pane("%1"), b"").is_empty());
    }

    #[test]
    fn quoting_protects_the_three_that_bite_and_spares_the_hash() {
        assert_eq!(quote_format("#{a} #{b}"), r##""#{a} #{b}""##);
        assert_eq!(quote_format(r#"a"b"#), r#""a\"b""#);
        assert_eq!(quote_format(r"a\b"), r#""a\\b""#);
        assert_eq!(quote_format("a${V}b"), r#""a\${V}b""#);
    }

    #[test]
    fn the_server_line_gives_up_its_four_fields() {
        let (socket, pid, session, host) =
            parse_server("/tmp/tmux-1000/default 4242 $0 workshop").unwrap();
        assert_eq!(socket, "/tmp/tmux-1000/default");
        assert_eq!(pid, 4242);
        assert_eq!(session.as_str(), "$0");
        assert_eq!(host, "workshop");
    }

    #[test]
    fn a_socket_path_may_hold_a_space() {
        let (socket, _, session, host) =
            parse_server("/tmp/my sockets/default 7 $12 host\n").unwrap();
        assert_eq!(socket, "/tmp/my sockets/default");
        assert_eq!(session.number(), 12);
        assert_eq!(host, "host");
    }

    #[test]
    fn a_line_that_is_not_four_fields_is_not_a_server() {
        assert!(parse_server("/tmp/s 4242 $0").is_err());
        assert!(parse_server("/tmp/s notapid $0 host").is_err());
        assert!(parse_server("/tmp/s 4242 @0 host").is_err());
        assert!(parse_server("").is_err());
    }

    #[test]
    fn a_pane_line_reads_every_field_its_format_asks_for() {
        assert_eq!(
            parse_pane("@1 %2 1 80 24 3 two words").unwrap(),
            ListedPane {
                window: WindowId::parse("@1").unwrap(),
                pane: pane("%2"),
                active: true,
                columns: 80,
                rows: 24,
                channel: Some(3),
                name: "two words".into(),
            }
        );
        // An unset channel is an empty field, and a name may be empty too.
        let unset = parse_pane("@1 %2 0 80 24  ").unwrap();
        assert_eq!((unset.active, unset.channel, unset.name.as_str()), (false, None, ""));
        // The slot is the format's own option.
        assert!(PANE_FORMAT.contains(&format!("#{{{CHANNEL_OPTION}}}")));
    }

    /// The line a format six fields long would answer: one field short,
    /// and an error that names the format and the line, not a skip.
    #[test]
    fn a_line_short_of_its_format_is_an_error_that_says_so() {
        let error = parse_pane("@1 %2 1 80 24 bash").unwrap_err();
        assert_eq!(error.format, PANE_FORMAT);
        let said = error.to_string();
        assert!(said.contains("@1 %2 1 80 24 bash") && said.contains("#{pane_active}"), "{said}");
        assert!(parse_pane("@1 %2 yes 80 24  bash").is_err(), "a flag is 0 or 1");
    }

    #[test]
    fn the_session_window_layout_and_cursor_lines() {
        assert_eq!(
            parse_session("$3 two three").unwrap(),
            (SessionId::parse("$3").unwrap(), "two three".to_string())
        );
        assert!(parse_session("$3").is_err());
        assert_eq!(
            parse_window("@0 vim").unwrap(),
            (WindowId::parse("@0").unwrap(), "vim".to_string())
        );
        assert!(parse_window("%0 vim").is_err());
        assert_eq!(
            parse_layout_pane("%2 1 100 15").unwrap(),
            LaidOutPane {
                pane: pane("%2"),
                active: true,
                columns: 100,
                rows: 15,
            }
        );
        assert!(parse_layout_pane("%2 1 100").is_err());
        assert!(parse_layout_pane("%2 1 100 15 extra").is_err());
        assert_eq!(
            parse_cursor("3 1 24").unwrap(),
            Cursor {
                x: 3,
                y: 1,
                height: 24
            }
        );
        assert!(parse_cursor("").is_err());
        assert_eq!(parse_new_window("@5").unwrap(), WindowId::parse("@5").unwrap());
        assert!(parse_new_window("%5").is_err());
    }
}
