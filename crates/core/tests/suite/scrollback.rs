//! The scrollback viewport and the damage path, driven by a real rio-vt
//! terminal (no PTY: bytes are fed straight to the processor, which is what
//! `Processor::advance` is for and keeps the test deterministic).
//!
//! What is being pinned down here:
//!
//! * scrolling back shows history, and the renderer's cells follow it;
//! * a viewport move forces a full rebuild, because rio-vt's per-line damage
//!   is in viewport coordinates and cannot describe lines that arrived from
//!   history;
//! * ordinary output does *not* force a full rebuild, so the damage path is
//!   actually narrowing the work rather than redrawing the screen every frame;
//! * a terminal swapped underneath the renderer rebuilds the screen, which
//!   no damage either side of the swap reports;
//! * a synchronized update keeps the cells from before it until it ends, by
//!   its own ESU or at its deadline;
//! * a position between two lines (a wheel glide, a touchpad's pixels) is
//!   held as rio-vt's whole lines plus a shift, and drawn as the grid moved
//!   up by the shift with the next line filling the gap at the bottom.

use rio_vt::ansi::CursorShape;
use rio_vt::crosswords::grid::Dimensions;
use rio_vt::crosswords::{Crosswords, SYNC_UPDATE_TIMEOUT};
use rio_vt::event::{VoidListener, WindowId};
use rio_vt::performer::handler::Processor;

use gpu::harness::GpuLock;
use std::time::Instant;
use term::atlas::Rasterization;
use term::color::Scheme;
use term::fonts::{font_by_name, FontSource};
use term::fonts::sizing::{self, SizingRequest};
use gpu::Gpu;
use term::render::GridRenderer;
use term::viewport::{Align, ScrollPosition, WHEEL_GLIDE};
use term::{ascii_charset, FontContext, DEFAULT_THRESHOLD};

const COLS: usize = 40;
const ROWS: usize = 6;
const SCROLLBACK: usize = 200;

#[derive(Clone, Copy)]
struct Size;

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        ROWS
    }
    fn screen_lines(&self) -> usize {
        ROWS
    }
    fn columns(&self) -> usize {
        COLS
    }
}

/// The device, and the machine-wide GPU lock it is held under.
///
/// `gpu::Gpu` is the shipping type and takes no lock of its own -- the
/// application is not competing with anyone for a device. These tests are, with
/// every other GPU test in the tree and in any other process running the suite,
/// which is what `gpu::harness::GpuLock` exists for. The tuple's order
/// is its drop order: the device goes first, the lock after it.
fn gpu() -> Option<(Gpu, GpuLock)> {
    let lock = match GpuLock::acquire() {
        Ok(lock) => lock,
        Err(e) => panic!("cannot take the GPU lock: {e}"),
    };
    match Gpu::new() {
        Ok(gpu) => Some((gpu, lock)),
        Err(e) => {
            if std::env::var("ROBCO_SKIP_GPU_TESTS").is_ok() {
                eprintln!("skipping: no wgpu adapter ({e})");
                None
            } else {
                panic!("no wgpu adapter: {e}");
            }
        }
    }
}

/// The renderer and the shaping context that fed its atlas. A test drives a
/// frame through `sync`, which resolves any character the atlas lacks against
/// this context, so the two travel together the way they do in the app.
fn renderer(gpu: &Gpu, scheme: &Scheme) -> (GridRenderer, FontContext) {
    let terminess = font_by_name("TERMINESS_SCALED", FontSource::Bundled)
        .expect("TERMINESS_SCALED in the catalogue");
    let resolved = sizing::resolve(terminess, &SizingRequest::default());
    let mut font = FontContext::new(terminess);
    let atlas = font.build_atlas(
        &gpu.device,
        &gpu.queue,
        &resolved,
        &ascii_charset(),
        Rasterization::Binary {
            threshold: DEFAULT_THRESHOLD,
        },
    );
    let renderer = GridRenderer::new(&gpu.device, &gpu.queue, atlas, COLS, ROWS, scheme.clone());
    (renderer, font)
}

