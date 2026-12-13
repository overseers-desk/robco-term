//! `Ctrl+Shift+F` and the find line, end to end through the surface the
//! binary runs.
//!
//! The same harness as `clipboard_keys.rs`: a real `/bin/sh` on a real pty,
//! a headless `TerminalSurface`, and keys pushed in the way winit pushes
//! them. What is pinned is the whole of the feature from the outside --
//! that the chord raises the line rather than reaching the child, that the
//! query lands on the glass, that Enter and Shift+Enter walk the hits in
//! the scrollback's own coordinates, and that Escape takes both the line
//! and its mark away.

use std::time::{Duration, Instant};

use app::window::TerminalSurface;
use term::{CellSize, SessionConfig, Well};
use winit::keyboard::{Key, ModifiersState, NamedKey};

const CELL_W: f32 = 9.0;
const CELL_H: f32 = 18.0;
const WINDOW_W: u32 = 720;
const WINDOW_H: u32 = 400;

const CTRL_SHIFT: ModifiersState = ModifiersState::CONTROL.union(ModifiersState::SHIFT);
const NONE: ModifiersState = ModifiersState::empty();

/// Three lines with the same word on each, then a shell that reads lines
/// back inside brackets, so a key that reached the child says so on the
/// screen.
fn scripted() -> SessionConfig {
    SessionConfig {
        program: Some("/bin/sh".to_string()),
        args: vec![
            "-c".to_string(),
            "printf 'ping one\\nping two\\nping three\\n'; \
             while IFS= read -r l; do echo \"[$l]\"; done"
                .to_string(),
            String::new(),
        ],
        working_directory: None,
        env: vec![
            ("TERM".to_string(), "xterm-256color".to_string()),
            ("ENV".to_string(), String::new()),
        ],
        scrollback: 200,
        grapheme_clustering: false,
        rate: None,
    }
}

fn surface() -> TerminalSurface {
    let well = Well::new(WINDOW_W, WINDOW_H, 1.0, CellSize::new(CELL_W, CELL_H));
    TerminalSurface::headless(&scripted(), well)
}

