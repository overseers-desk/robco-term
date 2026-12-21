//! The channel bank end to end through the surface the binary runs: the keys
//! that open, close and choose a channel, the digit chords that name one, and
//! the transient the tube gives when the choice lands.
//!
//! `app::channels`, `app::chord` and `app::bank` each pin their own state
//! machine with no window and no pty. What none of them can say is that the
//! three are wired to each other and to a real session: that `Ctrl+Shift+T`
//! reaches the model rather than the keytab, that a chord's slot is resolved
//! against the page the bank is showing, and that a switch triggers the degauss
//! the frame samples. These drive the whole path.
//!
//! Same harness as `keyboard_scroll.rs`: `TerminalSurface::headless` is the
//! surface with no swapchain, and `key_input` is `key_pressed` with winit's own
//! `KeyEvent` peeled off (that type cannot be built outside winit). One
//! addition: the surface is given a chassis, because the chord and the pager
//! live inside the bank, and a profile with no bank has neither.

use std::time::{Duration, Instant};

use app::window::TerminalSurface;
use chassis::Chassis;
use config::Config;
use term::{Align, CellSize, SessionConfig, Well};
use winit::dpi::PhysicalPosition;
use winit::event::MouseButton;
use winit::keyboard::{Key, ModifiersState, NamedKey};

pub(crate) const CELL_W: f32 = 9.0;
pub(crate) const CELL_H: f32 = 18.0;
/// Tall enough that the stock bank shows eleven rows, so two-digit keys (10 and
/// 11) exist on the page and a chord can actually be made to wait for a second
/// digit. `BankGeometry::rows_visible(673, 73)` on the annunciator over LED:
/// the 73 is the chassis's own pager off the bank's foot
/// (`Chassis::pager_height`), which is why the window is 73 px taller than
/// the row arithmetic alone would ask for.
pub(crate) const WINDOW_W: u32 = 720;
pub(crate) const WINDOW_H: u32 = 673;
pub(crate) const ROWS_ON_PAGE: u32 = 11;

/// The chord modifier, forked per platform.
#[cfg(target_os = "macos")]
pub(crate) const CHORD: ModifiersState = ModifiersState::SUPER;
#[cfg(not(target_os = "macos"))]
pub(crate) const CHORD: ModifiersState = ModifiersState::ALT;

const CTRL: ModifiersState = ModifiersState::CONTROL;
pub(crate) const CTRL_SHIFT: ModifiersState = ModifiersState::CONTROL.union(ModifiersState::SHIFT);