#[test]
fn scrollback_viewport_follows_history() {
    let Some((gpu, _lock)) = gpu() else { return };
    let scheme = Scheme::monochrome([1.0, 1.0, 1.0, 1.0], [0.0, 0.0, 0.0, 0.0]);
    let (mut renderer, mut font) = renderer(&gpu, &scheme);
    let mut scroll = ScrollPosition::default();

    let mut term = Crosswords::new(
        Size,
        CursorShape::Block,
        VoidListener {},
        WindowId::from(0u64),
        0,
        SCROLLBACK,
    );
    let mut processor = Processor::default();

    // Twenty lines through a six-row screen: fourteen end up in history.
    for i in 0..20 {
        processor.advance(&mut term, format!("LINE-{i:03}\r\n").as_bytes());
    }
    let stats = renderer.sync(
        &gpu.device,
        &gpu.queue,
        &mut font,
        &mut term,
        &mut scroll,
        None,
        None,
    );
    assert!(stats.rows_updated > 0, "output produced no damage at all");
    assert_eq!(
        scroll.offset(),
        0,
        "output should leave the view at the bottom"
    );
    assert!(scroll.is_following());
    assert_eq!(renderer.grid().row_text(0).trim_end(), "LINE-015");
    assert_eq!(renderer.grid().row_text(4).trim_end(), "LINE-019");

    // Scroll back five lines: the same screen, five lines earlier.
    scroll.scroll(&mut term, 5);
    assert_eq!(scroll.offset(), 5);
    assert!(!scroll.is_following());
    let stats = renderer.sync(
        &gpu.device,
        &gpu.queue,
        &mut font,
        &mut term,
        &mut scroll,
        None,
        None,
    );
    assert!(
        stats.full,
        "a viewport move has to rebuild every row: rio-vt's damage is in \
         viewport coordinates and says nothing about lines that came from history"
    );
    assert_eq!(renderer.grid().row_text(0).trim_end(), "LINE-010");
    assert_eq!(renderer.grid().row_text(4).trim_end(), "LINE-014");

    // Back to the bottom.
    scroll.to_bottom(&mut term);
    renderer.sync(
        &gpu.device,
        &gpu.queue,
        &mut font,
        &mut term,
        &mut scroll,
        None,
        None,
    );
    assert_eq!(scroll.offset(), 0);
    assert!(scroll.is_following());
    assert_eq!(renderer.grid().row_text(4).trim_end(), "LINE-019");

    // A page is a screenful, clamped by the history that exists.
    scroll.page_up(&mut term);
    assert_eq!(scroll.offset(), ROWS);
    scroll.page_down(&mut term);
    assert_eq!(scroll.offset(), 0);
    scroll.to_top(&mut term);
    assert_eq!(scroll.offset(), term.history_size());
}

#[test]
fn ordinary_output_does_not_force_a_full_rebuild() {
    let Some((gpu, _lock)) = gpu() else { return };
    let scheme = Scheme::monochrome([1.0, 1.0, 1.0, 1.0], [0.0, 0.0, 0.0, 0.0]);
    let (mut renderer, mut font) = renderer(&gpu, &scheme);
    let mut scroll = ScrollPosition::default();

    let mut term = Crosswords::new(
        Size,
        CursorShape::Block,
        VoidListener {},
        WindowId::from(0u64),
        0,
        SCROLLBACK,
    );
    let mut processor = Processor::default();

    // Settle: the first sync after construction is allowed to be full.
    processor.advance(&mut term, b"first\r\n");
    renderer.sync(
        &gpu.device,
        &gpu.queue,
        &mut font,
        &mut term,
        &mut scroll,
        None,
        None,
    );

    // One line of output on a screen with room to spare. Two rows can
    // legitimately need rewriting (the text, and the row the cursor left).
    processor.advance(&mut term, b"second\r\n");
    let stats = renderer.sync(
        &gpu.device,
        &gpu.queue,
        &mut font,
        &mut term,
        &mut scroll,
        None,
        None,
    );
    assert!(
        !stats.full,
        "one line of output should not repaint the screen"
    );
    assert!(
        stats.rows_updated <= 3,
        "one line of output rewrote {} of {ROWS} rows",
        stats.rows_updated
    );
    assert_eq!(renderer.grid().row_text(1).trim_end(), "second");

    // Nothing at all: nothing to do.
    let stats = renderer.sync(
        &gpu.device,
        &gpu.queue,
        &mut font,
        &mut term,
        &mut scroll,
        None,
        None,
    );
    assert!(!stats.full);
    assert_eq!(stats.rows_updated, 0, "an idle frame rewrote rows");
}

