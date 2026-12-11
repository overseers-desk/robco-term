//! A mark left on the glass covers what a copy yields: once the session
//! rewrites the cells under a finished selection, the mark goes and PRIMARY
//! keeps the text that was selected. Run under both selection models.

use std::fs;
use std::sync::Arc;
use std::time::{Duration, Instant};

use app::settings::SettingsHandle;
use app::shell::Surface;
use app::window::TerminalSurface;
use term::{CellSize, SessionConfig, Viewport};
use winit::dpi::PhysicalPosition;
use winit::event::MouseButton;
use winit::keyboard::ModifiersState;

const CELL_W: f64 = 9.0;
const CELL_H: f64 = 18.0;

/// A child that puts `TARGET alpha beta` on the top row, then answers each
/// command it is fed: `over` writes BRAVO over alpha in place, `same`
/// writes alpha over itself, `line` prints a line below, `alt` enters the
/// alternate screen. Each answer ends with a marker to wait for.
fn scripted() -> SessionConfig {
    let script = "stty -echo 2>/dev/null; printf '\\033[H\\033[2JTARGET alpha beta\\n'; \
         n=0; while IFS= read -r c; do n=$((n+1)); case $c in \
         over) printf '\\0337\\033[1;8HBRAVO\\0338' ;; \
         same) printf '\\0337\\033[1;8Halpha\\0338' ;; \
         alt) printf '\\033[?1049h' ;; \
         esac; echo ack-$n; done";
    SessionConfig {
        program: Some("/bin/sh".to_string()),
        args: vec!["-c".to_string(), script.to_string()],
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

struct Rig {
    surface: TerminalSurface,
    sent: usize,
    // Held for the watcher's lifetime.
    _dir: tempfile::TempDir,
}

impl Rig {
    fn new(model: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(
            &path,
            format!(
                "[general]\nselection_model = \"{model}\"\n\
                 [chassis]\nshown = false\n\
                 [screen]\nmargin = 0.0\nscreen_curvature = 0.0\nscreen_radius = 0.0\nframe_size = 0.0\n"
            ),
        )
        .unwrap();
        let handle = Arc::new(SettingsHandle::spawn(path, |_, _, _| {}).expect("watcher should start"));
        let viewport = Viewport::new(
            80 * CELL_W as u32,
            24 * CELL_H as u32,
            1.0,
            CellSize::new(CELL_W as f32, CELL_H as f32),
        );
        let mut surface = TerminalSurface::headless(&scripted(), viewport);
        surface.set_settings(handle);
        let mut rig = Rig {
            surface,
            sent: 0,
            _dir: dir,
        };
        rig.wait_for("TARGET alpha beta");
        rig
    }

    fn wait_for(&mut self, text: &str) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            self.surface.pump();
            if self.surface.viewport_text().iter().any(|l| l.contains(text)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!(
            "timed out waiting for {text:?}\n--- screen ---\n{}",
            self.surface.viewport_text().join("\n")
        );
    }

    /// Feed the child one command and pump until it has answered.
    fn send(&mut self, command: &str) {
        self.surface.write(format!("{command}\n").as_bytes());
        self.sent += 1;
        let ack = format!("ack-{}", self.sent);
        self.wait_for(&ack);
    }

    /// Press on the 'a' of alpha (column 7) and drag one past its end.
    fn drag_over_alpha(&mut self) {
        self.surface.mouse_pressed(MouseButton::Left, at(7, 0), none());
        self.surface.cursor_moved(at(12, 0), none());
    }

    fn release(&mut self) {
        self.surface.mouse_released(MouseButton::Left, at(12, 0), none());
    }

    fn select_alpha(&mut self) {
        self.drag_over_alpha();
        self.release();
        assert_eq!(self.surface.last_selection(), Some("alpha"));
        assert!(self.surface.marked_range().is_some());
    }
}

fn at(column: u32, row: u32) -> PhysicalPosition<f64> {
    PhysicalPosition::new(
        f64::from(column) * CELL_W + CELL_W / 2.0,
        f64::from(row) * CELL_H + CELL_H / 2.0,
    )
}

fn none() -> ModifiersState {
    ModifiersState::empty()
}

const MODELS: [&str; 2] = ["konsole", "rio"];

#[test]
fn text_rewritten_under_a_finished_selection_takes_the_mark_away() {
    for model in MODELS {
        let mut rig = Rig::new(model);
        rig.select_alpha();
        rig.send("over");
        rig.wait_for("TARGET BRAVO beta");
        assert_eq!(rig.surface.marked_range(), None, "{model}: the mark outlived its text");
        assert_eq!(rig.surface.last_selection(), Some("alpha"), "{model}");
    }
}

#[test]
fn the_same_text_written_again_keeps_the_mark() {
    for model in MODELS {
        let mut rig = Rig::new(model);
        rig.select_alpha();
        rig.send("same");
        assert!(rig.surface.marked_range().is_some(), "{model}");
    }
}

#[test]
fn output_elsewhere_keeps_the_mark() {
    for model in MODELS {
        let mut rig = Rig::new(model);
        rig.select_alpha();
        rig.send("line");
        assert!(rig.surface.marked_range().is_some(), "{model}");
    }
}

#[test]
fn the_other_screen_takes_the_mark_away() {
    for model in MODELS {
        let mut rig = Rig::new(model);
        rig.select_alpha();
        rig.send("alt");
        assert_eq!(rig.surface.marked_range(), None, "{model}");
        assert_eq!(rig.surface.last_selection(), Some("alpha"), "{model}");
    }
}

/// While the button is down the mark is the gesture's, and the release
/// reads whatever the cells hold then.
#[test]
fn a_rewrite_during_the_drag_leaves_the_gesture_alone() {
    for model in MODELS {
        let mut rig = Rig::new(model);
        rig.drag_over_alpha();
        rig.send("over");
        rig.wait_for("TARGET BRAVO beta");
        assert!(rig.surface.marked_range().is_some(), "{model}");
        rig.release();
        assert_eq!(rig.surface.last_selection(), Some("BRAVO"), "{model}");
        assert!(rig.surface.marked_range().is_some(), "{model}");
    }
}
