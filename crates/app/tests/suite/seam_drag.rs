//! The seam drag, end to end through the surface the binary runs: a pointer
//! sequence in window pixels re-fits the channel bank, the new character count
//! reaches the config file, and the reload that comes back is a no-op rather
//! than a jump.
//!
//! Every piece is proven one crate down: `chassis::seam` holds the drag law,
//! `chassis::Chassis` holds the re-measurement, `config::toml::write_key` holds
//! the file mechanics. What is
//! not proven down there is that they are wired to each other and to a real
//! settings handle, which is what this drives.
//!
//! No window and no display: `TerminalSurface::headless` plus an explicit
//! chassis is the whole rig, the same way `pointer.rs` drives the grid.

use std::fs;
use std::sync::Arc;
use std::time::{Duration, Instant};

use app::overlay::GridSize;
use app::settings::SettingsHandle;
use app::window_host::Surface;
use app::window::TerminalSurface;
use chassis::Chassis;
use config::Config;
use term::{CellSize, SessionConfig, Well};
use winit::dpi::PhysicalPosition;
use winit::event::MouseButton;
use winit::keyboard::ModifiersState;

const CELL_W: f64 = 9.0;
const CELL_H: f64 = 18.0;
/// The window, in physical pixels at scale factor 1. Wide enough that the
/// drags below are legal ones: the seam stops where the well would fall
/// under the eighty columns of this rig's 9 px cell, which is 774 px of the
/// window ([`WELL_MINIMUM`]) before the bank has taken anything at all.
const WINDOW_W: u32 = 1440;
const WINDOW_H: u32 = 768;

/// This rig's well floor: `term::FLOOR_COLS` x `term::FLOOR_ROWS` cells of
/// 9 x 18, plus what comes off each axis before any of them are counted. That
/// is the default profile's distortion margin, 8.97 px a side, and the frame
/// the annunciator stands over a well of this size: the setting's 0.015 times
/// the screen scale (`normalized_screen_scale`, 1024 over the mean of the
/// well's sides, 623 here) is a frame size of 0.0247, which covers 2 * 774 *
/// 0.0247 / 1.049 = 36.4 px of its width and 22.2 of its height. With the
/// margin's 17.9 they round to 54 and 40.
const WELL_MINIMUM: (i32, i32) = (720 + 54, 432 + 40);

/// The shipped profile's bank: the annunciator's furniture around twelve
/// characters of the measured Cozette cell, the face that chassis letters
/// its bank in.
const STOCK_BANK: u32 = 205;

fn scripted() -> SessionConfig {
    SessionConfig {
        program: Some("/bin/sh".to_string()),
        args: vec!["-c".to_string(), "sleep 30".to_string()],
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

fn surface() -> TerminalSurface {
    let well = Well::new(
        WINDOW_W,
        WINDOW_H,
        1.0,
        CellSize::new(CELL_W as f32, CELL_H as f32),
    );
    TerminalSurface::headless(&scripted(), well)
}

fn none() -> ModifiersState {
    ModifiersState::empty()
}

fn at(x: f64) -> PhysicalPosition<f64> {
    PhysicalPosition::new(x, f64::from(WINDOW_H) / 2.0)
}

fn chassis(cfg: &Config) -> Option<Chassis> {
    Chassis::from_config(cfg, f64::from(WINDOW_W), f64::from(WINDOW_H))
}

/// Drag the seam from where it stands to `to`, the way a hand does it.
fn drag(surface: &mut TerminalSurface, from: f64, to: f64) {
    surface.mouse_pressed(MouseButton::Left, at(from), none());
    // Several motions, not one: the drag law is absolute rather than
    // accumulated, and a single jump would not tell the two apart.
    let steps = 8;
    for step in 1..=steps {
        let x = from + (to - from) * f64::from(step) / f64::from(steps);
        surface.cursor_moved(at(x), none());
    }
    surface.mouse_released(MouseButton::Left, at(to), none());
}

fn wait_until(mut done: impl FnMut() -> bool, what: &str) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if done() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out waiting for {what}");
}

#[test]
fn a_drag_re_fits_the_bank_writes_the_count_and_survives_the_reload() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("config.toml");
    // A file with a comment and an unrelated key, so the write is held to the
    // config contract rather than only to landing the number.
    fs::write(
        &path,
        "# the appliance\n[general]\nled_characters = 12  # twelve\n\n[screen]\nbloom = 0.4\n",
    )
    .expect("seed the config");

    let settings = Arc::new(SettingsHandle::spawn(path.clone(), |_, _, _| {}).expect("watcher"));
    let cfg = settings.current();
    assert_eq!(cfg.general.led_characters, 12);

    let mut surface = surface();
    surface.set_settings(Arc::clone(&settings));
    surface.set_chassis(chassis(&cfg));

    // The window is divided: the bank takes its column and the glass takes the
    // rest, which is what the session was resized to.
    assert_eq!(surface.chassis().unwrap().bank_width(), STOCK_BANK);
    assert_eq!(
        surface.chassis().unwrap().layout().crt.width,
        f64::from(WINDOW_W - STOCK_BANK)
    );

    // Grab the seam at the bank's own edge and pull it right to x = 400.
    // The characters-for-width formula: 12 + round((400 - 205) / 9) = 34
    // characters, and the bank width that count implies is
    // 3 + 46 + 16 + round(6 * 36 * 1.5) + 14 = 403.
    drag(&mut surface, f64::from(STOCK_BANK), 400.0);
    assert_eq!(surface.chassis().unwrap().bank_width(), 403);

    // The file is the source of truth, so the drag is not real until it is
    // there -- and it is there as one changed value in a file otherwise
    // untouched, comment and all.
    wait_until(
        || fs::read_to_string(&path).unwrap().contains("= 34"),
        "the drag to reach the config file",
    );
    let written = fs::read_to_string(&path).unwrap();
    assert_eq!(
        written,
        "# the appliance\n[general]\nled_characters = 34  # twelve\n\n[screen]\nbloom = 0.4\n"
    );

    // ...and it comes back through the ordinary reload, carrying what the
    // chassis already holds, so nothing jumps.
    wait_until(
        || settings.current().general.led_characters == 34,
        "the watcher to publish the new count",
    );
    surface.redraw();
    assert_eq!(surface.chassis().unwrap().bank_width(), 403);
}

