//! The sidebar chassis end to end through the surface the binary runs: the
//! bank lettered in the glass's left columns, the session in the columns to
//! their right, and the pointer, the pager and the profile all agreeing on
//! where the one ends and the other begins.
//!
//! Headless, flat glass and no frame, so a window pixel is a cell by plain
//! arithmetic. The window is 120 columns wide, of which the stock sidebar
//! takes `led_characters + 4`.

use std::time::{Duration, Instant};

use app::window::TerminalSurface;
use app::window_host::Surface;
use chassis::Chassis;
use config::{ChassisName, Config};
use term::rio_vt::crosswords::grid::Dimensions;
use term::{CellSize, SessionConfig, Well};
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{MouseButton, MouseScrollDelta};
use winit::keyboard::ModifiersState;

use crate::channel_bank::{character, release_chord, CHORD, CTRL_SHIFT};

const CELL_W: u32 = 9;
const CELL_H: u32 = 18;
const WINDOW_W: u32 = 120 * CELL_W;
const TALL: u32 = 24 * CELL_H;
/// Short enough that the sidebar's page holds fewer rows than the channels
/// the paging tests open.
const SHORT: u32 = 8 * CELL_H;

fn none() -> ModifiersState {
    ModifiersState::empty()
}

/// A child that asks for mouse reports and says it is ready, so a report
/// the pty echoes back is readable on the screen.
fn mouse_child() -> SessionConfig {
    scripted("printf '\\033[?1000h\\033[?1006h'; echo ready; printf 'hello world\\n'; sleep 30")
}

fn scripted(script: &str) -> SessionConfig {
    SessionConfig {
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
    }
}

fn config_of(name: ChassisName) -> Config {
    let mut cfg = crate::flat_glass();
    cfg.chassis = config::presets::chassis_kit(name);
    cfg
}

fn under(session: &SessionConfig, cfg: Config, height: u32) -> TerminalSurface {
    let well = Well::new(WINDOW_W, height, 1.0, CellSize::new(CELL_W as f32, CELL_H as f32));
    let mut surface = TerminalSurface::headless(session, well);
    surface.set_chassis(Chassis::from_config(&cfg, f64::from(WINDOW_W), f64::from(height)));
    surface.set_config(cfg);
    surface.redraw();
    surface.resized(PhysicalSize::new(WINDOW_W, height));
    surface
}

fn sidebar(height: u32) -> TerminalSurface {
    under(&mouse_child(), config_of(ChassisName::Sidebar), height)
}

fn columns(surface: &TerminalSurface) -> u32 {
    surface.grid_size(PhysicalSize::new(WINDOW_W, TALL)).columns
}

fn rows(surface: &TerminalSurface) -> u32 {
    surface.grid_size(PhysicalSize::new(WINDOW_W, TALL)).rows
}

/// The columns the stock sidebar takes: number, gap, title, rule.
fn stock_columns() -> u32 {
    Config::default().general.led_characters as u32 + 4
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
    panic!("timed out waiting for {text:?}\n--- screen ---\n{}", surface.viewport_text().join("\n"));
}