/// A channel switch puts a different terminal under the same renderer, and
/// the one arriving reports no damage if it has been idle since it left. Each
/// channel brings its own scroll position, which names its screen, so the
/// renderer rebuilds the screen it is handed rather than keep the other
/// channel's cells and move only the cursor into them.
#[test]
fn a_terminal_swapped_underneath_rebuilds_the_screen() {
    let Some((gpu, _lock)) = gpu() else { return };
    let scheme = Scheme::monochrome([1.0, 1.0, 1.0, 1.0], [0.0, 0.0, 0.0, 0.0]);
    let (mut renderer, mut font) = renderer(&gpu, &scheme);

    let channel = |text: &[u8]| {
        let mut term = Crosswords::new(
            Size,
            CursorShape::Block,
            VoidListener {},
            WindowId::from(0u64),
            0,
            SCROLLBACK,
        );
        Processor::default().advance(&mut term, text);
        (term, ScrollPosition::default())
    };
    let mut first = channel(b"FIRST\r\n");
    let mut second = channel(b"SECOND\r\n");

    let show = |renderer: &mut GridRenderer,
                font: &mut _,
                (term, scroll): &mut (Crosswords<VoidListener>, ScrollPosition)| {
        renderer.sync(&gpu.device, &gpu.queue, font, term, scroll, None, None)
    };
    show(&mut renderer, &mut font, &mut first);
    // Both are now idle: whatever either has to report, it has reported.
    show(&mut renderer, &mut font, &mut second);
    let stats = show(&mut renderer, &mut font, &mut first);
    assert!(stats.full, "the swap back skipped the rebuild");
    assert_eq!(renderer.grid().row_text(0).trim_end(), "FIRST");

    let stats = show(&mut renderer, &mut font, &mut first);
    assert!(!stats.full, "the same screen drawn again is no swap");
    let stats = show(&mut renderer, &mut font, &mut second);
    assert!(stats.full, "the swap skipped the rebuild");
    assert_eq!(renderer.grid().row_text(0).trim_end(), "SECOND");
}

/// A synchronized update's bytes reach the grid as they arrive, and the
/// renderer keeps the cells from before it until it ends: by its own ESU, or
/// by the session's pump once its deadline has passed.
#[test]
fn a_synchronized_update_holds_the_cells_until_it_ends() {
    let Some((gpu, _lock)) = gpu() else { return };
    let scheme = Scheme::monochrome([1.0, 1.0, 1.0, 1.0], [0.0, 0.0, 0.0, 0.0]);
    let (mut renderer, mut font) = renderer(&gpu, &scheme);
    let mut scroll = ScrollPosition::default();
    let mut term = Crosswords::new(
        Size,
        CursorShape::Block,
        VoidListener {},
        WindowId::from(0u64),
        0,
        SCROLLBACK,
    );
    let mut processor = Processor::default();
    // A pump at `now`, as a session runs one: the child's bytes, then what
    // `expire_sync` does to an update past its deadline, then the frame.
    let mut frame = |bytes: &[u8], now: Instant| {
        processor.advance(&mut term, bytes);
        if term.sync_update_expired(now) {
            term.end_sync_update();
        }
        renderer.sync(&gpu.device, &gpu.queue, &mut font, &mut term, &mut scroll, None, None);
        renderer.grid().row_text(0).trim_end().to_string()
    };
    let now = Instant::now;
    assert_eq!(frame(b"before", now()), "before");
    let held = frame(b"\x1b[?2026h\rduring", now());
    assert_eq!(held, "before", "the update showed before it ended");
    assert_eq!(frame(b"\x1b[?2026l", now()), "during");

    // One the child never ends: held until a pump past its deadline.
    let held = frame(b"\x1b[?2026h\rstalled", now());
    assert_eq!(held, "during", "the update showed before its deadline");
    let late = now() + SYNC_UPDATE_TIMEOUT;
    assert_eq!(frame(b"", late), "stalled", "the expired update never reached the glass");
}

#[test]
fn untouched_cells_read_as_blanks_not_nuls() {
    let Some((gpu, _lock)) = gpu() else { return };
    let scheme = Scheme::monochrome([1.0, 1.0, 1.0, 1.0], [0.0, 0.0, 0.0, 0.0]);
    let (mut renderer, mut font) = renderer(&gpu, &scheme);
    let mut scroll = ScrollPosition::default();

    let mut term = Crosswords::new(
        Size,
        CursorShape::Block,
        VoidListener {},
        WindowId::from(0u64),
        0,
        SCROLLBACK,
    );
    let mut processor = Processor::default();
    processor.advance(&mut term, b"AB");
    renderer.sync(
        &gpu.device,
        &gpu.queue,
        &mut font,
        &mut term,
        &mut scroll,
        None,
        None,
    );

    // The trap: an untouched `Square` reads `'\0'`, not `' '`. If the
    // normalisation is ever dropped, this row becomes two characters followed
    // by thirty-eight NULs and the atlas quietly maps none of them.
    let row = renderer.grid().row_text(0);
    assert_eq!(row.len(), COLS);
    assert!(
        !row.contains('\0'),
        "row 0 still carries NUL cells: {row:?}"
    );
    assert_eq!(row.trim_end(), "AB");
}

