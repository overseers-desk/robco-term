//! The glass as an OSD chassis places things on it: where the grid's edges
//! show through the screen's curvature and the frame, in the window's
//! physical pixels. Each edge is found by bisection through
//! [`correct_distortion`], the exact map the pointer is read through.

use term::distortion::{correct_distortion, DistortionParams};

/// The screen well in one window, as the curvature in use shows the grid in it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glass {
    /// The well's left edge in the window: the drawn bank's width, and
    /// zero where no bank is drawn.
    pub left: f64,
    /// The well and the grid in it, as the pointer is mapped.
    pub params: DistortionParams,
    /// The window's device pixel ratio.
    pub scale_factor: f64,
}

/// The points along each side [`Glass::inset_rect`] reads the edge at.
const INSET_SAMPLES: usize = 16;

impl Glass {
    /// The well's height, physical pixels.
    pub fn height(&self) -> f64 {
        self.params.height
    }

    /// The window x at height `y` where the glass shows the grid's left edge.
    pub fn left_edge(&self, y: f64) -> f64 {
        let p = &self.params;
        self.left + crossing(0.0, p.width / 2.0, |x| correct_distortion(x, y, p).x >= 0.0)
    }

    /// The window x at height `y` where the glass shows the grid's right edge.
    pub fn right_edge(&self, y: f64) -> f64 {
        let p = &self.params;
        self.left
            + crossing(p.width, p.width / 2.0, |x| {
                correct_distortion(x, y, p).x <= p.total_width
            })
    }

    /// The y at window x `x` where the glass shows the grid's top edge.
    pub fn top_edge(&self, x: f64) -> f64 {
        let (p, x) = (&self.params, x - self.left);
        crossing(0.0, p.height / 2.0, |y| correct_distortion(x, y, p).y >= 0.0)
    }

    /// The y at window x `x` where the glass shows the grid's bottom edge.
    pub fn bottom_edge(&self, x: f64) -> f64 {
        let (p, x) = (&self.params, x - self.left);
        crossing(p.height, p.height / 2.0, |y| {
            correct_distortion(x, y, p).y <= p.total_height
        })
    }

    /// The rectangle inside all four edges, as x, y, width and height in
    /// the window: what the glass shows of the grid wherever it is read.
    pub fn inset_rect(&self) -> [f64; 4] {
        let along = |extent: f64| (0..=INSET_SAMPLES).map(move |i| extent * i as f64 / INSET_SAMPLES as f64);
        let (w, h) = (self.params.width, self.params.height);
        let left = along(h).map(|y| self.left_edge(y)).fold(self.left, f64::max);
        let right = along(h).map(|y| self.right_edge(y)).fold(self.left + w, f64::min);
        let top = along(w).map(|x| self.top_edge(self.left + x)).fold(0.0, f64::max);
        let bottom = along(w).map(|x| self.bottom_edge(self.left + x)).fold(h, f64::min);
        [left, top, (right - left).max(0.0), (bottom - top).max(0.0)]
    }
}

/// Where `shows` turns true between `outside` and `inside`, found by
/// bisection: `outside` itself when it already shows.
fn crossing(mut outside: f64, mut inside: f64, shows: impl Fn(f64) -> bool) -> f64 {
    if shows(outside) {
        return outside;
    }
    for _ in 0..32 {
        let mid = (outside + inside) / 2.0;
        if shows(mid) {
            inside = mid;
        } else {
            outside = mid;
        }
    }
    inside
}

#[cfg(test)]
mod tests {
    use super::*;

    fn glass(curvature: f64) -> Glass {
        Glass {
            left: 40.0,
            params: DistortionParams {
                width: 800.0,
                height: 600.0,
                frame_size: 0.0,
                screen_curvature: curvature,
                screen_curvature_size: term::distortion::SCREEN_CURVATURE_SIZE,
                normalized_screen_scale: 1.0,
                grid_left: 0.0,
                grid_top: 0.0,
                total_width: 800.0,
                total_height: 600.0,
            },
            scale_factor: 1.0,
        }
    }

    #[test]
    fn flat_glass_shows_the_grid_to_its_edges() {
        let flat = glass(0.0);
        assert_eq!(flat.left_edge(300.0), 40.0);
        assert_eq!(flat.right_edge(300.0), 840.0);
        assert_eq!(flat.top_edge(440.0), 0.0);
        assert_eq!(flat.bottom_edge(440.0), 600.0);
        assert_eq!(flat.inset_rect(), [40.0, 0.0, 800.0, 600.0]);
    }

    /// Curved glass draws the grid's edges in, furthest at the corners.
    #[test]
    fn curved_glass_draws_the_edges_in_most_at_the_corners() {
        let curved = glass(0.5);
        let (middle, corner) = (curved.left_edge(300.0), curved.left_edge(0.0));
        assert!(40.0 < middle && middle < corner, "{middle} {corner}");
        assert!(curved.right_edge(0.0) < curved.right_edge(300.0));
        assert!(curved.top_edge(40.0) > curved.top_edge(440.0));
        assert!(curved.bottom_edge(40.0) < curved.bottom_edge(440.0));
        let [x, y, w, h] = curved.inset_rect();
        assert!((x - corner).abs() < 1e-6, "{x} {corner}");
        assert!(y > 0.0 && x + w < 840.0 && y + h < 600.0);
    }
}
