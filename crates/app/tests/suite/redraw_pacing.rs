//! The output governor: child output asks for at most one frame per
//! `EFFECTS_BASE_FRAME` (60 Hz), however fast the PTY poll runs.
//!
//! The PTY is polled at ~125 Hz, and before the governor a flood painted at
//! that rate, though a 60 Hz panel never shows most of those frames
//! (measured at present-interval p50 = 3.3 ms during a `seq 1 200000` flood
//! on real hardware). A headless
//! surface has no glass, so the effects clock stays out of the way and the
//! ticks below isolate the governor.

use std::time::{Duration, Instant};

use app::window_host::Surface;
use app::window::{TerminalSurface, EFFECTS_BASE_FRAME};
use term::{CellSize, SessionConfig, Well};

fn surface() -> TerminalSurface {
    let config = SessionConfig {
        program: Some("/bin/cat".to_string()),
        args: vec![],
        working_directory: None,
        env: vec![("TERM".to_string(), "xterm-256color".to_string())],
        scrollback: 100,
        grapheme_clustering: false,
        rate: None,
    };
    let well = Well::new(720, 490, 1.0, CellSize::new(9.0, 18.0));
    TerminalSurface::headless(&config, well)
}

#[test]
fn a_flood_of_output_buys_one_frame_per_cadence_not_one_per_tick() {
    let mut surface = surface();
    surface.write(b"first\r");

    // Tick until the echo lands and buys its frame. The stamp is taken
    // before the tick that redraws, so it is no later than the clock the
    // governor dated the frame by.
    let deadline = Instant::now() + Duration::from_secs(10);
    let bought = loop {
        assert!(Instant::now() < deadline, "cat never echoed");
        let stamp = Instant::now();
        if surface.tick().redraw {
            break stamp;
        }
        std::thread::sleep(Duration::from_millis(2));
    };

    // More output, immediately. The next frame is not due until a cadence
    // after the one just bought, so however many ticks run before then,
    // the one that redraws comes no sooner than that. Measured between
    // stamps rather than counted inside a window, because how many ticks
    // fit in a window, and whether a window ends before the cadence does,
    // is the scheduler's to decide. The pending output is not dropped
    // either: the frame it waited for is the one this loop ends on.
    surface.write(b"second\r");
    let deadline = Instant::now() + Duration::from_secs(10);
    let after = loop {
        assert!(
            Instant::now() < deadline,
            "the pending output never got its frame"
        );
        let redraw = surface.tick().redraw;
        let stamp = Instant::now();
        if redraw {
            break stamp;
        }
    };
    let waited = after.duration_since(bought);
    assert!(
        waited >= EFFECTS_BASE_FRAME,
        "output redrew {waited:?} after the frame it already bought, inside \
         the {EFFECTS_BASE_FRAME:?} cadence"
    );
}

/// A synchronized update the child begins and never ends holds its output off
/// the glass until the update's deadline, and the pump that ends it there
/// answers that the visible channel changed, though it read nothing new: the
/// glass would otherwise keep the screen from before the update until
/// something else redrew it.
#[test]
fn an_update_left_to_time_out_is_answered_as_change() {
    // A child that hands back exactly what it is sent, so the test decides
    // which read carries the update's start and which its output.
    let config = SessionConfig {
        program: Some("/bin/sh".to_string()),
        args: vec![
            "-c".to_string(),
            "stty raw -echo; printf READY; exec cat".to_string(),
        ],
        working_directory: None,
        env: vec![("TERM".to_string(), "xterm-256color".to_string())],
        scrollback: 100,
        grapheme_clustering: false,
        rate: None,
    };
    let well = Well::new(720, 490, 1.0, CellSize::new(9.0, 18.0));
    let mut surface = TerminalSurface::headless(&config, well);
    let shown = |s: &TerminalSurface, text: &str| s.viewport_text().join("\n").contains(text);
    let pump_until = |surface: &mut TerminalSurface, bytes: usize, what: &str| {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut read = 0;
        while read < bytes {
            assert!(Instant::now() < deadline, "{what} never came back");
            read += surface.pump();
            std::thread::sleep(Duration::from_millis(2));
        }
    };

    let deadline = Instant::now() + Duration::from_secs(10);
    while !shown(&surface, "READY") {
        assert!(Instant::now() < deadline, "the child never came up");
        surface.pump();
        std::thread::sleep(Duration::from_millis(5));
    }
    let begin = b"\x1b[?2026h";
    surface.write(begin);
    pump_until(&mut surface, begin.len(), "the update's start");
    surface.write(b"HELD");
    pump_until(&mut surface, 4, "the update's output");
    // The glass holds while the visible channel's update is open; there is
    // no glass here, so this asks the session.
    let open = |s: &TerminalSurface| {
        s.channels().session().map(|session| session.term().synchronized_output())
    };
    assert_eq!(open(&surface), Some(true), "the update ended before its deadline");

    // Past the update's deadline, with the child writing nothing more.
    std::thread::sleep(term::rio_vt::crosswords::SYNC_UPDATE_TIMEOUT);
    let answered = surface.pump();
    assert_eq!(open(&surface), Some(false), "the pump past the deadline left the update open");
    assert!(
        answered > 0,
        "the pump that ended the held update answered no change"
    );
}
