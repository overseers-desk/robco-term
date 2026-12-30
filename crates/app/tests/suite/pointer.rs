//! The pointer path end to end, through the surface the binary runs.
//!
//! Every piece under here is already tested one crate down: the
//! distortion transform against its own closed-form math, the selection
//! arithmetic against Konsole's, the scroll policy against rio-vt's
//! display offset. What is not tested down there is that they are wired
//! to each other and to a real session, which is what these drive: a
//! scripted child writes a line, and then it is only presses, moves and
//! wheel notches in window pixels.
//!
//! No window and no display. `TerminalSurface::headless` is the same
//! surface minus the two things the pointer path never asks (how big the
//! window is, and what to draw), so this is an ordinary `cargo test`.

use std::time::{Duration, Instant};

use crate::osd_bank::cell as osd_cell;
use app::clipboard::Target;
use app::window_host::Surface;
use app::window::TerminalSurface;
use term::{CellSize, SessionConfig, Well};
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{MouseButton, MouseScrollDelta};
use winit::keyboard::{Key, ModifiersState, NamedKey};

const CELL_W: f64 = 9.0;
const CELL_H: f64 = 18.0;
const COLS: u32 = 80;

/// A child that writes a fixed screen and then holds the pty open, so
/// the grid is a function of the script and nothing else.
fn scripted(script: &str) -> SessionConfig {
    SessionConfig {
        program: Some("/bin/sh".to_string()),
        args: vec!["-c".to_string(), format!("{script}; sleep 10")],
        working_directory: None,
        env: vec![
            ("TERM".to_string(), "xterm-256color".to_string()),
            ("ENV".to_string(), String::new()),
        ],
        scrollback: 1000,
        grapheme_clustering: false,
        rate: None,
    }
}

fn surface(script: &str, rows: u32) -> TerminalSurface {
    let well = Well::new(
        COLS * CELL_W as u32,
        rows * CELL_H as u32,
        1.0,
        CellSize::new(CELL_W as f32, CELL_H as f32),
    );
    let mut surface = TerminalSurface::headless(&scripted(script), well);
    surface.set_config(crate::flat_glass());
    surface
}

/// The middle of a cell, in window pixels: what the window host would hand the
/// surface if the pointer were there.
fn at(column: u32, row: u32) -> PhysicalPosition<f64> {
    PhysicalPosition::new(
        f64::from(column) * CELL_W + CELL_W / 2.0,
        f64::from(row) * CELL_H + CELL_H / 2.0,
    )
}

/// Pump until the screen says `text`, or fail with what it did say.
fn wait_for_screen(surface: &mut TerminalSurface, text: &str) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        surface.pump();
        if surface.viewport_text().iter().any(|l| l.contains(text)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!(
        "timed out waiting for {text:?}\n--- screen ---\n{}",
        surface.viewport_text().join("\n")
    );
}

fn none() -> ModifiersState {
    ModifiersState::empty()
}

/// Let a wheel glide arrive: tick the surface, as the window host's loop would,
/// until the view stops moving. A notch sets the view gliding over
/// `term::viewport::WHEEL_GLIDE`; the offset it settles on is the one the
/// notch asked for.
fn settle(surface: &mut TerminalSurface) {
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        surface.tick();
        if !surface.is_gliding() {
            return;
        }
        assert!(Instant::now() < deadline, "the wheel glide never arrived");
        std::thread::sleep(Duration::from_millis(4));
    }
}

/// The whole gesture: press on the first cell of a line, drag across it,
/// let go. What comes back is what Konsole would have copied.
#[test]
fn press_drag_release_selects_the_dragged_run() {
    let mut surface = surface("printf 'hello world\\n'", 24);
    wait_for_screen(&mut surface, "hello world");

    surface.mouse_pressed(MouseButton::Left, at(0, 0), none());
    surface.cursor_moved(at(11, 0), none());
    surface.mouse_released(MouseButton::Left, at(11, 0), none());

    assert_eq!(surface.last_selection(), Some("hello world"));
}

/// Control with the left button is macOS's secondary click, so there the
/// same gesture never marks anything: the press goes where a right press
/// goes, which is the settings application, and the drag that follows has no
/// selection to extend. Everywhere else Control is just a modifier held over
/// an ordinary drag, and the run comes back joined.
///
/// Driven through the real `mouse_pressed`/`mouse_released` rather than the
/// routing table one crate down, because the substitution that makes the two
/// platforms differ lives here.
#[test]
fn a_control_drag_marks_nothing_on_macos_and_copies_a_run_elsewhere() {
    let mut surface = surface("printf 'hello world\\n'", 24);
    wait_for_screen(&mut surface, "hello world");

    let control = ModifiersState::CONTROL;
    surface.mouse_pressed(MouseButton::Left, at(0, 0), control);
    surface.cursor_moved(at(11, 0), control);
    surface.mouse_released(MouseButton::Left, at(11, 0), control);

    let expected = if cfg!(target_os = "macos") {
        None
    } else {
        Some("hello world")
    };
    assert_eq!(surface.last_selection(), expected);
}