/// A bare terminal with twenty numbered lines through the six-row screen:
/// fourteen in history, the same fixture the renderer tests use, for the
/// position model on its own, no device needed.
fn twenty_lines() -> Crosswords<VoidListener> {
    let mut term = Crosswords::new(
        Size,
        CursorShape::Block,
        VoidListener {},
        WindowId::from(0u64),
        0,
        SCROLLBACK,
    );
    let mut processor = Processor::default();
    for i in 0..20 {
        processor.advance(&mut term, format!("LINE-{i:03}\r\n").as_bytes());
    }
    term
}

/// A wheel notch sets the view gliding: nothing moves at the notch itself,
/// the position is part of the way there part of the way through, rio-vt
/// holds the ceiling of it with the remainder as the shift, and the glide
/// lands on the whole line. A second notch during the glide moves the
/// destination, not the picture.
#[test]
fn a_wheel_notch_glides_three_lines_and_lands_on_the_line() {
    let mut term = twenty_lines();
    let mut view = ScrollPosition::default();
    let t0 = Instant::now();

    view.scroll_wheel(&mut term, 1, t0);
    assert!(view.is_gliding());
    assert_eq!(view.position(), 0.0, "the notch itself moves nothing");

    // Half way through the glide, eased out: past half way there.
    let half = t0 + WHEEL_GLIDE / 2;
    assert!(view.advance(&mut term, half), "still gliding at half time");
    let pos = view.position();
    assert!(pos > 1.5 && pos < 3.0, "eased past half way: {pos}");
    assert_eq!(
        view.offset(),
        pos.ceil() as usize,
        "rio-vt holds the ceiling"
    );
    assert_eq!(term.grid.display_offset(), view.offset());
    let shift = view.shift();
    assert!(
        (shift - (pos.ceil() - pos)).abs() < 1e-6,
        "shift is the remainder"
    );
    assert!(!view.is_following());

    // A second notch mid-glide: the destination moves to six.
    view.scroll_wheel(&mut term, 1, half);
    assert!(!view.advance(&mut term, half + WHEEL_GLIDE), "arrived");
    assert_eq!(view.position(), 6.0);
    assert_eq!(view.offset(), 6);
    assert_eq!(view.shift(), 0.0, "a landed glide sits on a line");
    assert_eq!(term.grid.display_offset(), 6);

    // A glide back below the bottom stops at the bottom and follows again.
    view.scroll_wheel(&mut term, -5, half + WHEEL_GLIDE);
    view.advance(&mut term, half + 2 * WHEEL_GLIDE);
    assert_eq!(view.position(), 0.0);
    assert!(view.is_following());
    assert_eq!(term.grid.display_offset(), 0);
}

/// A touchpad's pixels move the view as they come, no glide: half a cell up
/// is half a row into history, which rio-vt holds as one whole line drawn
/// shifted up by the other half, with the spare row under the last in view
/// and in the window a gesture is made in. Back down the same distance is
/// the bottom.
#[test]
fn touchpad_pixels_move_the_view_by_fractions_of_a_row() {
    let mut term = twenty_lines();
    let mut view = ScrollPosition::default();
    let cell_h = 18.0;

    view.scroll_pixels(&mut term, 9.0, cell_h);
    assert!(!view.is_gliding());
    assert_eq!(view.position(), 0.5);
    assert_eq!(view.offset(), 1, "half a row back is one line held");
    assert_eq!(term.grid.display_offset(), 1);
    assert_eq!(view.shift(), 0.5);
    assert!(!view.is_following(), "any distance back pins the view");
    let rows = view.glass_rows(&term);
    assert_eq!(view.visible_rows(&term), rows + 1, "the spare row shows");
    let win = view.window(&term);
    assert_eq!(win.top_line, view.absolute_line(&term, 0));
    assert_eq!(win.bottom_line(), view.absolute_line(&term, rows));
    assert_eq!(win.columns, term.grid.columns());

    view.scroll_pixels(&mut term, 27.0, cell_h);
    assert_eq!(view.position(), 2.0);
    assert_eq!(view.offset(), 2);
    assert_eq!(view.shift(), 0.0);
    assert_eq!(view.visible_rows(&term), rows, "on a line, no spare row shows");

    view.scroll_pixels(&mut term, -36.0, cell_h);
    assert_eq!(view.position(), 0.0);
    assert_eq!(view.offset(), 0);
    assert!(view.is_following());

    // Past the history that exists stops at the history that exists.
    view.scroll_pixels(&mut term, 10_000.0, cell_h);
    assert_eq!(view.position(), term.history_size() as f32);
    assert_eq!(view.offset(), term.history_size());
}

