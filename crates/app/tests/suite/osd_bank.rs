//! The OSD bank end to end through the surface the binary runs: one test for
//! each row of the key table under "Working the page" in `docs/controls.md`
//! and for each case the passages after it name, and drift guards
//! that drive the same choice through the drawn bank and through the OSD bank and
//! compare what the model holds after, so the two ways of showing the bank
//! cannot drift apart unseen.
//!
//! The harness is `channel_bank.rs`'s, under an OSD chassis: the window is
//! 720 x 673, whose glass holds a whole page of each (`Kit::rows`), its rows
//! numbered as their slots. The key table's tests run under each
//! ([`under_each_chassis`]); the rest under the multisync. Nothing
//! here draws; the OSD bank's state and the pager's page are read through the
//! surface.

use std::time::{Duration, Instant};

use app::chord::COMMIT_TIMEOUT;
use app::osd::OsdState;
use app::overlay::{NOTICE_FADE, NOTICE_HOLD};
use app::window_host::Surface;
use app::window::TerminalSurface;
use chassis::Chassis;
use config::Config;
use term::{CellSize, Well};
use winit::dpi::PhysicalPosition;
use winit::event::{Ime, MouseButton, MouseScrollDelta};
use winit::keyboard::{ModifiersState, NamedKey};

use crate::channel_bank::{
    character, drag, end_shell, named, press, release, release_chord, scripted, strip_key,
    wait_for_prompt, wait_for_title, CELL_H, CELL_W, CHORD, CTRL_SHIFT, WINDOW_H, WINDOW_W,
};

const NONE: ModifiersState = ModifiersState::empty();
const SHIFT: ModifiersState = ModifiersState::SHIFT;

/// An OSD chassis, and what the key table's tests expect of it.
#[derive(Clone, Copy)]
struct Kit {
    name: config::ChassisName,
    /// Its page length, which this harness's glass holds whole.
    rows: u32,
    /// Whether the number of a channel chosen on its page then shows in the
    /// corner.
    numbers: bool,
}

const MULTISYNC: Kit = Kit { name: config::ChassisName::Multisync, rows: 17, numbers: false };
const CEEFAX: Kit = Kit { name: config::ChassisName::Ceefax, rows: 20, numbers: true };
const TRINITRON: Kit = Kit { name: config::ChassisName::Trinitron, rows: 23, numbers: true };