/// A window that loses focus never sees the button come up, so the press
/// that was in the air is over: the ordinary press after it is ordinary at
/// both ends. Without the reset, the next release would go out as a right
/// one, on macOS where the substitution happens and nowhere else.
#[test]
fn a_press_interrupted_by_losing_focus_does_not_colour_the_next_one() {
    let mut surface = surface("printf 'hello world\\n'", 24);
    wait_for_screen(&mut surface, "hello world");

    // Away from the cell the drag below starts on: two presses on one cell
    // inside the double-click window are a double click, which is a different
    // gesture and not what this is about.
    surface.mouse_pressed(MouseButton::Left, at(20, 0), ModifiersState::CONTROL);
    surface.focus_changed(false);
    surface.focus_changed(true);

    surface.mouse_pressed(MouseButton::Left, at(0, 0), none());
    surface.cursor_moved(at(11, 0), none());
    surface.mouse_released(MouseButton::Left, at(11, 0), none());

    assert_eq!(surface.last_selection(), Some("hello world"));
}

/// A drag that stops short of the end of the word stops short in the
/// text too: the selection is the cells the pointer crossed, not the
/// word it started in.
#[test]
fn a_short_drag_selects_only_what_it_crossed() {
    let mut surface = surface("printf 'hello world\\n'", 24);
    wait_for_screen(&mut surface, "hello world");

    surface.mouse_pressed(MouseButton::Left, at(0, 0), none());
    surface.cursor_moved(at(5, 0), none());
    surface.mouse_released(MouseButton::Left, at(5, 0), none());

    assert_eq!(surface.last_selection(), Some("hello"));
}

/// A drag ends when the cells under the pointer change, and only then: a
/// relayout at the size already fitted, as a settings reload or a
/// compositor's configure brings, leaves it standing. The control is the
/// same drag with no relayout in it.
#[test]
fn a_drag_outlives_a_relayout_at_the_same_size() {
    let drag = |relayout_midway: bool| {
        let mut surface = surface("printf 'hello world\\n'", 24);
        wait_for_screen(&mut surface, "hello world");
        let size = PhysicalSize::new(COLS * CELL_W as u32, 24 * CELL_H as u32);
        surface.resized(size);
        surface.mouse_pressed(MouseButton::Left, at(1, 1), none());
        surface.cursor_moved(at(5, 1), none());
        if relayout_midway {
            surface.resized(size);
        }
        surface.cursor_moved(at(11, 1), none());
        surface.mouse_released(MouseButton::Left, at(11, 1), none());
        surface.last_selection().map(str::to_string)
    };
    let control = drag(false);
    assert!(control.is_some(), "the control drag selected nothing");
    assert_eq!(drag(true), control);
}

/// A press off the grid is the window's handle, not a mark: the drag that
/// follows moves the window and crosses no text. Headless there is no window
/// to move, so what is measured is the half that is the pointer path's own,
/// that nothing was selected.
#[test]
fn a_drag_begun_off_the_grid_marks_nothing() {
    let mut surface = surface("printf 'hello world\\n'", 24);
    wait_for_screen(&mut surface, "hello world");

    surface.mouse_pressed(MouseButton::Left, at(COLS + 1, 0), none());
    surface.cursor_moved(at(5, 0), none());
    surface.mouse_released(MouseButton::Left, at(5, 0), none());

    assert_eq!(surface.last_selection(), None);
}

/// Two presses on the same cell inside the double-click window take the
/// whole word, without a drag.
#[test]
fn a_double_click_takes_the_word_under_the_pointer() {
    let mut surface = surface("printf 'hello world\\n'", 24);
    wait_for_screen(&mut surface, "hello world");

    surface.mouse_pressed(MouseButton::Left, at(7, 0), none());
    surface.mouse_released(MouseButton::Left, at(7, 0), none());
    surface.mouse_pressed(MouseButton::Left, at(7, 0), none());

    assert_eq!(surface.last_selection(), Some("world"));
}