/// Output under a scrolled view grows the history beneath it, and rio-vt
/// carries the view up with the lines it shows. The position follows, the
/// fraction of a row it sat at kept; a glide under way is carried too.
#[test]
fn history_growing_under_a_scrolled_view_carries_the_position() {
    let mut term = twenty_lines();
    let mut view = ScrollPosition::default();
    let mut processor = Processor::default();

    view.scroll_pixels(&mut term, 27.0, 18.0);
    assert_eq!(view.position(), 1.5);
    assert_eq!(view.offset(), 2);

    processor.advance(&mut term, b"MORE-1\r\nMORE-2\r\n");
    assert_eq!(term.grid.display_offset(), 4, "rio-vt carried the view");
    view.sync(&term, ROWS);
    assert_eq!(view.position(), 3.5);
    assert_eq!(view.offset(), 4);
    assert_eq!(view.shift(), 0.5);

    let t0 = Instant::now();
    view.scroll_wheel(&mut term, 1, t0);
    processor.advance(&mut term, b"MORE-3\r\n");
    view.sync(&term, ROWS);
    view.advance(&mut term, t0 + WHEEL_GLIDE);
    assert_eq!(
        view.position(),
        8.0,
        "the glide's destination moved with the history under it"
    );

    view.to_bottom(&mut term);
    assert_eq!(view.position(), 0.0);
    assert_eq!(term.grid.display_offset(), 0);
    assert!(view.is_following());
}

/// The picture of a position between two lines: the grid drawn shifted up
/// by the fraction's pixels, with the spare row showing that much of the
/// line after the last one, the padding around the grid untouched.
///
/// Against the same view drawn unshifted: every pixel of the shifted
/// picture inside the grid's rectangle is the unshifted picture's pixel
/// that many rows lower, the band at the bottom is the top of the next
/// line, and the padding is the clear colour in both.
#[test]
fn a_shifted_view_draws_the_grid_higher_with_the_next_line_filling_the_gap() {
    let Some((gpu, _lock)) = gpu() else { return };
    let scheme = Scheme::monochrome([1.0, 1.0, 1.0, 1.0], [0.0, 0.0, 0.0, 0.0]);
    let (mut renderer, mut font) = renderer(&gpu, &scheme);
    let mut view = ScrollPosition::default();
    let mut term = twenty_lines();

    // One and a half rows back: two lines held, drawn half a row up.
    let cell_h = renderer.atlas().cell.height;
    view.scroll_pixels(&mut term, 1.5 * cell_h as f32, cell_h as f32);
    assert_eq!(view.offset(), 2);
    assert_eq!(view.shift(), 0.5);
    renderer.sync(
        &gpu.device,
        &gpu.queue,
        &mut font,
        &mut term,
        &mut view,
        None,
        None,
    );
    assert_eq!(renderer.grid().row_text(0).trim_end(), "LINE-013");
    assert_eq!(renderer.grid().row_text(5).trim_end(), "LINE-018");
    assert_eq!(
        renderer.grid().row_text(ROWS).trim_end(),
        "LINE-019",
        "the spare row is the line after the last one on screen"
    );

    // A target with a cell of padding on every side.
    let (grid_w, grid_h) = renderer.pixel_size();
    let pad = cell_h;
    let (w, h) = (grid_w + 2 * pad, grid_h + 2 * pad);
    let clear = wgpu::Color::BLACK;

    renderer.set_origin(pad as i32, pad as i32, 0);
    let flat = renderer.render_to_image_sized(&gpu, clear, w, h);
    let shift_px = (0.5 * cell_h as f32).round() as u32;
    renderer.set_origin(pad as i32, pad as i32, shift_px as i32);
    let shifted = renderer.render_to_image_sized(&gpu, clear, w, h);

    let lit = |px: [u8; 4]| px[0] > 0 || px[1] > 0 || px[2] > 0;
    let mut band_lit = 0;
    for y in 0..h {
        for x in 0..w {
            let in_grid = x >= pad && x < pad + grid_w && y >= pad && y < pad + grid_h;
            let f = flat.pixel(x, y);
            let s = shifted.pixel(x, y);
            if !in_grid {
                assert!(!lit(f) && !lit(s), "padding lit at ({x},{y})");
                continue;
            }
            let gy = y - pad;
            if gy + shift_px < grid_h {
                assert_eq!(
                    s,
                    flat.pixel(x, y + shift_px),
                    "({x},{y}): the shifted picture is the flat one {shift_px} rows lower"
                );
            } else if lit(s) {
                band_lit += 1;
            }
        }
    }
    assert!(
        band_lit > 0,
        "the band under the last row shows the top of the next line"
    );

    // At the bottom, drawn flat, the spare row is not on the glass.
    view.to_bottom(&mut term);
    renderer.sync(
        &gpu.device,
        &gpu.queue,
        &mut font,
        &mut term,
        &mut view,
        None,
        None,
    );
    renderer.set_origin(pad as i32, pad as i32, 0);
    let bottom = renderer.render_to_image_sized(&gpu, clear, w, h);
    for y in pad + grid_h..h {
        for x in 0..w {
            assert!(!lit(bottom.pixel(x, y)), "below the grid lit at ({x},{y})");
        }
    }
}