/// Each of the key table's tests, run under every OSD chassis.
macro_rules! under_each_chassis {
    ($($test:ident),* $(,)?) => {
        mod multisync {
            $(#[test] fn $test() { super::$test(super::MULTISYNC) })*
        }
        mod ceefax {
            $(#[test] fn $test() { super::$test(super::CEEFAX) })*
        }
        mod trinitron {
            $(#[test] fn $test() { super::$test(super::TRINITRON) })*
        }
    };
}

under_each_chassis!(
    it_is_raised_on_the_page_of_the_channel_on_screen,
    the_arrows_move_the_selection_and_turn_the_page_at_its_edge,
    the_page_keys_turn_the_page_and_carry_the_selection,
    enter_brings_the_selected_channel_or_starts_one_on_an_empty_slot,
    shift_enter_moves_the_channel_on_screen_to_the_selected_slot,
    alt_digit_brings_the_channel_of_that_number,
    alt_shift_digit_moves_the_channel_on_screen_to_that_number,
    two_bare_digits_bring_the_channel_of_that_number,
    a_bare_digit_no_longer_number_extends_brings_its_channel_at_once,
    a_bare_digit_left_alone_brings_its_channel_at_the_pause,
    esc_lets_a_waiting_number_go_and_leaves_it_up,
    another_key_lets_a_waiting_number_go_and_enter_brings_it,
    esc_takes_it_down_and_changes_nothing,
    every_other_key_is_held_and_after_a_choice_the_next_is_the_programs,
    a_channel_exiting_while_up_leaves_it_up,
);

fn config_of(kit: Kit) -> Config {
    let mut cfg = Config::default();
    cfg.chassis = config::presets::chassis_kit(kit.name);
    cfg
}

fn multisync() -> Config {
    config_of(MULTISYNC)
}

/// A surface `height` tall under `kit`'s chassis, its settings saying so,
/// so a redraw that applies them changes nothing until a test changes them.
fn surface_under(kit: Kit, height: u32) -> TerminalSurface {
    let well = Well::new(WINDOW_W, height, 1.0, CellSize::new(CELL_W, CELL_H));
    let mut surface = TerminalSurface::headless(&scripted(), well);
    let cfg = config_of(kit);
    surface.set_chassis(Chassis::from_config(&cfg, f64::from(WINDOW_W), f64::from(height)));
    surface.set_config(cfg);
    surface.redraw();
    surface
}

fn surface_of_height(height: u32) -> TerminalSurface {
    surface_under(MULTISYNC, height)
}

/// Three channels more than `kit`'s page holds, the last on screen: three
/// pages, the second holding the channel on screen.
fn loaded(kit: Kit) -> TerminalSurface {
    let n = kit.rows;
    let mut surface = surface_under(kit, WINDOW_H);
    wait_for_prompt(&mut surface);
    for _ in 2..=n + 3 {
        character(&mut surface, "t", CTRL_SHIFT);
    }
    assert_eq!(surface.channels().on_air(), (0, n + 3));
    assert_eq!(surface.bank_strips().rows.len() as u32, n);
    surface
}

/// [`loaded`] under the multisync.
fn three_pages() -> TerminalSurface {
    loaded(MULTISYNC)
}

/// The chord typed for slot `slot`, a digit at a time.
fn chord(surface: &mut TerminalSurface, slot: u32, modifiers: ModifiersState) {
    for digit in slot.to_string().chars() {
        character(surface, &digit.to_string(), modifiers);
    }
}

fn selection(surface: &TerminalSurface) -> Option<(u32, u32)> {
    surface.osd_state().selection()
}

/// The page on view, as the pager has it.
fn page(surface: &TerminalSurface) -> (i32, Vec<u32>) {
    let strips = surface.bank_strips();
    (strips.page_index, strips.rows.iter().map(|row| row.channel).collect())
}

/// What a choice leaves behind: the home slots that are open, and the pair
/// on the air.
fn model(surface: &TerminalSurface) -> (Vec<u32>, (u32, u32)) {
    let open = (1..=40)
        .filter(|&slot| surface.channels().slot_title(0, slot).is_some())
        .collect();
    (open, surface.channels().on_air())
}

/// It is raised on the page of the channel on screen, the selection on that
/// channel, each row numbered as its slot; raising it writes nothing on the
/// glass.
fn it_is_raised_on_the_page_of_the_channel_on_screen(kit: Kit) {
    let n = kit.rows;
    let mut surface = loaded(kit);
    assert_eq!(surface.osd_state(), OsdState::Down, "never raised of its own accord");
    for _ in 0..4 {
        surface.pump();
    }
    assert_eq!(surface.osd_state(), OsdState::Down);
    let glass = surface.viewport_text();
    surface.raise_osd_bank();
    assert_eq!(selection(&surface), Some((0, n + 3)));
    assert_eq!(page(&surface), (1, (n + 1..=2 * n).collect()));
    assert_eq!(surface.bank_strips().rows[0].label, n + 1, "a row reads its slot's number");
    assert_eq!(surface.viewport_text(), glass, "the glass holds only what the session sent");
}

/// `Up` / `Down`: one row; at the page's edge the page turns with it; the
/// first and the last row of the bank are walls.
fn the_arrows_move_the_selection_and_turn_the_page_at_its_edge(kit: Kit) {
    let n = kit.rows;
    let mut surface = loaded(kit);
    surface.raise_osd_bank();
    for _ in 0..3 {
        named(&mut surface, NamedKey::ArrowUp, NONE);
    }
    assert_eq!(selection(&surface), Some((0, n)));
    assert_eq!(page(&surface).0, 0, "the page turned with the selection");
    named(&mut surface, NamedKey::ArrowDown, NONE);
    assert_eq!(selection(&surface), Some((0, n + 1)));
    assert_eq!(page(&surface).0, 1);
    for _ in 0..2 * n {
        named(&mut surface, NamedKey::ArrowUp, NONE);
    }
    assert_eq!(selection(&surface), Some((0, 1)));
    for _ in 0..4 * n {
        named(&mut surface, NamedKey::ArrowDown, NONE);
    }
    assert_eq!(selection(&surface), Some((0, 3 * n)), "the last row of the bank's pages");
    assert_eq!(page(&surface).0, 2);
    assert_eq!(surface.channels().on_air(), (0, n + 3), "moving chooses nothing");
    assert!(surface.osd_state().is_up());
}

/// `PageUp` / `PageDown`, alone or with `Alt`: the page turns and the
/// selection moves a page with it.
fn the_page_keys_turn_the_page_and_carry_the_selection(kit: Kit) {
    let n = kit.rows;
    let mut surface = loaded(kit);
    surface.raise_osd_bank();
    named(&mut surface, NamedKey::PageUp, NONE);
    assert_eq!(selection(&surface), Some((0, 3)));
    assert_eq!(page(&surface).0, 0);
    named(&mut surface, NamedKey::PageDown, NONE);
    assert_eq!(selection(&surface), Some((0, n + 3)));
    named(&mut surface, NamedKey::PageDown, CHORD);
    assert_eq!(selection(&surface), Some((0, 2 * n + 3)));
    assert_eq!(page(&surface).0, 2);
    named(&mut surface, NamedKey::PageDown, CHORD);
    assert_eq!(selection(&surface), Some((0, 2 * n + 3)), "the last page holds it");
    named(&mut surface, NamedKey::PageUp, CHORD);
    assert_eq!(selection(&surface), Some((0, n + 3)));
    assert_eq!(surface.channels().on_air(), (0, n + 3), "turning a page chooses nothing");
}

/// `Enter`: the selected channel comes to the screen; on an empty slot a
/// channel starts there; on the channel already on screen it still counts
/// as a choice. The page is down after each, and nothing is left on the
/// glass once a notice would have gone.
fn enter_brings_the_selected_channel_or_starts_one_on_an_empty_slot(kit: Kit) {
    let n = kit.rows;
    let mut surface = loaded(kit);
    surface.raise_osd_bank();
    named(&mut surface, NamedKey::ArrowUp, NONE);
    named(&mut surface, NamedKey::Enter, NONE);
    assert_eq!(surface.channels().on_air(), (0, n + 2));
    let now = Instant::now();
    assert!(!surface.osd_state().is_up());
    assert!(surface.osd_shown_at(now), "it shows the choice");
    assert!(!surface.osd_shown_at(now + NOTICE_HOLD + NOTICE_FADE));

    surface.raise_osd_bank();
    named(&mut surface, NamedKey::ArrowDown, NONE);
    named(&mut surface, NamedKey::ArrowDown, NONE);
    assert_eq!(selection(&surface), Some((0, n + 4)));
    named(&mut surface, NamedKey::Enter, NONE);
    assert_eq!(surface.channels().len() as u32, n + 4);
    assert_eq!(surface.channels().on_air(), (0, n + 4));
    assert!(!surface.osd_state().is_up());

    surface.raise_osd_bank();
    named(&mut surface, NamedKey::Enter, NONE);
    assert_eq!(surface.channels().on_air(), (0, n + 4));
    chosen(&mut surface, kit);
}

/// `Shift+Enter`: the channel on screen moves to the selected slot, and an
/// occupied slot swaps the two.
fn shift_enter_moves_the_channel_on_screen_to_the_selected_slot(kit: Kit) {
    let n = kit.rows;
    let mut surface = loaded(kit);
    surface.raise_osd_bank();
    named(&mut surface, NamedKey::ArrowDown, NONE);
    named(&mut surface, NamedKey::Enter, SHIFT);
    assert_eq!(surface.channels().on_air(), (0, n + 4));
    assert_eq!(surface.channels().slot_title(0, n + 3), None, "the slot it left");
    assert!(!surface.osd_state().is_up());

    surface.raise_osd_bank();
    named(&mut surface, NamedKey::ArrowUp, NONE);
    named(&mut surface, NamedKey::ArrowUp, NONE);
    named(&mut surface, NamedKey::Enter, SHIFT);
    assert_eq!(surface.channels().on_air(), (0, n + 2));
    assert!(surface.channels().slot_title(0, n + 4).is_some(), "the two swapped");
    assert_eq!(surface.channels().len() as u32, n + 3);
}

/// `Alt+digit`: the channel of that number comes to the screen, from any
/// page. A number with no channel is a choice that cannot land, and leaves
/// the OSD bank up as it was.
fn alt_digit_brings_the_channel_of_that_number(kit: Kit) {
    let n = kit.rows;
    let mut surface = loaded(kit);
    surface.raise_osd_bank();
    named(&mut surface, NamedKey::PageDown, NONE);
    chord(&mut surface, n + 4, CHORD);
    release_chord(&mut surface);
    assert_eq!(surface.channels().on_air(), (0, n + 3), "the slot named is empty");
    assert_eq!(selection(&surface), Some((0, 2 * n + 3)), "up as it was");

    character(&mut surface, "3", CHORD);
    assert_eq!(surface.channels().on_air(), (0, 3));
    assert!(!surface.osd_state().is_up());
}

/// `Alt+Shift+digit`: the channel on screen moves to the slot of that
/// number.
fn alt_shift_digit_moves_the_channel_on_screen_to_that_number(kit: Kit) {
    let n = kit.rows;
    let mut surface = loaded(kit);
    surface.raise_osd_bank();
    chord(&mut surface, n + 5, CHORD | SHIFT);
    release_chord(&mut surface);
    assert_eq!(surface.channels().on_air(), (0, n + 5));
    assert_eq!(surface.channels().slot_title(0, n + 3), None);
    assert!(!surface.osd_state().is_up());
}

/// Whether a line of the OSD on the glass now reads `text`.
fn shows(surface: &mut TerminalSurface, text: &str) -> bool {
    surface.osd_lines_at(Instant::now()).iter().any(|line| line.contains(text))
}

/// What a choice made on `kit`'s page leaves: the page down, and a second
/// later the channel's number in the corner or, under the multisync, whose
/// column has faded by then, nothing.
fn chosen(surface: &mut TerminalSurface, kit: Kit) {
    assert_eq!(surface.osd_state(), OsdState::Down);
    let later = Instant::now() + Duration::from_secs(1);
    let number = surface.channels().current_channel().to_string();
    let left = if kit.numbers { vec![number] } else { Vec::new() };
    let mut lines = surface.osd_lines_at(later);
    // A number is lettered twice, its shadow first.
    lines.dedup();
    assert_eq!(lines, left);
}

/// A bare digit, then another: the first shows as `1-` on the page while a
/// second may follow, and the second brings the channel of the two at once,
/// as `Enter` on its row would. `0` alone is 10.
fn two_bare_digits_bring_the_channel_of_that_number(kit: Kit) {
    let mut surface = loaded(kit);
    surface.raise_osd_bank();
    character(&mut surface, "1", NONE);
    assert!(shows(&mut surface, "1-"), "{:?}", surface.osd_lines_at(Instant::now()));
    assert!(surface.osd_state().is_up());
    character(&mut surface, "3", NONE);
    assert_eq!(surface.channels().on_air(), (0, 13));
    chosen(&mut surface, kit);
    assert!(!shows(&mut surface, "1-"));
    assert_eq!(surface.chord_wake(Instant::now() + COMMIT_TIMEOUT), None, "nothing waits");

    surface.raise_osd_bank();
    character(&mut surface, "0", NONE);
    assert_eq!(surface.channels().on_air(), (0, 10));
    chosen(&mut surface, kit);
}

/// On a bank of nine a bare digit brings its channel at once, no longer
/// number being one it could begin.
fn a_bare_digit_no_longer_number_extends_brings_its_channel_at_once(kit: Kit) {
    let mut surface = surface_under(kit, WINDOW_H);
    wait_for_prompt(&mut surface);
    for _ in 2..=9 {
        character(&mut surface, "t", CTRL_SHIFT);
    }
    surface.raise_osd_bank();
    character(&mut surface, "3", NONE);
    assert_eq!(surface.channels().on_air(), (0, 3));
    chosen(&mut surface, kit);
}

/// A bare digit left alone brings its channel once the chord's own wait is
/// over, and nothing waits after it.
fn a_bare_digit_left_alone_brings_its_channel_at_the_pause(kit: Kit) {
    let n = kit.rows;
    let mut surface = loaded(kit);
    surface.raise_osd_bank();
    character(&mut surface, "1", NONE);
    let now = Instant::now();
    let deadline = surface.chord_wake(now).expect("a second digit may follow");
    assert!(deadline > now && deadline <= now + COMMIT_TIMEOUT);
    assert_eq!(surface.channels().on_air(), (0, n + 3));
    assert_eq!(surface.chord_wake(deadline), None);
    assert_eq!(surface.channels().on_air(), (0, 1));
    chosen(&mut surface, kit);
}

/// `Esc` with a number waiting lets the number go and leaves the page up
/// as it was; the next `Esc` takes it down.
fn esc_lets_a_waiting_number_go_and_leaves_it_up(kit: Kit) {
    let n = kit.rows;
    let mut surface = loaded(kit);
    let before = model(&surface);
    surface.raise_osd_bank();
    character(&mut surface, "1", NONE);
    named(&mut surface, NamedKey::Escape, NONE);
    assert_eq!(selection(&surface), Some((0, n + 3)), "up as it was");
    assert!(!shows(&mut surface, "1-"));
    assert_eq!(surface.chord_wake(Instant::now() + COMMIT_TIMEOUT), None, "nothing waits");
    assert_eq!(model(&surface), before);
    named(&mut surface, NamedKey::Escape, NONE);
    assert_eq!(surface.osd_state(), OsdState::Down);
}

/// Any other key lets a waiting number go and then does what it does: `Up`
/// moves the selection and the number never lands. A modifier pressed on
/// its own leaves it waiting. `Enter` brings the number waiting rather than
/// the selected row.
fn another_key_lets_a_waiting_number_go_and_enter_brings_it(kit: Kit) {
    let n = kit.rows;
    let mut surface = loaded(kit);
    surface.raise_osd_bank();
    character(&mut surface, "1", NONE);
    named(&mut surface, NamedKey::Shift, SHIFT);
    assert!(shows(&mut surface, "1-"), "a modifier alone");
    named(&mut surface, NamedKey::ArrowUp, NONE);
    assert_eq!(selection(&surface), Some((0, n + 2)));
    assert_eq!(surface.chord_wake(Instant::now() + COMMIT_TIMEOUT), None);
    assert_eq!(surface.channels().on_air(), (0, n + 3), "the number went");

    character(&mut surface, "1", NONE);
    named(&mut surface, NamedKey::Enter, NONE);
    assert_eq!(surface.channels().on_air(), (0, 1));
    chosen(&mut surface, kit);
}

/// `Esc`: down at once, and nothing has changed.
fn esc_takes_it_down_and_changes_nothing(kit: Kit) {
    let mut surface = loaded(kit);
    let before = model(&surface);
    surface.raise_osd_bank();
    named(&mut surface, NamedKey::PageUp, NONE);
    named(&mut surface, NamedKey::Escape, NONE);
    assert_eq!(surface.osd_state(), OsdState::Down);
    assert_eq!(model(&surface), before);
    assert_eq!(page(&surface).0, 1, "the view is back on the channel on screen");
}

/// Every other key does nothing while it is up, a window shortcut included,
/// and nothing typed by another road reaches the program. Once a choice has
/// landed, the next key is the program's.
fn every_other_key_is_held_and_after_a_choice_the_next_is_the_programs(kit: Kit) {
    let mut surface = loaded(kit);
    surface.raise_osd_bank();
    character(&mut surface, "t", CTRL_SHIFT);
    assert_eq!(surface.channels().len() as u32, kit.rows + 3, "a shortcut is inert");
    character(&mut surface, "q", NONE);
    character(&mut surface, "q", NONE);
    surface.ime_input(&Ime::Commit("zz".into()));
    named(&mut surface, NamedKey::Enter, NONE);
    for _ in 0..20 {
        surface.pump();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let glass = surface.viewport_text().join("\n");
    assert!(!glass.contains("qq") && !glass.contains("zz"), "{glass}");

    for c in ["h", "e", "l", "l", "o"] {
        character(&mut surface, c, NONE);
    }
    named(&mut surface, NamedKey::Enter, NONE);
    wait_for_title(&mut surface, "hello");
}

/// The window is resized while it is up: the page is measured again and
/// turns to keep the selected slot on view. A glass 313 px tall holds five
/// rows of Unifont at twice its 16 px.
#[test]
fn a_resize_while_up_keeps_the_selection_on_view() {
    let on_screen = MULTISYNC.rows + 3;
    let mut surface = three_pages();
    surface.raise_osd_bank();
    surface.resized(winit::dpi::PhysicalSize::new(WINDOW_W, 313));
    assert_eq!(selection(&surface), Some((0, on_screen)));
    let index = (on_screen - 1) / 5;
    assert_eq!(page(&surface), (index as i32, (5 * index + 1..=5 * index + 5).collect()));
}

/// A channel exits while it is up: it stays up and its selection stands.
fn a_channel_exiting_while_up_leaves_it_up(kit: Kit) {
    let n = kit.rows;
    let mut surface = loaded(kit);
    surface.raise_osd_bank();
    named(&mut surface, NamedKey::ArrowUp, NONE);
    end_shell(&mut surface);
    assert_eq!(surface.channels().len() as u32, n + 2);
    assert!(surface.osd_state().is_up());
    assert_eq!(selection(&surface), Some((0, n + 2)));
}

/// Under the ceefax a channel chosen with the page down shows its number,
/// the page staying down; with the page up its clock wakes a frame each
/// second, and once the number has gone nothing wakes.
#[test]
fn under_the_ceefax_a_choice_shows_the_number_and_the_clock_ticks() {
    let mut surface = surface_under(CEEFAX, WINDOW_H);
    wait_for_prompt(&mut surface);
    character(&mut surface, "t", CTRL_SHIFT);
    wait_for_prompt(&mut surface);
    assert!(!surface.osd_shown_at(Instant::now()), "opening a channel shows nothing");
    character(&mut surface, "1", CHORD);
    release_chord(&mut surface);
    let chosen = Instant::now();
    assert_eq!(surface.channels().on_air(), (0, 1));
    assert_eq!(surface.osd_state(), OsdState::Down);
    assert!(surface.osd_shown_at(chosen));
    let gone = chosen + NOTICE_HOLD + NOTICE_FADE;
    assert!(surface.osd_wake(gone).is_some(), "the frame that draws it gone");
    assert_eq!(surface.osd_wake(gone), None);

    character(&mut surface, "b", CTRL_SHIFT);
    assert!(surface.osd_state().is_up());
    let now = Instant::now();
    let tick = surface.osd_wake(now).expect("the clock's next turn");
    assert!(tick > now && tick <= now + Duration::from_secs(1), "{:?}", tick - now);
    assert_eq!(surface.osd_wake(now), Some(tick), "nothing owed before it");
    character(&mut surface, "b", CTRL_SHIFT);
    assert_eq!(surface.osd_state(), OsdState::Down);
    assert_eq!(surface.osd_wake(Instant::now()), None);
}

/// `Ctrl+PageDown` is a choice, and shows the channel it brings: its number
/// under the ceefax, its number and title on the multisync's plate.
#[test]
fn cycling_channels_shows_the_channel_it_brings() {
    for kit in [CEEFAX, MULTISYNC] {
        let mut surface = surface_under(kit, WINDOW_H);
        wait_for_prompt(&mut surface);
        character(&mut surface, "t", CTRL_SHIFT);
        wait_for_prompt(&mut surface);
        named(&mut surface, NamedKey::PageDown, ModifiersState::CONTROL);
        assert_eq!(surface.channels().on_air(), (0, 1));
        assert_eq!(surface.osd_state(), OsdState::Down);
        let title = surface.channels().slot_title(0, 1).unwrap().to_string();
        let shown = if kit.numbers { "1".to_string() } else { format!("1  {title}") };
        assert!(surface.osd_lines_at(Instant::now()).contains(&shown), "{:?}", surface.osd_lines_at(Instant::now()));
    }
}

/// Under the multisync a channel moved to another slot shows the plate, the
/// screen having nothing new to show: by the arrows with the column down,
/// and by `Shift+Enter` on it.
#[test]
fn a_moved_channel_shows_the_multisyncs_plate() {
    let mut surface = surface_under(MULTISYNC, WINDOW_H);
    wait_for_prompt(&mut surface);
    let title = surface.channels().slot_title(0, 1).unwrap().to_string();
    named(&mut surface, NamedKey::ArrowRight, CTRL_SHIFT);
    assert_eq!(surface.channels().on_air(), (0, 2));
    let later = Instant::now() + Duration::from_secs(1);
    assert_eq!(surface.osd_lines_at(later), [format!("2  {title}")]);

    character(&mut surface, "b", CTRL_SHIFT);
    named(&mut surface, NamedKey::ArrowDown, NONE);
    named(&mut surface, NamedKey::Enter, SHIFT);
    assert_eq!(surface.channels().on_air(), (0, 3));
    let later = Instant::now() + Duration::from_secs(1);
    assert_eq!(surface.osd_lines_at(later), [format!("3  {title}")]);
}

/// With nothing raised a bare digit is the program's, under each chassis,
/// and nothing shows on the glass.
#[test]
fn with_nothing_raised_bare_digits_are_the_programs() {
    for kit in [MULTISYNC, CEEFAX, TRINITRON] {
        let mut surface = surface_under(kit, WINDOW_H);
        wait_for_prompt(&mut surface);
        for _ in 2..=13 {
            character(&mut surface, "t", CTRL_SHIFT);
        }
        wait_for_prompt(&mut surface);
        character(&mut surface, "1", NONE);
        assert!(!surface.osd_shown_at(Instant::now()));
        character(&mut surface, "2", NONE);
        named(&mut surface, NamedKey::Enter, NONE);
        wait_for_title(&mut surface, "12");
        assert_eq!(surface.channels().on_air(), (0, 13));
        assert_eq!(surface.osd_state(), OsdState::Down);
    }
}

/// With the page down, an `Alt`+digit chord waiting for a second digit
/// shows `1-` in the corner under the ceefax and the trinitron, and settles
/// into the number of the channel it brings; the multisync shows nothing.
#[test]
fn a_waiting_chord_shows_in_the_corner_under_the_ceefax_and_the_trinitron() {
    for (kit, shows_it) in [(CEEFAX, true), (TRINITRON, true), (MULTISYNC, false)] {
        let mut surface = surface_under(kit, WINDOW_H);
        wait_for_prompt(&mut surface);
        for _ in 2..=13 {
            character(&mut surface, "t", CTRL_SHIFT);
        }
        wait_for_prompt(&mut surface);
        character(&mut surface, "1", CHORD);
        assert_eq!(surface.osd_lines_at(Instant::now()).contains(&"1-".to_string()), shows_it);
        character(&mut surface, "2", CHORD);
        release_chord(&mut surface);
        assert_eq!(surface.channels().on_air(), (0, 12));
        assert_eq!(surface.osd_lines_at(Instant::now()).contains(&"12".to_string()), shows_it);
        assert!(!shows(&mut surface, "1-"));

        character(&mut surface, "1", CHORD);
        release_chord(&mut surface);
        assert_eq!(surface.channels().on_air(), (0, 1));
        assert!(!shows(&mut surface, "1-"), "settled into the number");
    }
}

/// The chassis is turned on while it is up: it comes down and the drawn
/// bank stands.
#[test]
fn the_chassis_turned_on_takes_it_down() {
    let mut surface = three_pages();
    surface.raise_osd_bank();
    surface.set_config(Config::default());
    surface.redraw();
    assert!(surface.chassis().unwrap().is_shown());
    assert_eq!(surface.osd_state(), OsdState::Down);
    assert_eq!(page(&surface), (1, (12..=22).collect()), "numerals engraved again");
    assert_eq!(surface.bank_strips().rows[0].label, 1);
}

/// Raised over the find line it holds the keys ahead of it and leaves it
/// standing; taken down, the find line has them again.
#[test]
fn raised_over_the_find_line_it_leaves_the_line_standing() {
    let mut surface = surface_of_height(WINDOW_H);
    wait_for_prompt(&mut surface);
    character(&mut surface, "f", CTRL_SHIFT);
    character(&mut surface, "c", NONE);
    assert_eq!(surface.find_query(), Some("c"));
    surface.raise_osd_bank();
    character(&mut surface, "h", NONE);
    named(&mut surface, NamedKey::Escape, NONE);
    assert_eq!(surface.osd_state(), OsdState::Down);
    assert_eq!(surface.find_query(), Some("c"));
    character(&mut surface, "h", NONE);
    assert_eq!(surface.find_query(), Some("ch"));
}

/// Raised over the destination picker's page it holds the keys ahead of it
/// and leaves the page standing.
#[test]
fn raised_over_the_pickers_page_it_leaves_the_page_standing() {
    let mut surface = surface_of_height(WINDOW_H);
    wait_for_prompt(&mut surface);
    character(&mut surface, "t", CHORD | SHIFT);
    let page_on = surface.channels().on_air();
    assert_eq!(surface.channels().len(), 2);
    surface.raise_osd_bank();
    character(&mut surface, "7", NONE);
    assert!(surface.osd_state().is_up(), "a digit naming no channel chose nothing");
    named(&mut surface, NamedKey::Escape, NONE);
    assert_eq!(surface.channels().on_air(), page_on);
    assert_eq!(surface.channels().len(), 2, "the page took no digit");
    named(&mut surface, NamedKey::Escape, NONE);
    assert_eq!(surface.channels().len(), 1, "the page has its Esc again");
}

/// The drift guard for the press and the store: the same choices made on a
/// drawn bank's strips and on the OSD bank leave the same model.
#[test]
fn a_press_and_a_store_land_alike_on_a_strip_and_by_enter() {
    let mut drawn = crate::channel_bank::surface();
    let mut osd = surface_of_height(WINDOW_H);
    for surface in [&mut drawn, &mut osd] {
        wait_for_prompt(surface);
        character(surface, "t", CTRL_SHIFT);
        character(surface, "t", CTRL_SHIFT);
    }
    assert_eq!(model(&drawn), model(&osd));

    let (fifth, second) = (strip_key(&drawn, 4), strip_key(&drawn, 1));

    // A press on the empty fifth slot.
    press(&mut drawn, fifth);
    release(&mut drawn, fifth);
    osd.raise_osd_bank();
    named(&mut osd, NamedKey::ArrowDown, NONE);
    named(&mut osd, NamedKey::ArrowDown, NONE);
    named(&mut osd, NamedKey::Enter, NONE);
    assert_eq!(model(&osd), (vec![1, 2, 3, 5], (0, 5)));
    assert_eq!(model(&drawn), model(&osd));

    // The fifth stored onto the second, which swaps them.
    press(&mut drawn, fifth);
    drag(&mut drawn, second);
    release(&mut drawn, second);
    osd.raise_osd_bank();
    for _ in 0..3 {
        named(&mut osd, NamedKey::ArrowUp, NONE);
    }
    named(&mut osd, NamedKey::Enter, SHIFT);
    assert_eq!(model(&osd), (vec![1, 2, 3, 5], (0, 2)));
    assert_eq!(model(&drawn), model(&osd));
}

/// The chord, under the multisync chassis: `Ctrl+Shift+B` raises it on the
/// channel on screen and takes it down again, and as it fades after a
/// choice raises it again with its border.
#[test]
fn the_chord_raises_it_under_the_multisync_and_takes_it_down() {
    let on_screen = MULTISYNC.rows + 3;
    let mut surface = three_pages();
    character(&mut surface, "b", CTRL_SHIFT);
    assert_eq!(selection(&surface), Some((0, on_screen)));
    character(&mut surface, "b", CTRL_SHIFT);
    assert_eq!(surface.osd_state(), OsdState::Down);
    assert!(surface.chassis().is_none(), "no chassis is drawn, so nothing folds");

    character(&mut surface, "b", CTRL_SHIFT);
    named(&mut surface, NamedKey::ArrowUp, NONE);
    named(&mut surface, NamedKey::Enter, NONE);
    assert_eq!(surface.osd_state(), OsdState::Down);
    character(&mut surface, "b", CTRL_SHIFT);
    assert_eq!(selection(&surface), Some((0, on_screen - 1)), "raised again on the channel chosen");
}

/// The chord, with a chassis drawn: it folds the bank and unfolds it as it
/// always has, and raises nothing; nor does anything else raise the OSD bank
/// while the bank is folded.
#[test]
fn the_chord_with_the_chassis_on_folds_and_raises_nothing() {
    let mut surface = crate::channel_bank::surface();
    character(&mut surface, "b", CTRL_SHIFT);
    assert!(surface.chassis().unwrap().is_folded());
    assert_eq!(surface.osd_state(), OsdState::Down);
    surface.raise_osd_bank();
    assert_eq!(surface.osd_state(), OsdState::Down, "a folded bank is still a chassis");
    character(&mut surface, "b", CTRL_SHIFT);
    assert!(!surface.chassis().unwrap().is_folded());
    assert_eq!(surface.osd_state(), OsdState::Down);
}

/// A surface under the multisync chassis, a flat glass and a child running
/// `script`.
fn bare(script: &str) -> TerminalSurface {
    let session = term::SessionConfig {
        program: Some("/bin/sh".to_string()),
        args: vec!["-c".to_string(), script.to_string()],
        working_directory: None,
        env: vec![
            ("TERM".to_string(), "xterm-256color".to_string()),
            ("ENV".to_string(), String::new()),
        ],
        scrollback: 200,
        grapheme_clustering: false,
        rate: None,
    };
    let well = Well::new(80 * 9, 24 * 18, 1.0, CellSize::new(9.0, 18.0));
    let mut surface = TerminalSurface::headless(&session, well);
    let cfg = crate::flat_glass();
    surface.set_config(cfg.clone());
    surface.set_chassis(Chassis::from_config(&cfg, 720.0, 432.0));
    surface
}

/// The middle of a cell of [`bare`]'s grid, in window pixels. The grid is
/// what is left of the well once the flat glass's margin is taken off every
/// edge, centred at a whole pixel.
pub(crate) fn cell(column: u32, row: u32) -> PhysicalPosition<f64> {
    let mut well = Well::new(80 * 9, 24 * 18, 1.0, CellSize::new(9.0, 18.0));
    well.margin = app::settings::distortion_margin(&crate::flat_glass());
    let size = well.term_size();
    let left = (well.width - size.cols() as u32 * 9) / 2;
    let top = (well.height - size.rows() as u32 * 18) / 2;
    PhysicalPosition::new(
        f64::from(left + column * 9) + 4.5,
        f64::from(top + row * 18) + 9.0,
    )
}

fn pump_for(surface: &mut TerminalSurface, ms: u64) {
    let until = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < until {
        surface.pump();
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn wait_for_screen(surface: &mut TerminalSurface, text: &str) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        surface.pump();
        if surface.viewport_text().iter().any(|l| l.contains(text)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("timed out waiting for {text:?}\n{}", surface.viewport_text().join("\n"));
}

/// Every road into the session while it is up -- a key, a composition, a
/// press, a drag and its release, a middle-click paste, the wheel -- writes
/// nothing to it, and none moves the mark or the find line.
#[test]
fn while_up_no_input_reaches_the_session_the_mark_or_the_find_line() {
    let mut surface = bare("printf 'hello world\\n'; while IFS= read -r l; do echo \"[$l]\"; done");
    wait_for_screen(&mut surface, "hello world");
    surface.mouse_pressed(MouseButton::Left, cell(0, 0), NONE);
    surface.cursor_moved(cell(5, 0), NONE);
    surface.mouse_released(MouseButton::Left, cell(5, 0), NONE);
    assert_eq!(surface.last_selection(), Some("hello"));
    character(&mut surface, "f", CTRL_SHIFT);
    character(&mut surface, "w", NONE);
    assert_eq!(surface.find_query(), Some("w"));

    surface.raise_osd_bank();
    assert!(surface.osd_state().is_up());
    character(&mut surface, "x", NONE);
    surface.ime_input(&Ime::Commit("zz".into()));
    surface.mouse_pressed(MouseButton::Left, cell(6, 0), NONE);
    surface.cursor_moved(cell(11, 0), NONE);
    surface.mouse_released(MouseButton::Left, cell(11, 0), NONE);
    surface.mouse_pressed(MouseButton::Left, cell(6, 0), NONE);
    surface.mouse_released(MouseButton::Left, cell(6, 0), NONE);
    surface.mouse_pressed(MouseButton::Middle, cell(0, 2), NONE);
    surface.mouse_released(MouseButton::Middle, cell(0, 2), NONE);
    surface.mouse_wheel(MouseScrollDelta::LineDelta(0.0, 1.0), NONE);
    assert_eq!(surface.last_selection(), Some("hello"), "the mark stands");
    assert_eq!(surface.find_query(), Some("w"), "the find line stands");

    named(&mut surface, NamedKey::Escape, NONE);
    assert_eq!(surface.osd_state(), OsdState::Down);
    named(&mut surface, NamedKey::Escape, NONE);
    assert_eq!(surface.find_query(), None);
    named(&mut surface, NamedKey::Enter, NONE);
    wait_for_screen(&mut surface, "[]");
    let glass = surface.viewport_text().join("\n");
    assert!(!glass.contains("x") && !glass.contains("zz") && !glass.contains("[hello"), "{glass}");
}

/// A program that asked for the mouse hears no press, release or wheel
/// notch while it is up, and hears the wheel again once it is down.
#[test]
fn while_up_a_program_hears_no_pointer_report() {
    let mut surface = bare("printf '\\033[?1000h\\033[?1006h'; sleep 10");
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline && !surface.terminal_uses_mouse() {
        surface.pump();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(surface.terminal_uses_mouse());
    surface.raise_osd_bank();
    surface.mouse_pressed(MouseButton::Left, cell(4, 2), NONE);
    surface.cursor_moved(cell(6, 2), NONE);
    surface.mouse_released(MouseButton::Left, cell(6, 2), NONE);
    surface.mouse_wheel(MouseScrollDelta::LineDelta(0.0, 1.0), NONE);
    pump_for(&mut surface, 300);
    let glass = surface.viewport_text().join("\n");
    assert!(!glass.contains("[<"), "{glass}");

    named(&mut surface, NamedKey::Escape, NONE);
    surface.mouse_wheel(MouseScrollDelta::LineDelta(0.0, 1.0), NONE);
    wait_for_screen(&mut surface, "[<64;");
}

/// On the alternate screen the wheel is arrow keys to the program, which
/// it holds as it holds the keys.
#[test]
fn while_up_the_wheel_sends_no_arrows() {
    let mut surface = bare("printf '\\033[?1049hready'; sleep 10");
    wait_for_screen(&mut surface, "ready");
    surface.raise_osd_bank();
    surface.mouse_wheel(MouseScrollDelta::LineDelta(0.0, 1.0), NONE);
    pump_for(&mut surface, 300);
    let glass = surface.viewport_text().join("\n");
    assert!(!glass.contains("^["), "{glass}");

    named(&mut surface, NamedKey::Escape, NONE);
    surface.mouse_wheel(MouseScrollDelta::LineDelta(0.0, 1.0), NONE);
    wait_for_screen(&mut surface, "^[");
}

/// Two banks under a live tmux: home, with the carrier on slot 2, and the
/// attachment, left on its second window, home on the air.
#[cfg(unix)]
mod two_banks {
    use super::*;
    use crate::tmux_flow::{attach, have_tmux, pump_until, shell, Server};

    /// Arranged on a drawn bank, which a test then turns to the multisync if
    /// it wants none.
    fn surface(server: &Server) -> (TerminalSurface, u32) {
        std::env::remove_var("TMUX");
        let well = Well::new(720, 730, 1.0, CellSize::new(9.0, 18.0));
        let mut surface = TerminalSurface::headless(&shell(), well);
        surface.set_chassis(Chassis::from_config(&Config::default(), 720.0, 730.0));
        surface.new_channel();
        let bank = attach(&mut surface, server);
        assert_eq!(surface.channels().on_air(), (bank, 1));
        surface.press_slot(2);
        named(&mut surface, NamedKey::PageUp, CHORD);
        assert_eq!(surface.channels().on_air(), (0, 2));
        (surface, bank)
    }

    fn hide(surface: &mut TerminalSurface) {
        surface.set_config(multisync());
        surface.redraw();
        assert!(surface.chassis().is_none());
    }

    /// The drift guard for crossing banks: the drawn bank's step onto
    /// another bank and the OSD bank's `PageDown` then `Enter` put the same
    /// channel on the air. On the way, a store cannot land on another
    /// bank's page and leaves the OSD bank up.
    #[test]
    fn a_crossing_lands_alike_by_the_pager_and_by_page_down_then_enter() {
        if !have_tmux() {
            return;
        }
        let server = Server::start();
        server.run(&["new-window", "-t", "one", "-n", "second"]);
        let (mut surface, bank) = surface(&server);

        named(&mut surface, NamedKey::PageDown, CHORD);
        let stepped = surface.channels().on_air();
        assert_eq!(stepped, (bank, 2), "the bank comes back on the window it was left on");
        named(&mut surface, NamedKey::PageUp, CHORD);
        assert_eq!(surface.channels().on_air(), (0, 2));

        hide(&mut surface);
        surface.raise_osd_bank();
        named(&mut surface, NamedKey::PageDown, NONE);
        assert_eq!(selection(&surface), Some((bank, 2)));
        assert_eq!(surface.channels().on_air(), (0, 2), "a page of another bank is only on view");
        named(&mut surface, NamedKey::Enter, SHIFT);
        character(&mut surface, "3", CHORD | SHIFT);
        release_chord(&mut surface);
        assert_eq!(surface.channels().on_air(), (0, 2));
        assert!(surface.osd_state().is_up(), "a store onto another bank cannot land");
        named(&mut surface, NamedKey::Enter, NONE);
        assert_eq!(surface.channels().on_air(), stepped);
    }

    /// The bank on view goes while it is up: the view returns to the bank on
    /// screen.
    #[test]
    fn the_bank_on_view_going_returns_the_view_to_the_bank_on_screen() {
        if !have_tmux() {
            return;
        }
        let server = Server::start();
        server.run(&["new-window", "-t", "one", "-n", "second"]);
        let (mut surface, bank) = surface(&server);
        hide(&mut surface);
        surface.raise_osd_bank();
        named(&mut surface, NamedKey::PageDown, NONE);
        assert_eq!(selection(&surface), Some((bank, 2)));
        server.run(&["kill-session", "-t", "one"]);
        pump_until(&mut surface, "the bank to collapse", |s| s.channels().banks().len() == 1);
        assert!(surface.osd_state().is_up());
        assert_eq!(selection(&surface), Some(surface.channels().on_air()));
    }
}