/// With no settings file behind the surface (`--default-settings`), the
/// config it was given is the one the glass is bent by, and a press is
/// un-bent by that same curvature: a double click off the glass's centre
/// takes the word the curved picture shows under the pointer, not the one
/// flat glass would have there.
#[test]
fn with_no_settings_file_a_press_is_un_bent_by_the_given_curvature() {
    let rows = 10;
    let mut surface = surface(
        "for r in A B C D E F G H; do for c in 0 1 2 3 4 5 6 7 8 9; do \
         printf '%s%sxyz ' $r $c; done; printf '\\n'; done",
        rows,
    );
    let mut cfg = crate::flat_glass();
    cfg.screen.screen_curvature = config::Config::default().screen.screen_curvature;
    surface.set_config(cfg.clone());
    wait_for_screen(&mut surface, "H9xyz");

    // Each word is five letters and a space, so a cell's column names its
    // word. The press is two rows down and six columns in, where the
    // curvature moves the cell under it a word to the left.
    let press = at(6, 2);
    let well = Well::new(
        COLS * CELL_W as u32,
        rows * CELL_H as u32,
        1.0,
        CellSize::new(CELL_W as f32, CELL_H as f32),
    );
    let params = app::settings::distortion_params(&cfg, &well, well.term_size());
    let bent = term::correct_distortion(press.x, press.y, &params);
    let (column, row) = ((bent.x / CELL_W) as usize, (bent.y / CELL_H) as usize);
    assert_ne!(column % 6, 5, "test setup: the press lands on a space");
    assert_ne!(column / 6, 1, "test setup: the curvature does not move the press off its word");
    let word = format!("{}{}xyz", ["A", "B", "C", "D", "E", "F", "G", "H"][row], column / 6);

    surface.mouse_pressed(MouseButton::Left, press, none());
    surface.mouse_released(MouseButton::Left, press, none());
    surface.mouse_pressed(MouseButton::Left, press, none());
    assert_eq!(surface.last_selection(), Some(word.as_str()));
}

/// One wheel notch sends the view three lines back into history, gliding
/// there over a few frames; once it arrives the rows on screen have moved
/// down by exactly that much.
#[test]
fn a_wheel_notch_scrolls_the_view_three_lines_back() {
    let mut surface = surface(
        "i=1; while [ $i -le 60 ]; do echo line$i; i=$((i+1)); done",
        10,
    );
    wait_for_screen(&mut surface, "line60");

    let before = surface.viewport_text();
    assert_eq!(surface.scroll_offset(), 0, "the view starts at the bottom");

    surface.mouse_wheel(MouseScrollDelta::LineDelta(0.0, 1.0), none());
    assert!(surface.is_gliding(), "a notch sets the view gliding");
    settle(&mut surface);

    let after = surface.viewport_text();
    assert_eq!(surface.scroll_offset(), 3, "one notch is three lines");
    assert_eq!(
        after[3], before[0],
        "the row that was at the top is three rows lower"
    );
    assert_ne!(after[0], before[0], "and something older is above it");
}

/// A program on the alternate screen has no history behind it, so the
/// wheel is the arrow keys there, which is how `man` and `less` move under
/// the same gesture that moves the view on the primary screen. The keytab
/// answers what an arrow is, so a program that asked for application cursor
/// keys gets those and one that did not gets the plain form.
#[test]
fn the_wheel_is_the_arrow_keys_on_the_alternate_screen() {
    let mut surface = surface("stty raw -echo; printf '\\033[?1049hREADY'; cat -v", 10);
    wait_for_screen(&mut surface, "READY");

    surface.mouse_wheel(MouseScrollDelta::LineDelta(0.0, 1.0), none());
    wait_for_screen(&mut surface, "^[[A^[[A^[[A");

    surface.mouse_wheel(MouseScrollDelta::LineDelta(0.0, -1.0), none());
    wait_for_screen(&mut surface, "^[[B^[[B^[[B");
}

/// Scrolling back down again returns to following the live output.
#[test]
fn scrolling_back_down_re_follows_the_output() {
    let mut surface = surface(
        "i=1; while [ $i -le 60 ]; do echo line$i; i=$((i+1)); done",
        10,
    );
    wait_for_screen(&mut surface, "line60");
    let bottom = surface.viewport_text();

    surface.mouse_wheel(MouseScrollDelta::LineDelta(0.0, 2.0), none());
    settle(&mut surface);
    assert_eq!(surface.scroll_offset(), 6);

    surface.mouse_wheel(MouseScrollDelta::LineDelta(0.0, -2.0), none());
    settle(&mut surface);
    assert_eq!(surface.scroll_offset(), 0);
    assert_eq!(surface.viewport_text(), bottom);
}