/// Let the pty echo anything sent to it come back before a test says
/// nothing was.
fn settle(surface: &mut TerminalSurface) {
    let until = Instant::now() + Duration::from_millis(300);
    while Instant::now() < until {
        surface.pump();
        surface.tick();
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn screen(surface: &TerminalSurface) -> String {
    surface.viewport_text().join("\n")
}

/// Where the session's first column starts, in window pixels: the grid is
/// centred on the window and shifted right by half the sidebar's width, so
/// the sidebar's cells end at its left edge whatever margin the glass keeps
/// around them.
fn origin(surface: &TerminalSurface) -> f64 {
    let grid = f64::from(columns(surface) * CELL_W);
    (f64::from(WINDOW_W) - grid) / 2.0 + f64::from(stock_columns() * CELL_W) / 2.0
}

/// The middle of the session's cell `col`, `row`.
fn session_at(surface: &TerminalSurface, col: u32, row: u32) -> PhysicalPosition<f64> {
    PhysicalPosition::new(
        origin(surface) + f64::from(col * CELL_W) + f64::from(CELL_W) / 2.0,
        (f64::from(TALL) - f64::from(rows(surface) * CELL_H)) / 2.0
            + f64::from(row * CELL_H)
            + f64::from(CELL_H) / 2.0,
    )
}

/// The middle of the sidebar's cell `col`, `row`: the columns stand at the
/// session's left, ending where its first column begins.
fn aside_at(surface: &TerminalSurface, col: u32, row: u32) -> PhysicalPosition<f64> {
    let mut at = session_at(surface, 0, row);
    at.x += f64::from(col as i32 - stock_columns() as i32) * f64::from(CELL_W);
    at
}

fn open_channels(surface: &mut TerminalSurface, n: u32) {
    wait_for_screen(surface, "ready");
    for _ in 1..n {
        character(surface, "t", CTRL_SHIFT);
        wait_for_screen(surface, "ready");
    }
    assert_eq!(surface.channels().on_air(), (0, n));
}

fn page_index(surface: &TerminalSurface) -> i32 {
    surface.bank_strips().page_index
}

/// Bring channel `n` by its Alt+digit chord.
fn tune(surface: &mut TerminalSurface, n: u32) {
    for digit in n.to_string().chars() {
        character(surface, &digit.to_string(), CHORD);
    }
    release_chord(surface);
}

#[test]
fn the_session_has_the_glass_less_the_sidebar_and_every_row() {
    let sidebar = sidebar(TALL);
    let multisync = under(&mouse_child(), config_of(ChassisName::Multisync), TALL);
    assert_eq!(columns(&sidebar) + stock_columns(), columns(&multisync));
    assert_eq!(rows(&sidebar), rows(&multisync));
}

#[test]
fn folding_gives_the_columns_back_and_unfolding_takes_them_again() {
    let mut surface = sidebar(TALL);
    let narrow = columns(&surface);
    assert!(surface.toggle_bank_fold());
    assert_eq!(columns(&surface), narrow + stock_columns());
    assert!(surface.toggle_bank_fold());
    assert_eq!(columns(&surface), narrow);
}

#[test]
fn a_folded_sidebar_turns_no_page_and_an_unfolded_one_leaves_the_channel_on_screen() {
    let mut surface = sidebar(SHORT);
    let per_page = surface.bank_strips().rows.len() as u32;
    open_channels(&mut surface, per_page + 2);
    let home = page_index(&surface);
    assert!(home >= 1, "the channel on screen is past the first page");

    surface.toggle_bank_fold();
    assert!(!surface.step_bank(-1));

    surface.toggle_bank_fold();
    assert_eq!(page_index(&surface), home, "unfolding brings the page of the channel on screen back");
    assert!(surface.step_bank(-1));
    assert_eq!(page_index(&surface), home - 1);
    assert_eq!(surface.channels().on_air(), (0, per_page + 2));
}

/// Issue #62: a resize that leaves the row count alone re-settles the rows
/// and must not drag the pager back to the channel on screen.
#[test]
fn a_page_turned_away_survives_a_resize_that_keeps_the_rows_and_a_switch_brings_it_back() {
    let mut surface = sidebar(SHORT);
    let per_page = surface.bank_strips().rows.len() as u32;
    open_channels(&mut surface, per_page + 2);
    let home = page_index(&surface);
    assert!(surface.step_bank(-1));
    let away = page_index(&surface);
    assert_ne!(away, home);

    surface.resized(PhysicalSize::new(WINDOW_W - 4 * CELL_W, SHORT));
    assert_eq!(page_index(&surface), away, "the resize moved the page");

    tune(&mut surface, per_page + 1);
    assert_eq!(surface.channels().on_air(), (0, per_page + 1));
    assert_eq!(page_index(&surface), home);
}

#[test]
fn a_press_on_an_open_channels_row_brings_it_and_tells_the_program_nothing() {
    let mut surface = sidebar(TALL);
    open_channels(&mut surface, 3);
    let row = surface
        .bank_strips()
        .rows
        .iter()
        .position(|r| r.channel == 1)
        .expect("channel 1 on the page") as u32;

    surface.mouse_pressed(MouseButton::Left, aside_at(&surface, 3, row), none());
    surface.mouse_released(MouseButton::Left, aside_at(&surface, 3, row), none());
    assert_eq!(surface.channels().on_air(), (0, 1));

    tune(&mut surface, 3);
    settle(&mut surface);
    assert!(!screen(&surface).contains("[<"), "a report reached the program:\n{}", screen(&surface));
    tune(&mut surface, 1);
    settle(&mut surface);
    assert!(!screen(&surface).contains("[<"), "a report reached the program:\n{}", screen(&surface));
}

#[test]
fn a_press_on_an_empty_slots_row_starts_a_channel_there() {
    let mut surface = sidebar(TALL);
    open_channels(&mut surface, 2);
    let row = surface
        .bank_strips()
        .rows
        .iter()
        .position(|r| r.channel == 5)
        .expect("slot 5 on the page") as u32;
    assert!(surface.channels().slot_title(0, 5).is_none());

    surface.mouse_pressed(MouseButton::Left, aside_at(&surface, 3, row), none());
    surface.mouse_released(MouseButton::Left, aside_at(&surface, 3, row), none());
    assert!(surface.channels().slot_title(0, 5).is_some());
    assert_eq!(surface.channels().on_air(), (0, 5));
}

#[test]
fn digit_chords_open_empty_sidebar_slots_and_select_open_ones() {
    let mut surface = sidebar(TALL);
    wait_for_screen(&mut surface, "ready");
    assert!(surface.channels().slot_title(0, 2).is_none());
    tune(&mut surface, 2);
    assert_eq!(surface.channels().on_air(), (0, 2));
    wait_for_screen(&mut surface, "ready");

    // The first digit of an empty two-digit slot can also name an open slot.
    tune(&mut surface, 29);
    assert_eq!(surface.channels().on_air(), (0, 29));
    assert_eq!(surface.channels().len(), 3);

    surface.toggle_bank_fold();
    tune(&mut surface, 2);
    assert_eq!(surface.channels().on_air(), (0, 2));
    assert_eq!(surface.channels().len(), 3);
}

#[test]
fn a_separate_bank_font_controls_sidebar_paging_width_and_clicks() {
    let mut original = config_of(ChassisName::Sidebar);
    original.screen.margin = 0.0;
    original.screen.screen_radius = 0.0;
    let mut surface = under(&mouse_child(), original.clone(), TALL);
    wait_for_screen(&mut surface, "ready");
    let original_columns = columns(&surface);
    let original_rows = rows(&surface);
    let original_page_rows = surface.bank_strips().rows.len();
    let mut cfg = original.clone();
    cfg.chassis.bank_font_name = "UNSCII_8_SCALED".into();
    cfg.screen.pixel_size = 8;
    cfg.screen.pixel_scale = 3;
    cfg.screen.line_spacing = 0.0;
    surface.set_config(cfg);
    surface.redraw();

    let sidebar_cell_height = 8 * 3;
    let inset = (2.0 * app::settings::distortion_margin(&original)).round() as u32;
    let sidebar_rows = (TALL - inset) / sidebar_cell_height;
    assert_eq!(surface.bank_strips().rows.len(), (sidebar_rows - 1) as usize);
    assert!(surface.bank_strips().rows.len() < original_page_rows);
    assert!(columns(&surface) < original_columns);
    assert_eq!(rows(&surface), original_rows);

    let sidebar_top = (TALL - sidebar_rows * sidebar_cell_height) / 2;
    let second_row = PhysicalPosition::new(
        f64::from(inset.div_ceil(2) + 2),
        f64::from(sidebar_top + 3 * sidebar_cell_height / 2),
    );
    surface.mouse_pressed(MouseButton::Left, second_row, none());
    surface.mouse_released(MouseButton::Left, second_row, none());
    assert_eq!(surface.channels().on_air(), (0, 2));

    surface.set_config(original);
    surface.redraw();
    assert_eq!(surface.bank_strips().rows.len(), original_page_rows);
    assert_eq!(columns(&surface), original_columns);
}

#[test]
fn the_sidebar_is_deaf_to_the_program_and_its_first_session_column_is_column_one() {
    let mut surface = sidebar(TALL);
    wait_for_screen(&mut surface, "ready");
    assert!(surface.terminal_uses_mouse());
    let edge = stock_columns();

    surface.cursor_moved(aside_at(&surface, edge - 1, 3), none());
    surface.mouse_wheel(MouseScrollDelta::LineDelta(0.0, 1.0), none());
    surface.mouse_pressed(MouseButton::Left, aside_at(&surface, edge - 1, 3), none());
    surface.mouse_released(MouseButton::Left, aside_at(&surface, edge - 1, 3), none());
    settle(&mut surface);
    assert!(!screen(&surface).contains("[<"), "the sidebar reached the program:\n{}", screen(&surface));

    surface.mouse_pressed(MouseButton::Left, session_at(&surface, 0, 2), none());
    surface.mouse_released(MouseButton::Left, session_at(&surface, 0, 2), none());
    wait_for_screen(&mut surface, "[<0;1;3M");
}

/// The rule drags: held, it stands in the column under the pointer, the
/// session's edge moving with it, and let go it stays where it was dropped.
#[test]
fn dragging_the_rule_moves_the_sessions_edge_with_it() {
    let mut surface = sidebar(TALL);
    let (edge, before) = (stock_columns(), columns(&surface));
    let rule = aside_at(&surface, edge - 1, 5);
    let right = aside_at(&surface, edge + 2, 5);
    let left = aside_at(&surface, edge - 3, 5);

    surface.mouse_pressed(MouseButton::Left, rule, none());
    surface.cursor_moved(right, none());
    assert_eq!(columns(&surface), before - 3);
    surface.cursor_moved(left, none());
    assert_eq!(columns(&surface), before + 2);
    surface.mouse_released(MouseButton::Left, left, none());
    surface.cursor_moved(right, none());
    assert_eq!(columns(&surface), before + 2, "let go, the rule follows no pointer");
}

/// tmux gives its pane the new size a while after the rule has moved, and
/// the pane's grid stands at the old one until then. The list is placed by
/// the glass and not by that grid, so the column under a pointer held still
/// is the same column, and the rule stays where the hand put it.
#[test]
fn a_drag_over_a_tmux_pane_holds_the_rule_under_the_pointer() {
    if !crate::tmux_flow::have_tmux() {
        return;
    }
    std::env::remove_var("TMUX");
    let server = crate::tmux_flow::Server::start();
    let mut surface = under(&crate::tmux_flow::shell(), config_of(ChassisName::Sidebar), TALL);
    crate::tmux_flow::attach(&mut surface, &server);
    let pane = |s: &TerminalSurface| {
        let row = s.channels().current().filter(|row| row.tmux.is_some());
        row.map(|row| row.session.term().grid.columns() as u32)
    };
    crate::tmux_flow::pump_until(&mut surface, "a pane at the glass's size on the air", |s| {
        pane(s) == Some(columns(s))
    });

    let (edge, before) = (stock_columns(), columns(&surface));
    let (rule, right) = (aside_at(&surface, edge - 1, 5), aside_at(&surface, edge + 5, 5));
    surface.mouse_pressed(MouseButton::Left, rule, none());
    for _ in 0..4 {
        surface.cursor_moved(right, none());
        assert_eq!(pane(&surface), Some(before), "tmux has not answered yet");
        assert_eq!(columns(&surface), before - 6, "the rule left the pointer");
    }
    surface.mouse_released(MouseButton::Left, right, none());
    crate::tmux_flow::pump_until(&mut surface, "tmux to size the pane", |s| pane(s) == Some(columns(s)));
    assert_eq!(columns(&surface), before - 6);
}

/// A press the sidebar took comes up as the sidebar's wherever the pointer
/// has gone: a middle press there, and a left press let go over the session.
#[test]
fn a_press_the_sidebar_took_sends_the_program_no_release() {
    let mut surface = sidebar(TALL);
    wait_for_screen(&mut surface, "ready");
    let edge = stock_columns();

    surface.mouse_pressed(MouseButton::Middle, aside_at(&surface, 1, 20), none());
    surface.mouse_released(MouseButton::Middle, aside_at(&surface, 1, 20), none());
    surface.mouse_pressed(MouseButton::Left, aside_at(&surface, edge - 1, 20), none());
    surface.mouse_released(MouseButton::Left, session_at(&surface, 0, 20), none());
    settle(&mut surface);
    assert!(!screen(&surface).contains("[<"), "a release reached the program:\n{}", screen(&surface));
}

/// The wheel is read against the layout as it stands: a pointer at rest
/// over the session's first columns is over the list once it unfolds.
#[test]
fn a_wheel_over_a_list_that_unfolded_under_a_still_pointer_is_silent() {
    let mut surface = sidebar(TALL);
    wait_for_screen(&mut surface, "ready");
    let at = aside_at(&surface, 1, 3);
    assert!(surface.toggle_bank_fold());
    surface.cursor_moved(at, none());
    assert!(surface.toggle_bank_fold());
    surface.mouse_wheel(MouseScrollDelta::LineDelta(0.0, 1.0), none());
    settle(&mut surface);
    assert!(!screen(&surface).contains("[<"), "the wheel reached the program:\n{}", screen(&surface));
}

/// A headless surface already under the sidebar's profile stands in the
/// sidebar when a test stands it in no drawn chassis.
#[test]
fn standing_a_sidebar_surface_in_no_drawn_chassis_keeps_the_sidebar() {
    let mut surface = sidebar(TALL);
    let narrow = columns(&surface);
    surface.set_chassis(None);
    surface.redraw();
    assert_eq!(columns(&surface), narrow);
}

#[test]
fn a_selection_dragged_left_into_the_sidebar_ends_at_the_first_session_column() {
    let drag_to = |sidebar_col: Option<u32>| {
        let mut surface = under(
            &scripted("printf 'hello world\\n'; sleep 30"),
            config_of(ChassisName::Sidebar),
            TALL,
        );
        wait_for_screen(&mut surface, "hello world");
        let end = match sidebar_col {
            Some(col) => aside_at(&surface, col, 0),
            None => session_at(&surface, 0, 0),
        };
        surface.mouse_pressed(MouseButton::Left, session_at(&surface, 6, 0), none());
        surface.cursor_moved(end, none());
        surface.mouse_released(MouseButton::Left, end, none());
        surface.last_selection().map(str::to_string)
    };
    let into_sidebar = drag_to(Some(2));
    assert_eq!(into_sidebar, drag_to(None), "the drag reached past the session's first column");
    let text = into_sidebar.expect("a selection");
    assert!(text.starts_with("hello"), "{text:?}");
    assert!(!text.contains('│'), "{text:?}");
}

#[test]
fn more_led_characters_take_the_same_columns_from_the_session() {
    let mut surface = sidebar(TALL);
    let before = columns(&surface);
    let mut cfg = config_of(ChassisName::Sidebar);
    cfg.general.led_characters += 5;
    surface.set_config(cfg);
    surface.redraw();
    assert_eq!(columns(&surface), before - 5);
}

#[test]
fn leaving_the_sidebar_for_a_drawn_chassis_and_returning_restores_its_columns() {
    let mut surface = sidebar(TALL);
    let narrow = columns(&surface);
    let reference = columns(&under(&mouse_child(), config_of(ChassisName::Multisync), TALL));

    surface.set_config(config_of(ChassisName::Multisync));
    surface.redraw();
    assert_eq!(columns(&surface), reference);
    wait_for_screen(&mut surface, "ready");
    character(&mut surface, "b", CTRL_SHIFT);
    assert!(surface.osd_state().is_up(), "Ctrl+Shift+B raises the multisync's column");
    character(&mut surface, "b", CTRL_SHIFT);

    surface.set_config(config_of(ChassisName::Sidebar));
    surface.redraw();
    assert_eq!(columns(&surface), narrow);
}