/// A glass of three rows on the six-row screen: the viewport follows the
/// cursor, a pan by hand holds until the cursor moves, the scroll goes on
/// past the screen's top into history, and a keystroke's return lands on
/// the cursor.
#[test]
fn a_screen_taller_than_the_glass_shows_the_viewport_at_the_cursor() {
    let mut term = twenty_lines();
    let mut processor = Processor::default();
    let mut view = ScrollPosition::default();

    processor.advance(&mut term, b"\x1b[H");
    view.sync(&term, 3);
    assert_eq!((view.top(), view.glass_rows(&term)), (0, 3));

    processor.advance(&mut term, b"\x1b[6;1H");
    view.sync(&term, 3);
    assert_eq!(view.top(), 3, "the least move that shows row 5");

    view.scroll(&mut term, 3);
    view.sync(&term, 3);
    assert_eq!(view.top(), 0, "the pan holds while the cursor stays");
    assert!(view.is_following());

    view.scroll(&mut term, 2);
    assert_eq!((view.top(), term.grid.display_offset()), (-2, 2));
    assert!(!view.is_following());

    view.to_bottom(&mut term);
    assert_eq!((view.top(), term.grid.display_offset()), (3, 0));
}

/// Aligned to the bottom, the viewport keeps the lowest drawn row on the
/// glass's last row, whatever the cursor does, and a pan holds until that
/// row moves; aligned to the top, it keeps row 0.
#[test]
fn the_viewport_aligns_to_the_lowest_drawn_row_or_the_top() {
    let mut term = twenty_lines();
    let mut processor = Processor::default();
    let mut view = ScrollPosition::default();
    view.set_align(Align::Bottom);

    processor.advance(&mut term, b"\x1b[2J\x1b[Ha\r\nb");
    view.sync(&term, 3);
    assert_eq!(view.top(), 0, "a fresh screen shows its first rows");

    processor.advance(&mut term, b"\x1b[5;1Hstatus\x1b[3;1H");
    view.sync(&term, 3);
    assert_eq!(view.top(), 2, "row 4 on the glass's last row");

    view.scroll(&mut term, 1);
    view.sync(&term, 3);
    assert_eq!(view.top(), 1, "the pan holds while row 4 is the lowest");

    processor.advance(&mut term, b"\x1b[6;1Hx\x1b[1;1H");
    view.sync(&term, 3);
    assert_eq!(view.top(), 3, "row 5 drawn moves the viewport down to it");

    view.set_align(Align::Top);
    view.sync(&term, 3);
    assert_eq!(view.top(), 0);
    processor.advance(&mut term, b"\x1b[6;1H");
    view.sync(&term, 3);
    assert_eq!(view.top(), 0, "the top holds whatever the cursor does");
}

/// With no glass size the viewport is the whole screen.
#[test]
fn a_glass_as_tall_as_the_screen_is_the_old_view() {
    let mut term = twenty_lines();
    let mut view = ScrollPosition::default();
    view.scroll(&mut term, 4);
    assert_eq!((view.top(), view.offset()), (-4, 4));
    view.page_down(&mut term);
    assert_eq!((view.top(), view.offset()), (0, 0));
    view.to_top(&mut term);
    assert_eq!(view.offset(), term.history_size());
}