/// A trackpad's pixels move the view as they come, by fractions of a row:
/// half a cell up is half a row back, held as one line with the picture
/// shifted half a row; a point on the glass maps to the cell drawn under it.
#[test]
fn trackpad_pixels_scroll_the_view_by_fractions_of_a_row() {
    let mut surface = surface(
        "i=1; while [ $i -le 60 ]; do echo line$i; i=$((i+1)); done",
        10,
    );
    wait_for_screen(&mut surface, "line60");
    let bottom = surface.viewport_text();

    surface.mouse_wheel(
        MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, CELL_H / 2.0)),
        none(),
    );
    assert!(
        !surface.is_gliding(),
        "pixels move the view, they do not glide"
    );
    assert_eq!(surface.scroll_offset(), 1, "half a row back holds one line");
    let half = surface.viewport_text();
    assert_eq!(half[1], bottom[0], "one line held: the rows moved down one");

    // With the picture shifted up half a row, a press in the top half of a
    // cell lands on the line drawn there, which is the row below the
    // unshifted one: the selection says which text the pointer was over.
    surface.mouse_pressed(MouseButton::Left, at(0, 0), none());
    surface.cursor_moved(at(5, 0), none());
    surface.mouse_released(MouseButton::Left, at(5, 0), none());
    let picked = surface.last_selection().unwrap_or_default().to_string();
    assert_eq!(
        picked,
        half[1][..picked.len()],
        "selected on the row under the pointer"
    );

    surface.mouse_wheel(
        MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, -CELL_H / 2.0)),
        none(),
    );
    assert_eq!(surface.scroll_offset(), 0);
    assert_eq!(surface.viewport_text(), bottom);
}

/// While the picture is shifted the spare row under the last is on the
/// glass, and every gesture reaches it as it reaches any other row: a drag
/// along it marks that row and no other, and a link drawn on it is
/// underlined and opened.
#[test]
fn the_row_a_shifted_picture_brings_into_view_is_addressable() {
    let mut surface = surface(
        "i=1; while [ $i -le 60 ]; do echo line$i; i=$((i+1)); done; \
         printf 'see https://example.com now'",
        10,
    );
    wait_for_screen(&mut surface, "example.com");
    surface.mouse_wheel(
        MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, CELL_H / 2.0)),
        none(),
    );
    assert_eq!(surface.scroll_offset(), 1, "half a row back holds one line");
    // The bottom half-row of the grid's rectangle, which shows the top half
    // of the screen's last line.
    let spare = |column: u32| {
        PhysicalPosition::new(
            f64::from(column) * CELL_W + CELL_W / 2.0,
            10.0 * CELL_H - CELL_H / 4.0,
        )
    };

    surface.mouse_pressed(MouseButton::Left, spare(4), none());
    surface.cursor_moved(spare(10), none());
    surface.mouse_released(MouseButton::Left, spare(10), none());
    assert_eq!(surface.last_selection(), Some("https:"), "the drag left its row");

    surface.cursor_moved(spare(12), opening());
    assert_eq!(surface.hovered_link(), Some("https://example.com"));
    surface.mouse_pressed(MouseButton::Left, spare(14), opening());
    surface.mouse_released(MouseButton::Left, spare(14), opening());
    assert_eq!(surface.last_opened(), Some("https://example.com"));
}

/// A program that turned mouse reporting on owns the pointer: the click
/// goes down the pty as an SGR report instead of marking the screen.
///
/// The pty's own line discipline echoes what we write back to us, with
/// ESC rendered `^[`, so the report is visible on the screen it was
/// never meant to reach, which is exactly what makes it readable here
/// without a cooperating child.
#[test]
fn a_click_reaches_the_program_once_it_asks_for_the_mouse() {
    // DECSET 1000 (report clicks) and 1006 (SGR encoding).
    let mut surface = surface("printf '\\033[?1000h\\033[?1006h'; sleep 10", 24);
    // The modes arrive with the first bytes the child writes.
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline && !surface.terminal_uses_mouse() {
        surface.pump();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        surface.terminal_uses_mouse(),
        "the child never turned mouse reporting on"
    );

    surface.mouse_pressed(MouseButton::Left, at(4, 2), none());
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        surface.pump();
        let screen = surface.viewport_text().join("");
        if screen.contains("[<0;5;3M") {
            assert!(
                surface.last_selection().is_none(),
                "the click reported to the program must not also mark the screen"
            );
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!(
        "the SGR report never reached the pty\n--- screen ---\n{}",
        surface.viewport_text().join("\n")
    );
}

/// A shell that says `ready` and then reads a line at a time, echoing it in
/// brackets: what reached the pty, and where the line ended.
fn reader() -> &'static str {
    "printf 'hello world\\n'; while IFS= read -r l; do echo \"[$l]\"; done"
}