/// A shell that prints one line naming itself and then waits, so a channel can
/// be told from its neighbours by what is on its glass. `$$` is the shell's own
/// pid, which differs per channel without the harness having to give each one a
/// configuration of its own.
///
/// It waits by reading, and sets its window title from whatever it reads: that
/// is how [`the_window_title_is_the_channel_on_the_airs`] makes one channel
/// emit an OSC 0 without the others emitting one too. A channel nothing is
/// written to simply blocks in `read` for the life of the test.
pub(crate) fn scripted() -> SessionConfig {
    SessionConfig {
        program: Some("/bin/sh".to_string()),
        args: vec![
            "-c".to_string(),
            "echo channel-$$; while IFS= read -r t; do printf '\\033]0;%s\\007' \"$t\"; done"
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

fn surface_of_height(height: u32) -> TerminalSurface {
    let well = Well::new(WINDOW_W, height, 1.0, CellSize::new(CELL_W, CELL_H));
    let mut surface = TerminalSurface::headless(&scripted(), well);
    let cfg = Config::default();
    surface.set_chassis(Chassis::from_config(
        &cfg,
        f64::from(WINDOW_W),
        f64::from(height),
    ));
    surface
}

pub(crate) fn surface() -> TerminalSurface {
    let surface = surface_of_height(WINDOW_H);
    assert_eq!(
        surface.bank_strips().rows.len() as u32,
        ROWS_ON_PAGE,
        "the harness assumes an eleven-key page"
    );
    surface
}

/// Pump until the visible channel has printed its line, and answer it.
pub(crate) fn wait_for_prompt(surface: &mut TerminalSurface) -> String {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        surface.pump();
        if let Some(line) = surface
            .viewport_text()
            .iter()
            .find(|l| l.contains("channel-"))
        {
            return line.trim().to_string();
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!(
        "timed out waiting for a channel's own line\n--- screen ---\n{}",
        surface.viewport_text().join("\n")
    );
}

pub(crate) fn character(surface: &mut TerminalSurface, c: &str, modifiers: ModifiersState) {
    surface.key_input(&Key::Character(c.into()), Some(c), modifiers);
}

pub(crate) fn named(surface: &mut TerminalSurface, key: NamedKey, modifiers: ModifiersState) {
    surface.key_input(&Key::Named(key), None, modifiers);
}

/// The chord modifier coming up: what commits a waiting chord.
pub(crate) fn release_chord(surface: &mut TerminalSurface) {
    app::window_host::Surface::modifiers_changed(surface, ModifiersState::empty());
}

pub(crate) fn title(surface: &TerminalSurface) -> Option<String> {
    app::window_host::Surface::title(surface)
}

/// A point at each end of the pager, PREV then NEXT, on the
/// surface's own chassis: the bank it holds has been through the window's
/// fit, and the press lands on the appliance on screen. The harness runs at
/// a scale factor of 1, so these are physical pixels as they stand.
fn pager_keys(surface: &TerminalSurface) -> (PhysicalPosition<f64>, PhysicalPosition<f64>) {
    let chassis = surface.chassis().expect("the harness gave it a chassis");
    let bank = (chassis.layout().bank.width, chassis.layout().bank.height);
    let cfg = Config::default();
    let pager =
        chassis::furniture::pager_rect(chassis.geometry(), &chassis::chassis_metrics(cfg.chassis.name.drawn().unwrap()), bank);
    let y = pager.y + pager.height / 2.0;
    let at = |x: f64, direction: i32| {
        assert_eq!(
            chassis.pager_at(x, y),
            Some(direction),
            "the harness is pressing somewhere that is not a pager key"
        );
        PhysicalPosition::new(x, y)
    };
    (
        at(pager.x + pager.width / 6.0, -1),
        at(pager.x + pager.width * 5.0 / 6.0, 1),
    )
}

/// The button going down, which is the whole gesture as far as the bank's
/// keys are concerned: the strips and the pager both act on the press.
pub(crate) fn press(surface: &mut TerminalSurface, at: PhysicalPosition<f64>) {
    app::window_host::Surface::mouse_pressed(surface, MouseButton::Left, at, ModifiersState::empty());
}

/// Contract item 3: "`Ctrl+Shift+T` opens one more channel/tab" (`xtask
/// contract`).
#[test]
fn ctrl_shift_t_opens_a_second_channel_on_the_lowest_free_slot() {
    let mut surface = surface();
    let first = wait_for_prompt(&mut surface);
    assert_eq!(surface.channels().len(), 1);
    assert_eq!(surface.channels().current_channel(), 1);

    character(&mut surface, "t", CTRL_SHIFT);

    assert_eq!(
        surface.channels().len(),
        2,
        "Ctrl+Shift+T opened no channel"
    );
    assert_eq!(
        surface.channels().current_channel(),
        2,
        "the new channel takes the free slot above the one on the air, and the air with it"
    );
    let second = wait_for_prompt(&mut surface);
    assert_ne!(
        second, first,
        "the second channel is showing the first one's shell"
    );

    // The bank shows what the model holds: two lit keys and nine dark ones.
    let strips = surface.bank_strips();
    assert!(strips.rows[0].open && strips.rows[1].open);
    assert!(strips.rows[1].current && !strips.rows[0].current);
    assert!(strips.rows[2..].iter().all(|r| !r.open));
    assert_eq!(strips.rows[9].numeral, "10");

    // ...and it really is a separate pty, not a second view of one: turning
    // the knob back shows the first shell's own line again.
    named(&mut surface, NamedKey::PageUp, CTRL);
    assert_eq!(surface.channels().current_channel(), 1);
    assert_eq!(wait_for_prompt(&mut surface), first);
}

/// `Ctrl+PgUp`/`Ctrl+PgDown` walk the open slots of the current page, and
/// wrap.
#[test]
fn ctrl_page_keys_cycle_the_open_channels_and_wrap() {
    let mut surface = surface();
    wait_for_prompt(&mut surface);
    character(&mut surface, "t", CTRL_SHIFT);
    character(&mut surface, "t", CTRL_SHIFT);
    assert_eq!(surface.channels().current_channel(), 3);

    named(&mut surface, NamedKey::PageDown, CTRL);
    assert_eq!(surface.channels().current_channel(), 1, "wraps forward");
    named(&mut surface, NamedKey::PageUp, CTRL);
    assert_eq!(surface.channels().current_channel(), 3, "and backwards");
    named(&mut surface, NamedKey::PageUp, CTRL);
    assert_eq!(surface.channels().current_channel(), 2);
}

/// `Ctrl+Shift+W` closes the channel on the air, and the nearest surviving
/// one takes it. The slot it left goes dark and stays dark: no renumbering.
#[test]
fn ctrl_shift_w_closes_the_channel_on_the_air() {
    let mut surface = surface();
    wait_for_prompt(&mut surface);
    character(&mut surface, "t", CTRL_SHIFT);
    assert_eq!(surface.channels().len(), 2);

    character(&mut surface, "w", CTRL_SHIFT);
    assert_eq!(surface.channels().len(), 1);
    assert_eq!(surface.channels().current_channel(), 1);
    assert_eq!(surface.channels().slot_title(0, 2), None);
    assert!(!surface.bank_strips().rows[1].open);
}

/// Under an OSD chassis no page is on show while the OSD bank is down, so a
/// close sends the air to the next channel up even where a standing bank's
/// page would end: the eleventh of fifteen gives way to the twelfth, not the
/// tenth.
#[test]
fn a_close_under_an_osd_chassis_lands_past_where_a_page_would_end() {
    let well = Well::new(WINDOW_W, WINDOW_H, 1.0, CellSize::new(CELL_W, CELL_H));
    let mut surface = TerminalSurface::headless(&scripted(), well);
    let standing = Chassis::from_config(&Config::default(), f64::from(WINDOW_W), f64::from(WINDOW_H))
        .expect("the default chassis is drawn");
    assert_eq!(standing.standing_rows(WINDOW_H as i32), Some(ROWS_ON_PAGE as i32));
    let mut cfg = Config::default();
    cfg.chassis = config::presets::chassis_kit(config::ChassisName::Multisync);
    surface.set_chassis(Chassis::from_config(&cfg, f64::from(WINDOW_W), f64::from(WINDOW_H)));
    surface.set_config(cfg);
    wait_for_prompt(&mut surface);
    for _ in 2..=15 {
        character(&mut surface, "t", CTRL_SHIFT);
    }
    assert_eq!(surface.channels().len(), 15);

    character(&mut surface, "1", CHORD);
    character(&mut surface, "1", CHORD);
    release_chord(&mut surface);
    assert_eq!(surface.channels().on_air(), (0, 11));
    character(&mut surface, "w", CTRL_SHIFT);
    assert_eq!(surface.channels().on_air(), (0, 12));
}

/// The picker's page knows its row by slot, so it goes with its row: a shell
/// opened later on the slot the page held takes its own keys rather than
/// answering them as the page would. While the page stands, no store moves
/// it off that slot.
#[test]
fn a_shell_opened_where_the_pickers_page_stood_takes_its_own_keys() {
    let mut surface = surface();
    wait_for_prompt(&mut surface);
    character(&mut surface, "t", CHORD | ModifiersState::SHIFT);
    let page = surface.channels().current_channel();
    named(&mut surface, NamedKey::ArrowLeft, CTRL_SHIFT);
    assert_eq!(surface.channels().current_channel(), page, "a store moved the page");

    character(&mut surface, "w", CTRL_SHIFT);
    character(&mut surface, "t", CTRL_SHIFT);
    assert_eq!(surface.channels().current_channel(), page, "the shell is on the page's slot");
    let shell = wait_for_prompt(&mut surface);

    // Escape is the page's way out; on a shell it is a key for the shell.
    named(&mut surface, NamedKey::Escape, ModifiersState::empty());
    assert!(
        surface.channels().slot_title(0, page).is_some(),
        "the shell was taken down as the page"
    );
    assert_eq!(wait_for_prompt(&mut surface), shell);
}

/// The chord's semantics:
///
/// - The predicate decides. A digit no deeper key extends commits on the
///   spot: `Alt+7` on an eleven-key page selects slot 7 with no wait at all,
///   because no open slot's numeral begins with 7 and has more digits.
/// - The first digit locks the family; `"0"` is slot 10.
/// - The modifier's release commits whatever is waiting, which is the
///   ordinary end of a chord; the 900 ms timer is only the fallback for a
///   release that is never observed, and `app::chord`'s own tests drive it.
#[test]
fn an_alt_digit_chord_selects_the_channel_it_names() {
    let mut surface = surface();
    let first = wait_for_prompt(&mut surface);
    character(&mut surface, "t", CTRL_SHIFT);
    let second = wait_for_prompt(&mut surface);
    assert_eq!(surface.channels().current_channel(), 2);

    character(&mut surface, "1", CHORD);
    release_chord(&mut surface);
    assert_eq!(surface.channels().current_channel(), 1);
    assert_eq!(wait_for_prompt(&mut surface), first);

    character(&mut surface, "2", CHORD);
    release_chord(&mut surface);
    assert_eq!(surface.channels().current_channel(), 2);
    assert_eq!(wait_for_prompt(&mut surface), second);

    // A chord naming a dark slot changes nothing: a select lands only on open
    // slots.
    character(&mut surface, "7", CHORD);
    release_chord(&mut surface);
    assert_eq!(surface.channels().current_channel(), 2);
}

/// The shifted family stores the session on screen onto the key it names,
/// and a store may land on a dark slot. The session on screen keeps its
/// screen; its slot number moves.
#[test]
fn an_alt_shift_digit_chord_stores_the_session_onto_the_slot() {
    let mut surface = surface();
    let first = wait_for_prompt(&mut surface);
    character(&mut surface, "t", CTRL_SHIFT);
    let second = wait_for_prompt(&mut surface);

    // Alt+Shift+7 onto a dark slot. Seven names no deeper key, so it commits
    // before the modifier is even released.
    character(&mut surface, "7", CHORD | ModifiersState::SHIFT);
    assert_eq!(surface.channels().current_channel(), 7);
    assert_eq!(wait_for_prompt(&mut surface), second);
    assert_eq!(
        surface.channels().slot_title(0, 2),
        None,
        "the slot it left"
    );

    // Alt+Shift+1 onto the occupied slot 1: keys 10 and 11 are engraved on this
    // page and a store may land on either, so "1" is a live prefix and the
    // chord waits for the release rather than committing on the digit.
    character(&mut surface, "1", CHORD | ModifiersState::SHIFT);
    assert_eq!(
        surface.channels().current_channel(),
        7,
        "the chord committed on the digit instead of waiting for the release"
    );
    release_chord(&mut surface);

    assert_eq!(surface.channels().current_channel(), 1);
    assert_eq!(
        wait_for_prompt(&mut surface),
        second,
        "the session on screen kept its screen; only its slot number moved"
    );
    // The two swapped, so the displaced session is on the slot this one left.
    named(&mut surface, NamedKey::PageDown, CTRL);
    assert_eq!(surface.channels().current_channel(), 7);
    assert_eq!(
        wait_for_prompt(&mut surface),
        first,
        "the displaced session"
    );
}

/// Shift makes a symbol of a number-row key (`&` on a US layout's 7), and
/// the digit chords read the key by its place, not by that symbol.
#[test]
fn a_shifted_digit_chord_reads_the_number_row_key() {
    let mut surface = surface();
    wait_for_prompt(&mut surface);
    surface.key_input_as(
        &Key::Character("7".into()),
        &Key::Character("&".into()),
        Some("&"),
        CHORD | ModifiersState::SHIFT,
    );
    assert_eq!(surface.channels().current_channel(), 7);
}

/// `Ctrl+Shift+digit` tells the channel on screen a screen that many
/// glassfuls tall and leaves its neighbours alone; the same digit again
/// turns its alignment, and a digit past four is the program's.
#[test]
fn ctrl_shift_digit_sets_this_channels_screen_height() {
    let mut surface = surface();
    wait_for_prompt(&mut surface);
    character(&mut surface, "t", CTRL_SHIFT);
    wait_for_prompt(&mut surface);
    let lines = |s: &TerminalSurface| {
        let row = s.channels().current().unwrap();
        (row.session.term().screen_lines(), row.scroll.align())
    };
    let (glass, _) = lines(&surface);

    character(&mut surface, "3", CTRL_SHIFT);
    assert_eq!(lines(&surface), (3 * glass, Align::Cursor));
    character(&mut surface, "3", CTRL_SHIFT);
    assert_eq!(lines(&surface), (3 * glass, Align::Bottom));
    character(&mut surface, "2", CTRL_SHIFT);
    assert_eq!(lines(&surface), (2 * glass, Align::Bottom), "a new height keeps the alignment");
    character(&mut surface, "5", CTRL_SHIFT);
    assert_eq!(lines(&surface), (2 * glass, Align::Bottom));

    named(&mut surface, NamedKey::PageUp, CTRL);
    assert_eq!(lines(&surface), (glass, Align::Cursor), "the other channel is untouched");
}

/// A channel keeps its own viewport: one coming to the glass is shown where
/// it was left, whatever the channel that left was panned to. The height
/// chord leaves the picker's page alone.
#[test]
fn a_channel_keeps_its_own_viewport() {
    let mut surface = surface();
    wait_for_prompt(&mut surface);
    let glass = surface.viewport_text().len();
    for _ in 0..3 {
        character(&mut surface, "2", CTRL_SHIFT);
    }
    character(&mut surface, "t", CTRL_SHIFT);
    wait_for_prompt(&mut surface);
    for _ in 0..3 {
        character(&mut surface, "2", CTRL_SHIFT);
    }
    let top = surface.viewport_text();
    assert_eq!(top.len(), glass, "the glass shows a glassful of the taller screen");
    assert!(top[0].starts_with("channel-"), "aligned to the top: {top:?}");

    // The first channel, panned off its top, and back: the second is where
    // its own top is, not three lines down, and the first is still panned.
    named(&mut surface, NamedKey::PageUp, CTRL);
    for _ in 0..3 {
        named(&mut surface, NamedKey::ArrowDown, CTRL_SHIFT);
    }
    let panned = surface.viewport_text();
    assert!(panned[0].is_empty(), "panned past the first line");
    named(&mut surface, NamedKey::PageDown, CTRL);
    assert_eq!(surface.viewport_text(), top);
    named(&mut surface, NamedKey::PageUp, CTRL);
    assert_eq!(surface.viewport_text(), panned, "where it was left");
    named(&mut surface, NamedKey::PageDown, CTRL);

    character(&mut surface, "t", CHORD | ModifiersState::SHIFT);
    let page = surface.viewport_text();
    character(&mut surface, "2", CTRL_SHIFT);
    assert_eq!(surface.viewport_text(), page, "the picker's page is the glass's size");
}

/// `Ctrl+Shift+Left`/`Right` walk the session on screen along the bank, one
/// slot per press, swapping with an occupied neighbour and taking a dark one
/// outright. The ends of the bank are walls.
#[test]
fn ctrl_shift_arrows_walk_the_channel_along_the_bank() {
    let mut surface = surface();
    let first = wait_for_prompt(&mut surface);
    character(&mut surface, "t", CTRL_SHIFT);
    let second = wait_for_prompt(&mut surface);
    assert_eq!(surface.channels().current_channel(), 2);

    // Left onto slot 1, which is occupied: the two swap.
    named(&mut surface, NamedKey::ArrowLeft, CTRL_SHIFT);
    assert_eq!(surface.channels().current_channel(), 1);
    assert_eq!(
        wait_for_prompt(&mut surface),
        second,
        "the session on screen kept its screen; only its slot number moved"
    );
    named(&mut surface, NamedKey::PageDown, CTRL);
    assert_eq!(surface.channels().current_channel(), 2);
    assert_eq!(wait_for_prompt(&mut surface), first, "the displaced session");

    // Right onto slot 3, which is dark: nothing is displaced.
    named(&mut surface, NamedKey::ArrowRight, CTRL_SHIFT);
    assert_eq!(surface.channels().current_channel(), 3);
    assert_eq!(surface.channels().slot_title(0, 2), None, "the slot it left");
}

/// Slot 1 has nothing to its left, and the press leaves the bank as it stands.
#[test]
fn ctrl_shift_left_on_the_first_slot_is_a_wall() {
    let mut surface = surface();
    let only = wait_for_prompt(&mut surface);
    assert_eq!(surface.channels().current_channel(), 1);

    named(&mut surface, NamedKey::ArrowLeft, CTRL_SHIFT);
    assert_eq!(surface.channels().current_channel(), 1);
    assert_eq!(wait_for_prompt(&mut surface), only);
}

/// `"0"` commits as slot 10, and a two-digit chord is read as an ordinary
/// decimal.
#[test]
fn zero_names_the_tenth_key_and_two_digits_name_the_key_they_spell() {
    let mut surface = surface();
    wait_for_prompt(&mut surface);

    character(&mut surface, "0", CHORD | ModifiersState::SHIFT);
    assert_eq!(surface.channels().current_channel(), 10);

    // Alt+Shift+1 waits (10 and 11 are engraved), and Alt+Shift+1 again spells
    // 11, which nothing extends, so it lands without a release.
    character(&mut surface, "1", CHORD | ModifiersState::SHIFT);
    assert_eq!(surface.channels().current_channel(), 10);
    character(&mut surface, "1", CHORD | ModifiersState::SHIFT);
    assert_eq!(surface.channels().current_channel(), 11);
}

/// Wired to `crt::Degauss::trigger`: turning the knob makes the tube flinch.
/// A store does not, because the LED blink is the store's acknowledgement
/// and the tube holds steady.
#[test]
fn a_channel_switch_triggers_the_degauss_and_a_store_does_not() {
    let mut surface = surface();
    wait_for_prompt(&mut surface);
    assert_eq!(
        surface.degauss_state(Instant::now()),
        crt::DegaussState::IDLE,
        "bringing up the first channel is not a channel change"
    );

    // Opening a channel moves the air onto it, which is a channel change.
    // Sampled at a stamp taken before the keystroke: the transient is 200 ms
    // long and the keystroke's own cost is the scheduler's, so a stamp taken
    // after it can land past the end. The sampler saturates a time before
    // the trigger to its start, which is the peak.
    let before = Instant::now();
    character(&mut surface, "t", CTRL_SHIFT);
    let running = surface.degauss_state(before);
    assert!(running.is_active(), "the tube did not flinch: {running:?}");
    assert!(running.brightness > 1.0 && running.scale_y < 1.0);

    // It eases out over the mockup's 200 ms and then leaves nothing behind.
    let after = Instant::now() + crt::degauss::DURATION;
    assert_eq!(surface.degauss_state(after), crt::DegaussState::IDLE);

    // Re-selecting the channel already on the air changes nothing, so nothing
    // flinches.
    character(&mut surface, "2", CHORD);
    release_chord(&mut surface);
    assert_eq!(
        surface.degauss_state(Instant::now()),
        crt::DegaussState::IDLE
    );

    // ...and neither does a store.
    character(&mut surface, "4", CHORD | ModifiersState::SHIFT);
    assert_eq!(surface.channels().current_channel(), 4, "the store landed");
    assert_eq!(
        surface.degauss_state(Instant::now()),
        crt::DegaussState::IDLE,
        "a store is not a channel change"
    );

    // Choosing another channel is one again, and so is closing onto one.
    let before = Instant::now();
    character(&mut surface, "1", CHORD);
    release_chord(&mut surface);
    assert!(surface.degauss_state(before).is_active());
    let _ = surface.degauss_state(Instant::now() + crt::degauss::DURATION);
    let before = Instant::now();
    character(&mut surface, "w", CTRL_SHIFT);
    assert!(surface.degauss_state(before).is_active());
}

/// The press of a preset. A dark slot starts a session on it, an open one
/// comes to the screen. This is the call site for a click on a strip; the
/// hit test is the furniture's.
#[test]
fn a_press_on_a_strip_opens_a_dark_slot_and_selects_an_open_one() {
    let mut surface = surface();
    let first = wait_for_prompt(&mut surface);

    // The fifth key is dark; pressing it starts a shell there.
    let dark = surface.bank_strips().rows[4].clone();
    assert!(!dark.open);
    surface.press_slot(dark.channel);
    assert_eq!(surface.channels().current_channel(), 5);
    let fifth = wait_for_prompt(&mut surface);
    assert_ne!(fifth, first);
    assert!(surface.bank_strips().rows[4].open);

    // The first is open now, so pressing it selects rather than reopens.
    surface.press_slot(1);
    assert_eq!(surface.channels().current_channel(), 1);
    assert_eq!(surface.channels().len(), 2);
    assert_eq!(wait_for_prompt(&mut surface), first);
}

/// The middle of the page's `row`th window, counted from 0, on the surface's
/// own chassis, in physical pixels at the harness's scale of 1.
pub(crate) fn strip_key(surface: &TerminalSurface, row: usize) -> PhysicalPosition<f64> {
    let chassis = surface.chassis().expect("the harness gave it a chassis");
    let metrics = chassis::chassis_metrics(Config::default().chassis.name.drawn().unwrap());
    let strip = chassis::furniture::strip_rect(chassis.geometry(), &metrics, row);
    PhysicalPosition::new(strip.x + strip.width / 2.0, strip.y + strip.height / 2.0)
}

pub(crate) fn drag(surface: &mut TerminalSurface, to: PhysicalPosition<f64>) {
    app::window_host::Surface::cursor_moved(surface, to, ModifiersState::empty());
}

pub(crate) fn release(surface: &mut TerminalSurface, at: PhysicalPosition<f64>) {
    app::window_host::Surface::mouse_released(surface, MouseButton::Left, at, ModifiersState::empty());
}

/// A window dragged onto a dark one shows the drop before it is made, and
/// the drop stores the channel there as `Alt+Shift+digit` would.
#[test]
fn a_window_dragged_onto_a_dark_one_moves_its_channel_there() {
    let mut surface = surface();
    let first = wait_for_prompt(&mut surface);
    let (one, five) = (strip_key(&surface, 0), strip_key(&surface, 4));

    press(&mut surface, one);
    drag(&mut surface, five);
    let strips = surface.bank_strips();
    assert!(strips.rows[4].ghost && strips.rows[4].open, "the drop is shown");
    assert!(!strips.rows[0].open, "and the window it leaves dark");
    assert_eq!(surface.channels().current_channel(), 1, "but not made");

    release(&mut surface, five);
    assert_eq!(surface.channels().current_channel(), 5);
    assert_eq!(surface.channels().slot_title(0, 1), None);
    assert!(surface.bank_strips().rows.iter().all(|row| !row.ghost));
    assert_eq!(wait_for_prompt(&mut surface), first);
}

/// A drop onto an open window swaps the two, and one let go of off the bank
/// leaves it as it stands.
#[test]
fn a_window_dropped_on_another_swaps_and_one_dropped_elsewhere_does_not() {
    let mut surface = surface();
    let first = wait_for_prompt(&mut surface);
    character(&mut surface, "t", CTRL_SHIFT);
    let second = wait_for_prompt(&mut surface);

    let (one, two) = (strip_key(&surface, 0), strip_key(&surface, 1));
    let glass = PhysicalPosition::new(f64::from(WINDOW_W) - 40.0, 100.0);
    press(&mut surface, two);
    drag(&mut surface, one);
    let strips = surface.bank_strips();
    assert!(strips.rows[0].ghost && strips.rows[1].ghost, "a swap changes both");
    drag(&mut surface, glass);
    assert!(surface.bank_strips().rows.iter().all(|row| !row.ghost));
    release(&mut surface, glass);
    assert_eq!(surface.channels().current_channel(), 2);

    press(&mut surface, two);
    drag(&mut surface, one);
    release(&mut surface, one);
    assert_eq!(surface.channels().current_channel(), 1);
    assert_eq!(wait_for_prompt(&mut surface), second);
    named(&mut surface, NamedKey::PageDown, CTRL);
    assert_eq!(surface.channels().current_channel(), 2);
    assert_eq!(wait_for_prompt(&mut surface), first, "the displaced session");
}

/// End the shell on the air, an EOF at its read loop, and pump until its slot
/// has gone dark.
pub(crate) fn end_shell(surface: &mut TerminalSurface) {
    let slot = surface.channels().current_channel();
    surface.write(b"\x04");
    let deadline = Instant::now() + Duration::from_secs(10);
    while surface.channels().slot_title(0, slot).is_some() {
        assert!(Instant::now() < deadline, "the shell on slot {slot} did not end");
        surface.pump();
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A held window carries the channel on the air, so one whose shell ends
/// mid-drag drops nothing: the channel the air falls to was never picked up.
#[test]
fn a_drag_whose_channel_ends_under_it_drops_nothing() {
    let mut surface = surface();
    wait_for_prompt(&mut surface);
    character(&mut surface, "t", CTRL_SHIFT);
    wait_for_prompt(&mut surface);
    let (two, five) = (strip_key(&surface, 1), strip_key(&surface, 4));
    press(&mut surface, two);
    drag(&mut surface, five);
    assert!(surface.bank_strips().rows[4].ghost, "the drop is shown");

    end_shell(&mut surface);
    assert_eq!(surface.channels().current_channel(), 1);
    assert!(surface.bank_strips().rows.iter().all(|row| !row.ghost), "a drop is still shown");
    release(&mut surface, five);
    assert_eq!(
        surface.channels().current_channel(),
        1,
        "the drop stored the channel the air fell to"
    );
    assert_eq!(surface.channels().slot_title(0, 5), None);
}

/// Digits waiting on the store chord's release name a slot for the channel on
/// the air. One that ends before the release takes them with it: the release
/// stores nothing, rather than storing the channel the air fell to.
#[test]
fn a_store_chord_waiting_on_a_channel_that_ends_stores_nothing() {
    let mut surface = surface();
    wait_for_prompt(&mut surface);
    character(&mut surface, "t", CTRL_SHIFT);
    character(&mut surface, "t", CTRL_SHIFT);
    named(&mut surface, NamedKey::PageUp, CTRL);
    assert_eq!(surface.channels().current_channel(), 2);

    // Keys 10 and 11 are on the page, so "1" waits for the release.
    character(&mut surface, "1", CHORD | ModifiersState::SHIFT);
    end_shell(&mut surface);
    assert_eq!(surface.channels().current_channel(), 3, "the air fell to the neighbour");
    release_chord(&mut surface);
    assert_eq!(
        surface.channels().current_channel(),
        3,
        "the chord stored the channel the air fell to"
    );
}

/// The pointer resting on a window rolls the title it arrived on. A store
/// under a still pointer puts another title there, which stands unrolled
/// until the pointer moves again.
#[test]
fn a_store_under_a_resting_pointer_leaves_the_titles_unrolled() {
    let mut surface = surface();
    wait_for_prompt(&mut surface);
    character(&mut surface, "t", CTRL_SHIFT);
    wait_for_prompt(&mut surface);
    let one = strip_key(&surface, 0);
    drag(&mut surface, one);
    std::thread::sleep(chassis::displays::led::MARQUEE_STEP * 2);
    assert!(surface.bank_strips().rows[0].marquee > 0, "the title under the pointer rolls");

    named(&mut surface, NamedKey::ArrowLeft, CTRL_SHIFT);
    assert_eq!(surface.channels().current_channel(), 1, "the store landed");
    assert!(surface.bank_strips().rows.iter().all(|row| row.marquee == 0));
}

/// Stepping the pager over another of the current bank's own screenfuls views
/// a page without stealing the air, and the numerals restart at 1 on the new
/// page. Crossing into *another* bank's stretch is a band switch and does move
/// the air; that needs a second bank, so it is pinned where one stands
/// (`tmux_flow`), and the rule itself in `app::channels`.
#[test]
fn alt_page_keys_step_within_a_bank_without_moving_the_air() {
    // A three-key page filled by three channels, so the second page is the
    // empty one past them.
    // 313 = the 240 the rows need plus the annunciator pager's 73.
    let mut surface = surface_of_height(313);
    assert_eq!(surface.bank_strips().rows.len(), 3);
    wait_for_prompt(&mut surface);
    character(&mut surface, "t", CTRL_SHIFT);
    character(&mut surface, "t", CTRL_SHIFT);
    assert_eq!(surface.bank_strips().page_count, 2);
    assert_eq!(
        surface.channels().banks().len(),
        1,
        "both pages are the one bank's, so the step stays inside it"
    );
    let before = surface.channels().current_channel();

    named(&mut surface, NamedKey::PageDown, CHORD);
    assert_eq!(surface.channels().current_channel(), before);
    let strips = surface.bank_strips();
    assert_eq!(strips.page_index, 1);
    assert_eq!(strips.rows[0].label, 1, "the keys are reused");
    assert_eq!(strips.rows[0].channel, 4, "the slot behind them is not");
    assert!(strips.rows.iter().all(|r| !r.current));
    assert_eq!(strips.current_row, None);

    // The page on view is the page Ctrl+Shift+T acts on. Both stretches are
    // the same machine's page here, so the new channel still takes the free
    // slot above the one on the air...
    character(&mut surface, "t", CTRL_SHIFT);
    assert_eq!(surface.channels().current_channel(), 4);
    // ...and the bank turns back to the channel on the air, which on this
    // stretch is its first key.
    let strips = surface.bank_strips();
    assert_eq!(strips.page_index, 1);
    assert_eq!(strips.current_row, Some(0));
    assert!(strips.rows[0].current && strips.rows[0].open);
}

/// The drawn rocker is a key and not a picture: a press on NEXT walks the view
/// the way `Alt`+`PgDown` does, PREV walks it back, and a press past the last
/// page does nothing, which is what the dimmed rocker means.
///
/// The whole path, which is what this harness is for: the press arrives as a
/// window event, the hit test is the furniture's own key rectangles
/// (`chassis::Chassis::pager_at`), and the step is `TerminalSurface::step_bank`
/// -- the same one the keys make, so the two gestures cannot part company.
#[test]
fn a_press_on_the_pagers_keys_walks_the_pages() {
    // The three-key page of the test above, so a second page exists.
    let mut surface = surface_of_height(313);
    wait_for_prompt(&mut surface);
    character(&mut surface, "t", CTRL_SHIFT);
    character(&mut surface, "t", CTRL_SHIFT);
    assert_eq!(surface.bank_strips().page_count, 2);
    let before = surface.channels().current_channel();
    let (prev, next) = pager_keys(&surface);

    press(&mut surface, next);
    assert_eq!(
        surface.bank_strips().page_index,
        1,
        "the NEXT key did not walk the view"
    );
    // Both pages are the one bank's, so this is the view-only step: the air
    // stays where it was.
    assert_eq!(surface.channels().current_channel(), before);

    // Past the last page the step's own clamp answers: the press is taken and
    // the view stands still.
    press(&mut surface, next);
    assert_eq!(surface.bank_strips().page_index, 1);

    press(&mut surface, prev);
    assert_eq!(surface.bank_strips().page_index, 0);
    press(&mut surface, prev);
    assert_eq!(surface.bank_strips().page_index, 0, "and clamps at page one");
    assert_eq!(surface.channels().current_channel(), before);
}

/// NEXT turns to the page past the last open channel however few channels the
/// page on view holds: two on an eleven-key page still have a second page.
#[test]
fn next_turns_past_a_page_that_is_not_full() {
    let mut surface = surface();
    wait_for_prompt(&mut surface);
    character(&mut surface, "t", CTRL_SHIFT);
    assert_eq!(surface.bank_strips().page_count, 2);
    let (_, next) = pager_keys(&surface);
    press(&mut surface, next);
    let strips = surface.bank_strips();
    assert_eq!(strips.page_index, 1, "NEXT stood still on a page with dark keys");
    assert_eq!(strips.rows[0].channel, ROWS_ON_PAGE + 1);
}

/// Pumps until the window's title reads `want`, which for a program's name
/// can trail the prompt by a refresh.
pub(crate) fn wait_for_title(surface: &mut TerminalSurface, want: &str) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while title(surface).as_deref() != Some(want) {
        surface.pump();
        assert!(
            Instant::now() < deadline,
            "the title never read {want:?}; it reads {:?}",
            title(surface)
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The window's title is the current channel's, and it follows the knob. A
/// local shell's title is its own, and while it has sent none the slot reads
/// the program in its foreground.
#[test]
fn the_window_title_is_the_channel_on_the_airs() {
    let mut surface = surface();
    wait_for_prompt(&mut surface);
    // The scripted shell sets no title, so the slot and the window read the
    // program in the channel's foreground: the scripted shell itself.
    wait_for_title(&mut surface, "sh");

    // The scripted shell turns a line of input into an OSC 0 of its own, so
    // this is the channel on the air setting its own title.
    surface.write(b"first channel\n");
    let deadline = Instant::now() + Duration::from_secs(10);
    while title(&surface).as_deref() != Some("first channel") {
        surface.pump();
        assert!(
            Instant::now() < deadline,
            "the title never reached the window; screen:\n{}",
            surface.viewport_text().join("\n")
        );
        std::thread::sleep(Duration::from_millis(5));
    }

    // A second channel has a title of its own, which is to say none yet, so
    // it reads its program; the first one's title is not carried over.
    character(&mut surface, "t", CTRL_SHIFT);
    wait_for_prompt(&mut surface);
    wait_for_title(&mut surface, "sh");
    // The bank reads the same titles the window does.
    assert_eq!(surface.bank_strips().rows[0].title, "first channel");

    // ...and turning back restores the first one's, which the model kept.
    named(&mut surface, NamedKey::PageUp, CTRL);
    surface.pump();
    assert_eq!(title(&surface).as_deref(), Some("first channel"));
}

/// The pager's step has to outlive the pump that follows it.
///
/// `channel_changed` runs on every pump, about every 8ms, and it used to call
/// `ensure_visible` unconditionally. That call recomputes the bank's
/// `page_index` from the channel on the air and knows nothing about a manual
/// step, so a page turned by hand was turned back within a frame: Alt+PageUp
/// and Alt+PageDown appeared to do nothing at all, and a chord begun on one
/// page could never be finished on another. The fix is to run
/// `ensure_visible` only when the air itself moves -- the current channel or
/// current page actually changes -- and at no other time.
#[test]
fn a_paged_bank_holds_its_page_across_the_pump_and_a_cross_page_chord_survives() {
    let mut surface = surface_of_height(313);
    assert_eq!(surface.bank_strips().rows.len(), 3);
    wait_for_prompt(&mut surface);
    character(&mut surface, "t", CTRL_SHIFT);
    character(&mut surface, "t", CTRL_SHIFT);
    assert_eq!(surface.bank_strips().page_count, 2);

    let on_air = surface.channels().current_channel();
    named(&mut surface, NamedKey::PageDown, CHORD);
    assert_eq!(surface.bank_strips().page_index, 1, "the step itself");

    // The pump the user's next keystroke is always a few of behind. Nothing
    // has changed channel, so nothing may move the bank.
    for _ in 0..8 {
        surface.pump();
        assert_eq!(
            surface.bank_strips().page_index,
            1,
            "a pump put the bank back on the air's page"
        );
    }
    assert_eq!(
        surface.channels().current_channel(),
        on_air,
        "the pump moved the air as well"
    );

    // And back the other way, across the same pumps.
    named(&mut surface, NamedKey::PageUp, CHORD);
    assert_eq!(surface.bank_strips().page_index, 0);
    for _ in 0..8 {
        surface.pump();
        assert_eq!(surface.bank_strips().page_index, 0);
    }

    // A chord spanning a page turn: step the bank, pump between the halves
    // the way the event loop really does, then commit. The chord names a
    // channel on the page the bank was left on.
    named(&mut surface, NamedKey::PageDown, CHORD);
    for _ in 0..4 {
        surface.pump();
    }
    assert_eq!(
        surface.bank_strips().page_index,
        1,
        "the chord's page was taken back before it could be committed"
    );

    // A real switch still brings the bank to the channel it put on the air:
    // the guard gates the pump, not the switch.
    character(&mut surface, "t", CTRL_SHIFT);
    assert_eq!(surface.channels().current_channel(), 4);
    let strips = surface.bank_strips();
    assert_eq!(strips.page_index, 1);
    assert_eq!(strips.current_row, Some(0));
}