/// The glass shows what the terminal holds in the viewport, however the
/// viewport came to move: by a sync the renderer did not make (the window
/// syncs the position after every batch of output), by a pan, or by a
/// keystroke's return. None of these moves rio-vt's display offset, so
/// rio-vt marks nothing damaged for them.
#[test]
fn the_glass_shows_the_viewport_however_it_moved() {
    let Some((gpu, _lock)) = gpu() else { return };
    let scheme = Scheme::monochrome([1.0, 1.0, 1.0, 1.0], [0.0, 0.0, 0.0, 0.0]);
    let (mut renderer, mut font) = renderer(&gpu, &scheme);
    let mut view = ScrollPosition::default();
    let mut term = Crosswords::new(
        Size,
        CursorShape::Block,
        VoidListener {},
        WindowId::from(0u64),
        0,
        SCROLLBACK,
    );
    let mut processor = Processor::default();
    view.sync(&term, 3);
    macro_rules! glass {
        () => {{
            renderer.sync(&gpu.device, &gpu.queue, &mut font, &mut term, &mut view, None, None);
            (0..3).map(|row| renderer.grid().row_text(row).trim_end().to_string()).collect::<Vec<_>>()
        }};
    }

    processor.advance(&mut term, b"R0\r\nR1\r\nR2\r\nR3\r\nR4\r\nR5\x1b[H");
    assert_eq!(glass!(), ["R0", "R1", "R2"], "the first frame");

    // The cursor leaves the viewport, and the window's own sync brings the
    // viewport to it before the renderer is asked for a frame.
    processor.advance(&mut term, b"\x1b[6;1H");
    view.sync(&term, 3);
    assert_eq!(view.top(), 3);
    assert_eq!(glass!(), ["R3", "R4", "R5"], "moved by a sync the renderer did not make");

    // The viewport still, a write inside it lands on its own row.
    processor.advance(&mut term, b"\x1b[5;1HX");
    view.sync(&term, 3);
    assert_eq!(glass!(), ["R3", "X4", "R5"], "a write inside a still viewport");

    // A pan by hand, inside the screen's own rows.
    view.scroll(&mut term, 1);
    assert_eq!(view.top(), 2);
    assert_eq!(glass!(), ["R2", "R3", "X4"], "a pan inside the screen");

    // A keystroke's return to where the cursor is.
    view.scroll(&mut term, 1);
    assert_eq!(glass!(), ["R1", "R2", "R3"], "a second pan");
    view.to_bottom(&mut term);
    assert_eq!(view.top(), 2);
    assert_eq!(glass!(), ["R2", "R3", "X4"], "a keystroke's return");

    // Aligned to the bottom, and a program that keeps a status line under
    // its prompt opens a menu there and closes it, as Claude Code does: the
    // menu scrolls the screen up, and closing it leaves the status line
    // three rows higher than it was.
    view.set_align(Align::Bottom);
    let frames: [(&[u8], [&str; 3]); 3] = [
        (b"\x1b[2J\x1b[Hl0\r\nl1\r\nl2\r\nl3\r\nprompt\r\nstatus\x1b[A", ["l3", "prompt", "status"]),
        (b"\r\x1b[Jprompt\r\nm1\r\nm2\r\nm3\r\nm4\x1b[4A", ["m2", "m3", "m4"]),
        (b"\r\x1b[Jprompt\r\nstatus\x1b[A", ["l3", "prompt", "status"]),
    ];
    for (bytes, shown) in frames {
        processor.advance(&mut term, bytes);
        view.sync(&term, 3);
        assert_eq!(glass!(), shown);
    }
}

#[test]
fn compact_rows_keep_the_live_grid_and_expose_history() {
    let mut term = twenty_lines();
    let mut processor = Processor::default();
    processor.advance(&mut term, "\x1b[2J\x1b[H--\r\n┌─┬┐\r\n│a│b│\r\n   \r\n\r\nend".as_bytes());
    let mut view = ScrollPosition::default();
    view.set_compact_rows(Some(16));
    view.sync(&term, ROWS);
    assert_eq!((term.screen_lines(), term.columns(), term.grid.display_offset()), (ROWS, COLS, 0));
    assert_eq!((view.top(), view.visible_rows(&term)), (-2, 8));
    assert_eq!(view.row_bounds(2), Some((32, 40)));
    assert_eq!(view.row_bounds(3), Some((40, 48)));
    assert_eq!(view.row_bounds(4), Some((48, 64)));
    assert_eq!(view.row_bounds(5), Some((64, 72)));
    assert_eq!(view.row_bounds(6), Some((72, 80)));
    assert_eq!(view.row_bounds(7), Some((80, 96)));
    for row in 0..8 {
        let (y, end) = view.row_bounds(row).unwrap();
        assert_eq!(view.row_at(f64::from(y * 3), 48.0), row);
        assert_eq!(view.row_at(f64::from(end * 3 - 1), 48.0), row);
    }
    assert_eq!(view.program_row(&term, view.absolute_line(&term, 7)), 5);
    processor.advance(&mut term, b"\x1b[?1049h\x1b[H--\r\n   \r\n\r\ntext");
    view.sync(&term, ROWS);
    assert_eq!((view.top(), view.visible_rows(&term)), (0, ROWS));
    assert_eq!(view.row_bounds(0), Some((0, 8)));
    assert_eq!(view.row_bounds(3), Some((24, 40)));
    assert_eq!(view.row_at(24.0, 16.0), 3);
    assert_eq!(view.program_row(&term, view.absolute_line(&term, 3)), 3);
    assert_eq!((term.screen_lines(), term.columns()), (ROWS, COLS));
    processor.advance(&mut term, b"\x1b[?1049l");
    view.sync(&term, ROWS);
    assert_eq!(view.top(), -2);
    view.set_compact_rows(None);
    view.sync(&term, ROWS);
    assert_eq!(view.top(), 0);
}