/// The whole primary-selection round trip: drag a run, middle-click, and the
/// run arrives at the child as typing. Nothing in between touches a display.
#[test]
fn a_middle_click_types_the_primary_selection_at_the_child() {
    let mut surface = surface(reader(), 24);
    wait_for_screen(&mut surface, "hello world");

    surface.mouse_pressed(MouseButton::Left, at(0, 0), none());
    surface.cursor_moved(at(5, 0), none());
    surface.mouse_released(MouseButton::Left, at(5, 0), none());
    assert_eq!(surface.last_selection(), Some("hello"));

    surface.mouse_pressed(MouseButton::Middle, at(0, 2), none());
    surface.key_input(&Key::Named(NamedKey::Enter), None, none());

    wait_for_screen(&mut surface, "[hello]");
}

/// Selecting fills the primary selection and leaves the clipboard where it
/// was. The two slots are the point of the pair, and a headless surface's
/// store is where both of them live.
#[test]
fn a_drag_writes_the_primary_selection_and_leaves_the_clipboard_alone() {
    let mut surface = surface("printf 'hello world\\n'", 24);
    wait_for_screen(&mut surface, "hello world");

    surface.mouse_pressed(MouseButton::Left, at(0, 0), none());
    surface.cursor_moved(at(5, 0), none());
    surface.mouse_released(MouseButton::Left, at(5, 0), none());

    let store = surface.clipboard_store();
    assert_eq!(store.last(Target::Primary), Some("hello"));
    assert_eq!(
        store.last(Target::Clipboard),
        None,
        "a selection must not cost the user what they had copied"
    );
}

/// Three presses on one cell take the whole line, without a drag.
#[test]
fn a_triple_click_takes_the_whole_line() {
    let mut surface = surface("printf 'hello world\\n'", 24);
    wait_for_screen(&mut surface, "hello world");

    for _ in 0..3 {
        surface.mouse_pressed(MouseButton::Left, at(7, 0), none());
        surface.mouse_released(MouseButton::Left, at(7, 0), none());
    }

    assert_eq!(
        surface.last_selection(),
        Some("hello world\n"),
        "a whole line carries the line ending, so pasting it enters the command"
    );
}

/// A fourth press on the same cell is a new click, not a fourth stage: the
/// run restarts, and the drag that follows selects what it crossed.
#[test]
fn a_fourth_press_starts_a_fresh_selection() {
    let mut surface = surface("printf 'hello world\\n'", 24);
    wait_for_screen(&mut surface, "hello world");

    for _ in 0..3 {
        surface.mouse_pressed(MouseButton::Left, at(0, 0), none());
        surface.mouse_released(MouseButton::Left, at(0, 0), none());
    }
    assert_eq!(
        surface.last_selection(),
        Some("hello world\n"),
        "a whole line carries the line ending, so pasting it enters the command"
    );

    surface.mouse_pressed(MouseButton::Left, at(0, 0), none());
    surface.cursor_moved(at(5, 0), none());
    surface.mouse_released(MouseButton::Left, at(5, 0), none());

    assert_eq!(surface.last_selection(), Some("hello"));
}

/// A mark is a region of one grid and does not survive the glass turning to
/// another: `channel_changed` clears it with the switch, so the channel
/// visited never wears it and it is gone on the way back too. What the
/// drag copied is safe regardless: the release wrote it to the primary
/// selection, which the middle button pastes on any channel.
///
/// Read through `marked_range` rather than `last_selection`, which answers
/// off the clipboard and would say the same thing whether the mark was kept
/// or thrown away.
#[test]
fn a_mark_clears_with_the_switch_and_its_text_stays_on_primary() {
    let mut surface = surface("printf 'hello world\\n'", 24);
    wait_for_screen(&mut surface, "hello world");

    surface.mouse_pressed(MouseButton::Left, at(0, 0), none());
    surface.cursor_moved(at(11, 0), none());
    surface.mouse_released(MouseButton::Left, at(11, 0), none());
    assert!(surface.marked_range().is_some(), "the drag marked nothing");

    let ctrl_shift = ModifiersState::CONTROL.union(ModifiersState::SHIFT);
    surface.key_input(&Key::Character("T".into()), Some("T"), ctrl_shift);
    assert_eq!(
        surface.marked_range(),
        None,
        "the first channel's mark is showing over the second's grid"
    );

    surface.key_input(&Key::Named(NamedKey::PageUp), None, ModifiersState::CONTROL);
    assert_eq!(
        surface.marked_range(),
        None,
        "a mark does not survive the glass turning away and back"
    );
    assert_eq!(
        surface.last_selection(),
        Some("hello world"),
        "the copied text outlives the mark on the primary selection"
    );
}