fn wait_for(surface: &mut TerminalSurface, text: &str) -> String {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        surface.pump();
        if let Some(line) = surface.viewport_text().iter().find(|l| l.contains(text)) {
            return line.trim().to_string();
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!(
        "timed out waiting for {text:?}\n--- screen ---\n{}",
        surface.viewport_text().join("\n")
    );
}

fn character(surface: &mut TerminalSurface, c: &str, modifiers: ModifiersState) {
    surface.key_input(&Key::Character(c.into()), Some(c), modifiers);
}

fn typed(surface: &mut TerminalSurface, text: &str) {
    for c in text.chars() {
        character(surface, &c.to_string(), NONE);
    }
}

fn named(surface: &mut TerminalSurface, key: NamedKey, modifiers: ModifiersState) {
    surface.key_input(&Key::Named(key), None, modifiers);
}

fn screen(surface: &TerminalSurface) -> String {
    surface.viewport_text().join("\n")
}

#[test]
fn the_find_line_walks_the_hits_and_escape_takes_it_down() {
    let mut surface = surface();
    wait_for(&mut surface, "ping three");
    assert_eq!(surface.marked_range(), None, "nothing is marked yet");

    character(&mut surface, "F", CTRL_SHIFT);
    typed(&mut surface, "ping");
    assert_eq!(surface.find_query(), Some("ping"));
    assert!(
        screen(&surface).contains("Find: ping"),
        "the query is not on the glass\n{}",
        screen(&surface)
    );

    // Enter, from the caret as it stood when the line was raised. Every hit
    // is above that, so the walk wraps once and lands on the first line.
    named(&mut surface, NamedKey::Enter, NONE);
    let first = surface.marked_range().expect("Enter found nothing");
    assert_eq!((first.start, first.end), ((0, 0), (3, 0)));
    assert!(!first.block);

    // Shift+Enter goes the other way, and wraps the other way with it: back
    // past the first hit is the last one. The last one is the third line
    // and not the query on the find line, which is the floor's whole job.
    named(&mut surface, NamedKey::Enter, ModifiersState::SHIFT);
    let back = surface.marked_range().expect("Shift+Enter found nothing");
    assert_eq!((back.start, back.end), ((0, 2), (3, 2)));

    named(&mut surface, NamedKey::Enter, ModifiersState::SHIFT);
    let back = surface.marked_range().expect("and again");
    assert_eq!((back.start, back.end), ((0, 1), (3, 1)));

    named(&mut surface, NamedKey::Escape, NONE);
    assert_eq!(surface.find_query(), None, "the line is still standing");
    assert_eq!(
        surface.marked_range(),
        None,
        "the mark is still on the glass"
    );
}

/// The line takes every key while it stands, so leaving the channel it
/// stands on takes it down rather than stranding a mode on a screen nobody
/// is looking at. What was typed into it comes back with the next line.
#[test]
fn leaving_the_channel_takes_the_line_down_and_keeps_the_query() {
    let mut surface = surface();
    wait_for(&mut surface, "ping three");

    character(&mut surface, "F", CTRL_SHIFT);
    typed(&mut surface, "ping");
    assert_eq!(surface.find_query(), Some("ping"));

    character(&mut surface, "T", CTRL_SHIFT);
    assert_eq!(
        surface.find_query(),
        None,
        "the line followed the user to the new channel"
    );

    // And the new channel's own Escape is its own again, rather than being
    // swallowed by a line standing somewhere behind it.
    character(&mut surface, "F", CTRL_SHIFT);
    assert_eq!(
        surface.find_query(),
        Some("ping"),
        "the line opened empty rather than with the last query"
    );
    assert!(
        screen(&surface).contains("Find: ping"),
        "the remembered query is not on the glass\n{}",
        screen(&surface)
    );
    named(&mut surface, NamedKey::Escape, NONE);
    assert_eq!(surface.find_query(), None);
}

#[test]
fn a_query_that_is_not_there_marks_nothing() {
    let mut surface = surface();
    wait_for(&mut surface, "ping three");

    character(&mut surface, "F", CTRL_SHIFT);
    typed(&mut surface, "pong");
    named(&mut surface, NamedKey::Enter, NONE);

    assert_eq!(surface.marked_range(), None);
    assert_eq!(
        surface.find_query(),
        Some("pong"),
        "a miss leaves the line standing, to be corrected"
    );
}

/// The chord is the window's, so the child never sees it -- nor anything
/// typed into the line it raises.
#[test]
fn ctrl_shift_f_reaches_the_child_as_nothing() {
    let mut surface = surface();
    wait_for(&mut surface, "ping three");

    character(&mut surface, "a", NONE);
    character(&mut surface, "F", CTRL_SHIFT);
    typed(&mut surface, "ping");
    named(&mut surface, NamedKey::Enter, NONE);
    named(&mut surface, NamedKey::Escape, NONE);
    character(&mut surface, "b", NONE);
    named(&mut surface, NamedKey::Enter, NONE);

    assert_eq!(
        wait_for(&mut surface, "["),
        "[ab]",
        "the chord, the query or its Enter put something on the wire"
    );
}

/// With the scrollback ring full, output arriving while the line stands
/// evicts lines and renames every absolute line; the hit stays on its text.
#[test]
fn the_hit_stays_on_its_text_as_the_full_ring_evicts() {
    let config = SessionConfig {
        args: vec![
            "-c".to_string(),
            "i=1; while [ $i -le 60 ]; do echo fill-$i; i=$((i+1)); done; \
             echo 'ping target'; \
             while IFS= read -r l; do j=1; while [ $j -le 5 ]; do echo more-$j; j=$((j+1)); done; done"
                .to_string(),
        ],
        scrollback: 20,
        ..scripted()
    };
    let well = Well::new(WINDOW_W, WINDOW_H, 1.0, CellSize::new(CELL_W, CELL_H));
    let mut surface = TerminalSurface::headless(&config, well);
    wait_for(&mut surface, "ping target");

    character(&mut surface, "F", CTRL_SHIFT);
    typed(&mut surface, "target");
    named(&mut surface, NamedKey::Enter, NONE);
    let before = surface.marked_range().expect("Enter found nothing");
    let evicted = |s: &TerminalSurface| s.channels().session().unwrap().term().grid.lines_evicted();
    let evicted_before = evicted(&surface);

    surface.write(b"\n");
    wait_for(&mut surface, "more-5");
    let gone = evicted(&surface) - evicted_before;
    assert!(gone > 0, "the output evicted nothing; the ring was not full");

    let after = surface.marked_range().expect("the hit left the glass");
    assert_eq!(after.start.1, before.start.1 - gone as usize);
    let term = surface.channels().session().unwrap().term();
    let top = term.history_size() - term.grid.display_offset();
    let row = &surface.viewport_text()[after.start.1 - top];
    assert_eq!(&row[after.start.0..=after.end.0], "target", "the mark slid off its text");
}

/// A surface over a full ring of twenty lines, with "ping target" on the
/// glass and the cursor at the bottom, so every row the find line adds
/// evicts a line.
fn full_ring() -> TerminalSurface {
    let config = SessionConfig {
        args: vec![
            "-c".to_string(),
            "i=1; while [ $i -le 60 ]; do echo fill-$i; i=$((i+1)); done; \
             echo 'ping target'; \
             while IFS= read -r l; do echo \"[$l]\"; done"
                .to_string(),
        ],
        scrollback: 20,
        ..scripted()
    };
    let well = Well::new(WINDOW_W, WINDOW_H, 1.0, CellSize::new(CELL_W, CELL_H));
    let mut surface = TerminalSurface::headless(&config, well);
    wait_for(&mut surface, "ping target");
    surface
}

fn evicted(surface: &TerminalSurface) -> u64 {
    surface.channels().session().unwrap().term().grid.lines_evicted()
}

/// The find line's own echo scrolls the grid, and with the ring full each
/// row it adds evicts a line, though no output came from the program: the
/// floor follows, so a query found nowhere but on the find line is a miss.
#[test]
fn a_query_wrapping_onto_a_second_row_does_not_find_itself() {
    let mut surface = full_ring();
    character(&mut surface, "F", CTRL_SHIFT);
    let before = evicted(&surface);
    // "Find: " and seventy-six more fill the 80-column row and wrap.
    typed(&mut surface, &"q".repeat(76));
    assert!(evicted(&surface) > before, "the wrap evicted nothing");
    named(&mut surface, NamedKey::Enter, NONE);
    assert_eq!(surface.marked_range(), None, "the search found the find line");
}

/// The hit on the glass stays on its text while the find line's own echo
/// evicts lines under it.
#[test]
fn the_hit_stays_on_its_text_as_the_query_wraps() {
    let mut surface = full_ring();
    character(&mut surface, "F", CTRL_SHIFT);
    typed(&mut surface, "target");
    named(&mut surface, NamedKey::Enter, NONE);
    let hit = surface.marked_range().expect("Enter found nothing");
    let before = evicted(&surface);

    typed(&mut surface, &"q".repeat(70));
    let gone = evicted(&surface) - before;
    assert!(gone > 0, "the wrap evicted nothing");
    let after = surface.marked_range().expect("the hit left the glass");
    assert_eq!(after.start.1, hit.start.1 - gone as usize);
    let term = surface.channels().session().unwrap().term();
    let top = term.history_size() - term.grid.display_offset();
    let row = &surface.viewport_text()[after.start.1 - top];
    assert_eq!(&row[after.start.0..=after.end.0], "target", "the mark slid off its text");
}

/// A store gives the line's channel another number, and the line comes down
/// before it does: the newline that closes the line lands on its own
/// channel, not on the session the store leaves on the number it had.
#[test]
fn a_store_takes_the_line_down_on_its_own_channel() {
    let mut surface = surface();
    wait_for(&mut surface, "ping three");
    character(&mut surface, "T", CTRL_SHIFT);
    wait_for(&mut surface, "ping three");
    let cursor = |surface: &TerminalSurface, channel: u32| {
        let row = surface.channels().rows().iter().find(|r| r.channel() == channel);
        row.expect("an open slot").session.term().cursor().pos
    };
    let first = cursor(&surface, 1);

    character(&mut surface, "F", CTRL_SHIFT);
    named(&mut surface, NamedKey::ArrowLeft, CTRL_SHIFT);
    assert_eq!(surface.channels().current_channel(), 1, "the store landed");
    assert_eq!(surface.find_query(), None, "the line came down with the store");
    assert_eq!(
        cursor(&surface, 2),
        first,
        "the line's closing newline landed on the session it swapped with"
    );
}