#[test]
fn a_press_the_seam_took_never_also_marks_the_screen() {
    let mut surface = surface();
    surface.set_chassis(chassis(&Config::default()));

    // On the grab strip: the seam's, and the grid sees nothing.
    surface.mouse_pressed(MouseButton::Left, at(f64::from(STOCK_BANK)), none());
    surface.cursor_moved(at(500.0), none());
    surface.mouse_released(MouseButton::Left, at(500.0), none());
    assert_eq!(surface.last_selection(), None);
    assert!(surface.chassis().unwrap().bank_width() > STOCK_BANK);

    // Off it, out on the glass: the grid's, and the bank does not move.
    let width = surface.chassis().unwrap().bank_width();
    surface.mouse_pressed(MouseButton::Left, at(700.0), none());
    surface.cursor_moved(at(800.0), none());
    surface.mouse_released(MouseButton::Left, at(800.0), none());
    assert_eq!(surface.chassis().unwrap().bank_width(), width);
}

#[test]
fn an_osd_chassis_has_no_seam_and_no_column() {
    let mut cfg = Config::default();
    cfg.chassis = config::presets::chassis_kit(config::ChassisName::Multisync);
    let mut surface = surface();
    surface.set_chassis(chassis(&cfg));
    surface.set_config(cfg);
    surface.redraw();

    // No chassis is drawn, so there is no bank, and the window's floor is
    // the well's alone.
    assert!(surface.chassis().is_none());
    assert_eq!(surface.bank_minimum(), 0);

    // The well is the whole window, and a drag where a bank's boundary would
    // have been moves nothing.
    let window = winit::dpi::PhysicalSize::new(WINDOW_W, WINDOW_H);
    let grid = surface.grid_size(window);
    drag(&mut surface, f64::from(STOCK_BANK), 400.0);
    assert!(surface.chassis().is_none());
    assert_eq!(surface.grid_size(window), grid);
}

#[test]
fn a_fold_gives_the_well_the_whole_window_and_an_unfold_the_bank_back() {
    let mut surface = surface();
    surface.set_chassis(chassis(&Config::default()));
    assert_eq!(surface.chassis().unwrap().bank_width(), STOCK_BANK);

    assert!(surface.toggle_bank_fold());
    let bank = surface.chassis().unwrap();
    assert!(bank.is_folded());
    assert!(!bank.is_shown());
    assert_eq!(bank.bank_width(), 0);
    assert_eq!(bank.layout().crt.width, f64::from(WINDOW_W));
    assert_eq!(bank.min_inner_size(), WELL_MINIMUM);
    // A drag where the seam stood moves nothing while the bank is folded.
    drag(&mut surface, f64::from(STOCK_BANK), 400.0);
    assert_eq!(surface.chassis().unwrap().bank_width(), 0);

    assert!(surface.toggle_bank_fold());
    let bank = surface.chassis().unwrap();
    assert!(!bank.is_folded());
    assert_eq!(bank.bank_width(), STOCK_BANK);
}