/// The chord that opens a link: Command on macOS, Control everywhere else,
/// the same chord that joins lines on a drag.
fn opening() -> ModifiersState {
    if cfg!(target_os = "macos") {
        ModifiersState::SUPER
    } else {
        ModifiersState::CONTROL
    }
}

/// "see " is four columns, so the URL runs from column 4 to column 22.
const LINKED: &str = "printf 'see https://example.com now\\n'";

#[test]
fn a_chorded_click_on_a_url_opens_it_and_a_plain_click_does_not() {
    let mut surface = surface(LINKED, 24);
    wait_for_screen(&mut surface, "example.com");

    surface.mouse_pressed(MouseButton::Left, at(6, 0), none());
    surface.mouse_released(MouseButton::Left, at(6, 0), none());
    assert_eq!(surface.last_opened(), None, "a plain click followed the link");

    // Another cell of the same link, so this is a fresh click and not the
    // second press of a double.
    surface.mouse_pressed(MouseButton::Left, at(12, 0), opening());
    surface.mouse_released(MouseButton::Left, at(12, 0), opening());
    assert_eq!(surface.last_opened(), Some("https://example.com"));
}

/// A link rewritten while the button is down is not the link released on.
#[test]
fn a_link_rewritten_under_a_held_press_is_not_opened() {
    let mut surface = surface(
        &format!("{LINKED}; read l; printf '\\033[1;1Hsee plain words in this line\\n'"),
        24,
    );
    wait_for_screen(&mut surface, "example.com");

    surface.mouse_pressed(MouseButton::Left, at(12, 0), opening());
    surface.write(b"\n");
    wait_for_screen(&mut surface, "plain words");
    surface.mouse_released(MouseButton::Left, at(12, 0), opening());
    assert_eq!(surface.last_opened(), None, "the release opened a link no longer there");
}

#[test]
fn a_chorded_press_that_drags_selects_the_link_and_opens_nothing() {
    let mut surface = surface(LINKED, 24);
    wait_for_screen(&mut surface, "example.com");

    surface.mouse_pressed(MouseButton::Left, at(4, 0), opening());
    surface.cursor_moved(at(23, 0), opening());
    surface.mouse_released(MouseButton::Left, at(23, 0), opening());
    assert_eq!(surface.last_opened(), None, "a drag followed the link");
    assert_eq!(surface.last_selection(), Some("https://example.com"));
}

/// A resize ends the gesture in hand, as a switch and a lost focus do: the
/// cells it was made over are other cells at the new geometry, so the drag
/// marks nothing more and the link pressed opens on no release.
#[test]
fn a_resize_ends_the_gesture_in_hand() {
    let mut surface = surface(LINKED, 24);
    wait_for_screen(&mut surface, "example.com");
    let narrower = PhysicalSize::new(60 * CELL_W as u32, 24 * CELL_H as u32);
    let wider = PhysicalSize::new(COLS * CELL_W as u32, 24 * CELL_H as u32);

    surface.mouse_pressed(MouseButton::Left, at(4, 0), none());
    surface.resized(narrower);
    surface.cursor_moved(at(23, 0), none());
    surface.mouse_released(MouseButton::Left, at(23, 0), none());
    assert_eq!(surface.last_selection(), None, "the drag went on across the resize");

    surface.mouse_pressed(MouseButton::Left, at(12, 0), opening());
    surface.resized(wider);
    surface.mouse_released(MouseButton::Left, at(12, 0), opening());
    assert_eq!(surface.last_opened(), None, "a press made before the resize opened a link");
}

#[test]
fn the_link_under_the_pointer_follows_the_chord_and_leaves_with_the_view() {
    let mut surface = surface(LINKED, 24);
    wait_for_screen(&mut surface, "example.com");

    surface.cursor_moved(at(10, 0), none());
    assert_eq!(surface.hovered_link(), None, "no chord, no underline");
    surface.cursor_moved(at(11, 0), opening());
    assert_eq!(surface.hovered_link(), Some("https://example.com"));

    // The chord let go, and pressed again, without the pointer moving.
    surface.modifiers_changed(none());
    assert_eq!(surface.hovered_link(), None);
    surface.modifiers_changed(opening());
    assert_eq!(surface.hovered_link(), Some("https://example.com"));

    surface.focus_changed(false);
    assert_eq!(surface.hovered_link(), None, "focus lost");
    surface.cursor_moved(at(13, 0), opening());
    assert_eq!(surface.hovered_link(), Some("https://example.com"));
    surface.cursor_left();
    assert_eq!(surface.hovered_link(), None, "the pointer left the window");
    // A chord pressed while the pointer is elsewhere raises nothing here.
    surface.modifiers_changed(opening());
    assert_eq!(surface.hovered_link(), None);
}

