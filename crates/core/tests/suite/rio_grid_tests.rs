//! The same features, over a real rio-vt grid instead of a scripted one.
//!
//! The scripted tests prove the logic; this one proves the seam: that
//! `RioGrid` presents a `Crosswords` in the coordinates the logic expects,
//! and in particular that the packed-`Square` NUL never leaks through it.
//! No PTY: bytes go straight into the parser, which is enough to fill a grid
//! and to push lines into scrollback.

use rio_vt::ansi::CursorShape;
use rio_vt::crosswords::grid::Dimensions;
use rio_vt::crosswords::Crosswords;
use rio_vt::event::{VoidListener, WindowId};
use rio_vt::performer::handler::Processor;

use term::grid::GridView;
use term::hotspots::UrlFilterChain;
use rio_vt::crosswords::pos::Line;
use term::rio_grid::{absolute_line, rio_line, RioGrid};
use rio_vt::crosswords::pos::Side;
use term::pointer::Modifiers;
use term::selection::{Gesture, Kind, SelectionModel, Window};

#[derive(Clone, Copy)]
struct Size {
    cols: usize,
    rows: usize,
}

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.rows
    }
    fn screen_lines(&self) -> usize {
        self.rows
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

fn term_with(bytes: &[u8], cols: usize, rows: usize) -> Crosswords<VoidListener> {
    let mut term = Crosswords::<VoidListener>::new(
        Size { cols, rows },
        CursorShape::Block,
        VoidListener {},
        WindowId::from(0u64),
        0,
        1000,
    );
    let mut processor = Processor::default();
    processor.advance(&mut term, bytes);
    term
}

/// The one conversion between absolute lines and rio-vt's, each the other's
/// inverse, and the rule at the top edge: above the oldest line the ring
/// holds is that line.
#[test]
fn absolute_and_rio_lines_convert_each_through_the_other() {
    let term = term_with(b"1\r\n2\r\n3\r\n4\r\n5\r\n6\r\n", 10, 3);
    let history = term.history_size();
    assert!(history > 0, "the screen scrolled nothing into history");
    assert_eq!(rio_line(&term, 0), Line(-(history as i32)), "absolute 0 is the oldest");
    assert_eq!(rio_line(&term, history), Line(0), "the screen's top row");
    for line in 0..history + 3 {
        assert_eq!(absolute_line(&term, rio_line(&term, line)), line);
    }
    assert_eq!(absolute_line(&term, Line(-(history as i32) - 5)), 0);
}

#[test]
fn untouched_cells_never_reach_a_text_path_as_nul() {
    let term = term_with(b"ab\r\n", 20, 4);
    let g = RioGrid::new(&term);

    assert_eq!(g.line_len(0), 2, "two cells were written");
    assert_eq!(g.cell(0, 10), ' ', "and the rest read as spaces, not NULs");
    assert!(
        !term::selection::line_text(&g, 0).contains('\0'),
        "no NUL survives the decoder"
    );
    assert_eq!(term::selection::line_text(&g, 0), "ab");
}

#[test]
fn a_selection_over_a_live_grid_copies_what_is_on_it() {
    let mut term = term_with(b"hello world\r\nsecond line\r\n", 40, 6);
    let (lines, columns) = {
        let g = RioGrid::new(&term);
        (g.total_lines(), g.columns())
    };
    let win = Window {
        top_line: 0,
        lines,
        columns,
    };
    let mut model = SelectionModel::new(Kind::Konsole, columns);
    fn gesture(term: &mut Crosswords<VoidListener>, win: Window) -> Gesture<'_, VoidListener> {
        Gesture {
            term,
            win,
            side: Side::Left,
        }
    }

    model.press(gesture(&mut term, win), (0, 0), Modifiers::NONE);
    model.drag_to(gesture(&mut term, win), (5, 0));
    assert_eq!(model.release(gesture(&mut term, win)).as_deref(), Some("hello"));

    assert_eq!(
        model.double_click(gesture(&mut term, win), (8, 0)).as_deref(),
        Some("world")
    );
}

#[test]
fn hotspots_run_over_a_live_grid() {
    let term = term_with(b"visit https://example.com now\r\n", 40, 4);
    let g = RioGrid::new(&term);
    let mut chain = UrlFilterChain::with_url_filter();
    chain.set_image(&g, 0, g.total_lines());

    let spots = chain.hot_spots();
    assert_eq!(spots.len(), 1);
    assert_eq!(spots[0].text(), "https://example.com");
    assert_eq!((spots[0].start_line, spots[0].start_column), (0, 6));
    assert!(chain.hot_spot_at(0, 10).is_some());
}