#[test]
fn a_fold_takes_this_windows_hint_down_and_leaves_the_next_windows_bank_standing() {
    let mut surface = surface();
    surface.set_chassis(chassis(&Config::default()));
    let least = surface.chassis().unwrap().min_bank_width();
    assert!(least > 0);
    assert_eq!(surface.bank_minimum(), least);
    let opening = surface.chassis().unwrap().opening_bank();
    assert_eq!(opening, (STOCK_BANK, least));

    // Folded, this window keeps no bank; a window opened next still opens
    // with one, and the window host is told the same bank it was.
    assert!(surface.toggle_bank_fold());
    assert_eq!(surface.bank_minimum(), 0);
    assert_eq!(surface.chassis().unwrap().opening_bank(), opening);

    assert!(surface.toggle_bank_fold());
    assert_eq!(surface.bank_minimum(), least);
}

#[test]
fn the_size_badge_counts_the_grid_the_session_is_given() {
    let window = winit::dpi::PhysicalSize::new(WINDOW_W, WINDOW_H);
    let mut surface = surface();
    surface.set_chassis(chassis(&Config::default()));
    // 1440 less the 205 px bank is a well of 1235. The frame over it is the
    // setting's 0.015 times the screen scale 1024 / 1001.5, a frame size of
    // 0.0153, covering 36.8 px of its width and 22.9 of its height. With 8.97
    // px of margin a side they round to 55 and 41. 1235 less 55 is 1180, which
    // is 131 columns of this rig's 9 px cell; 768 less 41 is 727, which is 40
    // rows of its 18.
    // The whole window divided by the cell would say 160x42.
    assert_eq!(
        surface.grid_size(window),
        GridSize {
            columns: 131,
            rows: 40
        }
    );

    // Folded, the well is the whole window. The setting gives a frame size of
    // 0.015 * 1024 / 1104 = 0.0139, which lays the glass over the moulding, so
    // the frame opens to the 0.0148 that clears it:
    // 41.5 px of the width and 22.1 of the height, 59 and 40 with the margin.
    // 1440 less 59 is 1381, 153 columns; 768 less 40 is 728, 40 rows.
    assert!(surface.toggle_bank_fold());
    assert_eq!(
        surface.grid_size(window),
        GridSize {
            columns: 153,
            rows: 40
        }
    );
}

#[test]
fn a_fold_mid_drag_ends_the_drag_where_the_hand_left_it() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("config.toml");
    let seed = "[general]\nled_characters = 12\n";
    fs::write(&path, seed).expect("seed the config");
    let settings = Arc::new(SettingsHandle::spawn(path.clone(), |_, _, _| {}).expect("watcher"));

    let mut surface = surface();
    surface.set_settings(Arc::clone(&settings));
    surface.set_chassis(chassis(&settings.current()));

    // Out to x = 400, which lands 34 characters (see the first test), then
    // the fold chord with the button still down. The motions after it are
    // over a bank nobody can see and land nothing.
    surface.mouse_pressed(MouseButton::Left, at(f64::from(STOCK_BANK)), none());
    surface.cursor_moved(at(300.0), none());
    surface.cursor_moved(at(400.0), none());
    assert_eq!(surface.chassis().unwrap().bank_width(), 403);
    assert!(surface.toggle_bank_fold());
    surface.cursor_moved(at(600.0), none());
    surface.cursor_moved(at(900.0), none());
    surface.mouse_released(MouseButton::Left, at(900.0), none());

    // The release writes what the drag had landed before the fold.
    wait_until(
        || fs::read_to_string(&path).unwrap() != seed,
        "the drag to reach the config file",
    );
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "[general]\nled_characters = 34\n"
    );
    assert!(surface.toggle_bank_fold());
    assert_eq!(surface.chassis().unwrap().bank_width(), 403);
}

/// Under an OSD chassis there is nothing to fold, and the chord raises the
/// OSD bank in its place. A surface standing in no chassis at all has no OSD
/// bank to raise either.
#[test]
fn a_fold_under_an_osd_chassis_raises_the_osd_bank() {
    let mut bare = surface();
    assert!(bare.toggle_bank_fold());
    assert!(!bare.osd_state().is_up());

    let mut cfg = Config::default();
    cfg.chassis = config::presets::chassis_kit(config::ChassisName::Multisync);
    let mut surface = surface();
    surface.set_config(cfg.clone());
    surface.set_chassis(chassis(&cfg));
    assert!(surface.toggle_bank_fold());
    assert!(surface.osd_state().is_up());
    assert!(surface.chassis().is_none());
}

#[test]
fn a_drag_with_no_settings_moves_the_bank_and_writes_nothing() {
    // `--default-settings` is the contract's "never touch the user's real
    // config" switch, and a surface run under it has no handle at all. The
    // appliance still resizes; the drag simply does not outlive the process.
    let mut surface = surface();
    surface.set_chassis(chassis(&Config::default()));
    drag(&mut surface, f64::from(STOCK_BANK), 400.0);
    assert_eq!(surface.chassis().unwrap().bank_width(), 403);
}