/// Forty lines with a link on the thirty-sixth: on a glass of ten rows, at
/// the bottom, the link is on row 4, and a notch back puts it on row 7.
const LINKED_IN_HISTORY: &str = "i=1; while [ $i -le 40 ]; do \
    if [ $i -eq 36 ]; then echo 'see https://example.com now'; else echo line$i; fi; \
    i=$((i+1)); done";

/// The underline is on the text under the pointer as the glass shows it
/// now: the view moving under a pointer at rest takes the underline off a
/// link that left, and puts it on one that came, and the chord pressed after
/// the view moved asks about the text the pointer is over then.
#[test]
fn the_underline_follows_the_text_under_a_resting_pointer() {
    let mut surface = surface(LINKED_IN_HISTORY, 10);
    wait_for_screen(&mut surface, "line40");

    surface.cursor_moved(at(10, 4), none());
    surface.mouse_wheel(MouseScrollDelta::LineDelta(0.0, 1.0), none());
    settle(&mut surface);
    surface.modifiers_changed(opening());
    assert_eq!(
        surface.hovered_link(),
        None,
        "the chord underlined the link the pointer was over before the view moved"
    );
    surface.cursor_moved(at(10, 7), opening());
    assert_eq!(surface.hovered_link(), Some("https://example.com"));

    // The pointer held still with the chord down while the view moves.
    surface.mouse_wheel(MouseScrollDelta::LineDelta(0.0, -1.0), opening());
    settle(&mut surface);
    assert_eq!(surface.hovered_link(), None, "the link scrolled away, the underline stayed");
    surface.key_input(&Key::Named(NamedKey::ArrowUp), None, ModifiersState::SHIFT);
    surface.key_input(&Key::Named(NamedKey::ArrowUp), None, ModifiersState::SHIFT);
    surface.key_input(&Key::Named(NamedKey::ArrowUp), None, ModifiersState::SHIFT);
    assert_eq!(
        surface.hovered_link(),
        Some("https://example.com"),
        "the scroll keys brought the link back under the pointer"
    );
}