#[test]
fn compact_scroll_uses_the_height_crossing_the_bottom_edge() {
    let mut term = twenty_lines();
    let mut view = ScrollPosition::default();
    view.set_compact_rows(Some(16));
    view.sync(&term, ROWS);
    assert_eq!(view.row_bounds(0), Some((-8, 8)));
    view.scroll_pixels(&mut term, 4.0, 16.0);
    assert_eq!(view.position(), 0.5);
    assert_eq!(view.row_bounds(0), Some((-4, 12)));
    view.scroll_pixels(&mut term, 4.0, 16.0);
    assert_eq!(view.position(), 1.0);
    assert_eq!(view.row_bounds(0), Some((0, 16)));
    view.scroll_pixels(&mut term, -8.0, 16.0);
    assert!(view.is_following());
    view.to_top(&mut term);
    assert_eq!(view.absolute_line(&term, 0), 0);
}

#[test]
fn compact_grid_draws_the_middle_strip_and_reflows_on_overwrite() {
    let Some((gpu, _lock)) = gpu() else { return };
    let scheme = Scheme::monochrome([1.0; 4], [0.0; 4]);
    let (mut renderer, mut font) = renderer(&gpu, &scheme);
    let mut term = twenty_lines();
    let mut processor = Processor::default();
    processor.advance(&mut term, "\x1b[2;1H\x1b[2K┌──┬──┐".as_bytes());
    let mut view = ScrollPosition::default();
    let h = renderer.atlas().cell.height;
    let size = renderer.pixel_size();
    let mut draw = |view: &mut ScrollPosition, term: &mut Crosswords<VoidListener>| {
        renderer.sync(&gpu.device, &gpu.queue, &mut font, term, view, None, None);
        assert_eq!(renderer.pixel_size(), size);
        renderer.render_to_image(&gpu, wgpu::Color::BLACK)
    };
    let full = draw(&mut view, &mut term);
    view.set_compact_rows(Some(h));
    let compact = draw(&mut view, &mut term);
    let (start, end) = view.row_bounds(2).unwrap();
    let height = (end - start) as u32;
    assert_eq!(height, h.div_ceil(2));
    let mut lit = 0;
    for y in 0..height {
        for x in 0..size.0 {
            let pixel = compact.pixel(x, start as u32 + y);
            assert_eq!(pixel, full.pixel(x, h + (h - height) / 2 + y));
            lit += usize::from(pixel[0] != 0);
        }
    }
    assert!(lit > 0);
    processor.advance(&mut term, b"\x1b[2;1Htext");
    draw(&mut view, &mut term);
    let (start, end) = view.row_bounds(2).unwrap();
    assert_eq!(end - start, h as i32);
}

#[test]
fn compact_pages_fill_the_glass_when_enabled_at_the_oldest_line() {
    let mut term = Crosswords::new(
        Size, CursorShape::Block, VoidListener {}, WindowId::from(0u64), 0, SCROLLBACK,
    );
    let mut processor = Processor::default();
    for _ in 0..30 {
        processor.advance(&mut term, b"---\r\n");
    }
    let mut view = ScrollPosition::default();
    view.to_top(&mut term);
    view.set_compact_rows(Some(16));
    view.sync(&term, ROWS);
    assert_eq!(view.window(&term).lines, 2 * ROWS);
    assert_eq!(view.window(&term).top_line, 0);
    view.page_down(&mut term);
    assert_eq!(view.window(&term).top_line, 12);
    view.reveal(&mut term, 11);
    assert_eq!(view.window(&term).top_line, 11);
    view.reveal(&mut term, 23);
    assert_eq!(view.window(&term).top_line, 12);
    view.to_bottom(&mut term);
    view.page_up(&mut term);
    assert_eq!(view.position(), 12.0);
    view.page_down(&mut term);
    assert!(view.is_following());
}
