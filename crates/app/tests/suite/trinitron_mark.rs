//! The trinitron's channel mark end to end through the surface the binary
//! runs: its chord shows the mark and leaves every key to the program, the
//! chord again hides it, the user's own channel choice shows it, a channel
//! exiting shows nothing, and once it has gone nothing wakes for it. Nothing
//! here draws; whether the mark is on the glass is read through the surface.

use std::time::{Duration, Instant};

use app::osd::OsdState;
use app::overlay::{NOTICE_FADE, NOTICE_HOLD};
use app::window::TerminalSurface;
use app::window_host::Surface;
use chassis::Chassis;
use config::Config;
use term::{CellSize, Well};
use winit::keyboard::{ModifiersState, NamedKey};

use crate::channel_bank::{
    character, end_shell, named, release_chord, scripted, wait_for_prompt, CELL_H, CELL_W, CHORD,
    CTRL_SHIFT, WINDOW_H, WINDOW_W,
};

const NONE: ModifiersState = ModifiersState::empty();

fn trinitron() -> Config {
    let mut cfg = Config::default();
    cfg.chassis = config::presets::chassis_kit(config::ChassisName::Trinitron);
    cfg
}

/// A surface under the trinitron, each channel running `session`.
fn surface(session: &term::SessionConfig) -> TerminalSurface {
    let well = Well::new(WINDOW_W, WINDOW_H, 1.0, CellSize::new(CELL_W, CELL_H));
    let mut surface = TerminalSurface::headless(session, well);
    let cfg = trinitron();
    surface.set_chassis(Chassis::from_config(&cfg, f64::from(WINDOW_W), f64::from(WINDOW_H)));
    surface.set_config(cfg);
    surface.redraw();
    assert!(surface.chassis().is_none(), "the trinitron draws no chassis");
    surface
}

fn shown(surface: &mut TerminalSurface) -> bool {
    surface.osd_shown_at(Instant::now())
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

/// The chord shows the mark and takes no key: `Esc`, an arrow and a letter
/// typed under it reach the program, and the glass holds only what the
/// session sent.
#[test]
fn the_chord_shows_the_mark_and_the_keys_stay_the_programs() {
    let mut session = scripted();
    session.args[1] =
        "echo ready; while IFS= read -r l; do printf '[%s]\\n' \"$l\" | cat -v; done".to_string();
    let mut surface = surface(&session);
    wait_for_screen(&mut surface, "ready");
    assert!(!shown(&mut surface), "never shown of its own accord");

    character(&mut surface, "b", CTRL_SHIFT);
    assert!(shown(&mut surface));
    assert_eq!(surface.osd_state(), OsdState::Down, "it takes no keys");
    named(&mut surface, NamedKey::Escape, NONE);
    named(&mut surface, NamedKey::ArrowUp, NONE);
    character(&mut surface, "x", NONE);
    named(&mut surface, NamedKey::Enter, NONE);
    wait_for_screen(&mut surface, "[^[^[[Ax]");
    assert!(shown(&mut surface), "typing leaves it showing");
}

/// The chord pressed while the mark shows takes it away, as DISPLAY did.
#[test]
fn the_chord_again_hides_the_mark() {
    let mut surface = surface(&scripted());
    wait_for_prompt(&mut surface);
    character(&mut surface, "b", CTRL_SHIFT);
    assert!(shown(&mut surface));
    character(&mut surface, "b", CTRL_SHIFT);
    assert!(!shown(&mut surface));
    assert_eq!(surface.osd_wake(Instant::now()), None, "nothing left to wake for");
}

/// `Alt+digit` shows the mark, and `Alt+Shift+digit` too; once it has
/// faded one frame draws it gone and nothing wakes for it after.
#[test]
fn a_channel_chosen_shows_the_mark_until_it_fades() {
    let mut surface = surface(&scripted());
    wait_for_prompt(&mut surface);
    character(&mut surface, "t", CTRL_SHIFT);
    wait_for_prompt(&mut surface);
    assert_eq!(surface.channels().on_air(), (0, 2));
    assert!(!shown(&mut surface), "opening a channel shows nothing");

    character(&mut surface, "1", CHORD);
    release_chord(&mut surface);
    assert_eq!(surface.channels().on_air(), (0, 1));
    let chosen = Instant::now();
    assert!(shown(&mut surface));
    assert_eq!(surface.osd_state(), OsdState::Down);

    let gone = chosen + NOTICE_HOLD + NOTICE_FADE;
    assert!(!surface.osd_shown_at(gone));
    assert!(surface.osd_wake(gone).is_some(), "the frame that draws it gone");
    assert_eq!(surface.osd_wake(gone), None);
    assert_eq!(surface.osd_wake(gone + NOTICE_HOLD), None);
    assert!(!shown(&mut surface), "the mark has gone");

    character(&mut surface, "5", CHORD | ModifiersState::SHIFT);
    release_chord(&mut surface);
    assert_eq!(surface.channels().on_air(), (0, 5));
    assert!(shown(&mut surface), "a store is the user's choice too");
}

/// `Ctrl+PageDown` is the user's choice: with two channels it shows the mark
/// of the channel it brings, with one it moves nothing and shows nothing.
#[test]
fn cycling_channels_shows_the_mark_only_when_it_moves() {
    let mut surface = surface(&scripted());
    wait_for_prompt(&mut surface);
    named(&mut surface, NamedKey::PageDown, ModifiersState::CONTROL);
    assert_eq!(surface.channels().on_air(), (0, 1));
    assert!(!shown(&mut surface), "a single channel has nowhere to go");
    assert_eq!(surface.osd_wake(Instant::now()), None);

    character(&mut surface, "t", CTRL_SHIFT);
    wait_for_prompt(&mut surface);
    assert_eq!(surface.channels().on_air(), (0, 2));
    assert!(!shown(&mut surface));
    named(&mut surface, NamedKey::PageDown, ModifiersState::CONTROL);
    assert_eq!(surface.channels().on_air(), (0, 1));
    assert!(shown(&mut surface));
    assert_eq!(surface.osd_state(), OsdState::Down);
}

/// A channel exiting brings another to the screen, and shows nothing.
#[test]
fn a_channel_exiting_shows_nothing() {
    let mut surface = surface(&scripted());
    wait_for_prompt(&mut surface);
    character(&mut surface, "t", CTRL_SHIFT);
    wait_for_prompt(&mut surface);
    end_shell(&mut surface);
    assert_eq!(surface.channels().on_air(), (0, 1));
    assert!(!shown(&mut surface));
    assert_eq!(surface.osd_wake(Instant::now()), None);
}