/// A program hears a wheel notch at the cell the pointer is on, whatever the
/// glass did since the pointer last moved: here the keyboard turned it to a
/// new channel, whose program asked for the mouse too.
#[test]
fn a_wheel_notch_after_a_keyboard_switch_is_reported_where_the_pointer_is() {
    // DECSET 1000 (report clicks) and 1006 (SGR encoding), on every channel.
    let mut surface = surface("printf '\\033[?1000h\\033[?1006h'; sleep 10", 24);
    surface.cursor_moved(at(4, 2), none());

    let ctrl_shift = ModifiersState::CONTROL.union(ModifiersState::SHIFT);
    surface.key_input(&Key::Character("T".into()), Some("T"), ctrl_shift);
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline && !surface.terminal_uses_mouse() {
        surface.pump();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(surface.terminal_uses_mouse(), "the new channel never asked for the mouse");

    // Wheel up is button 64; the pty's echo shows the report on the screen.
    surface.mouse_wheel(MouseScrollDelta::LineDelta(0.0, 1.0), none());
    wait_for_screen(&mut surface, "[<64;5;3M");
}

#[test]
fn an_osc8_hyperlink_opens_its_uri_and_not_its_text() {
    let mut surface = surface(
        "printf '\\033]8;;https://example.org\\aclick me\\033]8;;\\a\\n'",
        24,
    );
    wait_for_screen(&mut surface, "click me");

    surface.cursor_moved(at(2, 0), opening());
    assert_eq!(surface.hovered_link(), Some("https://example.org"));
    surface.mouse_pressed(MouseButton::Left, at(2, 0), opening());
    surface.mouse_released(MouseButton::Left, at(2, 0), opening());
    assert_eq!(surface.last_opened(), Some("https://example.org"));
}

#[test]
fn link_clicks_stay_local_while_the_program_tracks_the_mouse() {
    let mut surface = surface(
        "printf '\\033[?1000h\\033[?1006h\\033]8;;https://example.org\\aclick me\\033]8;;\\a\\n'; sleep 10",
        24,
    );
    wait_for_screen(&mut surface, "click me");
    assert!(surface.terminal_uses_mouse());
    surface.mouse_pressed(MouseButton::Left, at(2, 0), opening());
    surface.mouse_released(MouseButton::Left, at(2, 0), opening());
    assert_eq!(surface.last_opened(), Some("https://example.org"));

    // The next ordinary click is echoed by the pty after any leaked reports.
    surface.mouse_pressed(MouseButton::Left, at(4, 2), none());
    wait_for_screen(&mut surface, "[<0;5;3M");
    assert_eq!(surface.viewport_text().join("").matches("[<").count(), 1);
}

#[test]
fn chassis_clicks_and_wheel_stay_local_even_when_released_over_the_grid() {
    let mut surface = surface("printf '\\033[?1000h\\033[?1006hready'", 24);
    wait_for_screen(&mut surface, "ready");
    surface.set_chassis(chassis::Chassis::from_config(&config::Config::default(), 720.0, 432.0));
    let outside = crate::channel_bank::strip_key(&surface, 0);
    surface.cursor_moved(outside, none());
    surface.mouse_wheel(MouseScrollDelta::LineDelta(0.0, 1.0), none());
    for button in [MouseButton::Right, MouseButton::Middle, MouseButton::Left] {
        surface.mouse_pressed(button, outside, none());
        surface.mouse_released(button, at(50, 2), none());
    }

    surface.set_chassis(None);
    surface.raise_osd_bank();
    assert!(surface.osd_state().is_up());
    surface.mouse_pressed(MouseButton::Right, osd_cell(4, 2), none());
    surface.toggle_bank_fold();
    surface.mouse_released(MouseButton::Right, osd_cell(4, 2), none());

    // The pty echoes this complete click after any stray reports.
    surface.mouse_pressed(MouseButton::Right, osd_cell(4, 2), none());
    surface.mouse_released(MouseButton::Right, osd_cell(4, 2), none());
    wait_for_screen(&mut surface, "[<2;5;3m");
    let screen = surface.viewport_text().join("");
    assert_eq!(screen.matches("[<").count(), 2, "{screen}");
}

#[test]
fn raising_the_osd_takes_a_held_link_and_its_hover_off_the_grid() {
    let mut surface = surface(
        "printf '\\033]8;;https://example.org\\aclick me\\033]8;;\\a\\n'",
        24,
    );
    surface.set_chassis(None);
    wait_for_screen(&mut surface, "click me");
    surface.cursor_moved(osd_cell(2, 0), opening());
    assert_eq!(surface.hovered_link(), Some("https://example.org"));
    surface.mouse_pressed(MouseButton::Left, osd_cell(2, 0), opening());
    surface.toggle_bank_fold();
    assert!(surface.osd_state().is_up());
    assert_eq!(surface.hovered_link(), None);
    surface.cursor_moved(osd_cell(5, 0), opening());
    surface.mouse_released(MouseButton::Left, osd_cell(2, 0), opening());
    assert_eq!(surface.last_opened(), None);
    assert_eq!(surface.last_selection(), None);
}

#[test]
fn compact_rows_keep_selection_and_ime_on_the_drawn_line() {
    let mut surface = surface("printf 'first\\n--\\n   \\nhello world'", 6);
    let mut cfg = crate::flat_glass();
    cfg.general.compact_rows = true;
    surface.set_config(cfg);
    wait_for_screen(&mut surface, "hello world");
    surface.tick();
    let (pos, size) = surface.ime_cursor_area().unwrap();
    assert_eq!((pos.y, size.height), (2.0 * CELL_H, CELL_H));
    surface.mouse_pressed(MouseButton::Left, at(0, 2), none());
    surface.cursor_moved(at(11, 2), none());
    surface.mouse_released(MouseButton::Left, at(11, 2), none());
    assert_eq!(surface.last_selection(), Some("hello world"));
}

#[test]
fn compact_history_is_selectable_while_the_program_tracks_mouse_clicks() {
    let mut surface = surface(
        "printf 'history\\n--\\nline\\n   \\ntext\\nmore\\nend\\033[?1000h\\033[?1006h'",
        6,
    );
    wait_for_screen(&mut surface, "end");
    let mut cfg = crate::flat_glass();
    cfg.general.compact_rows = true;
    surface.set_config(cfg);
    surface.tick();
    assert!(surface.terminal_uses_mouse());
    assert_eq!(surface.scroll_offset(), 0);
    surface.mouse_pressed(MouseButton::Left, at(0, 0), none());
    surface.cursor_moved(at(7, 0), none());
    surface.mouse_released(MouseButton::Left, at(7, 0), none());
    assert_eq!(surface.last_selection(), Some("history"));
}
