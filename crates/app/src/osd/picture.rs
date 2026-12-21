//! What an OSD chassis puts on the glass for one frame: plates and lines of
//! type, in the window's physical pixels. Each chassis builds its own;
//! [`crate::chrome`] turns any of them into records without knowing which
//! chassis drew it.

use term::CellMetrics;

/// One frame of an OSD chassis.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Picture {
    /// Painted in order, each over the ones before it.
    pub items: Vec<Item>,
}

/// A thing on the glass. Colours are straight RGBA, alpha included.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    /// A rounded rectangle, `rect` as x, y, width and height, filled with
    /// `fill` and outlined by `border`'s width and colour where it has one.
    Plate {
        rect: [f32; 4],
        fill: [f32; 4],
        radius: f32,
        border: Option<(f32, [f32; 4])>,
    },
    /// A line of type struck from the OSD type's atlas: each glyph in the
    /// cell its index names, `cell` face pixels magnified `scale` times
    /// across and down, the first cell's top-left at `origin`.
    Text {
        origin: (i32, i32),
        glyphs: Vec<(usize, char)>,
        cell: CellMetrics,
        scale: (u32, u32),
        color: [f32; 4],
    },
}

impl Picture {
    /// Every character its lines strike, which the type's atlas must hold
    /// before the picture is drawn.
    pub fn chars(&self) -> impl Iterator<Item = char> + '_ {
        self.items.iter().flat_map(|item| match item {
            Item::Text { glyphs, .. } => glyphs.as_slice(),
            Item::Plate { .. } => &[],
        })
        .map(|&(_, c)| c)
    }
}
