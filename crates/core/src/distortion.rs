//! Screen curvature on the pointer's side: a click on the bent glass mapped
//! to the grid cell drawn under it, and a grid cell mapped to where it shows.
//!
//! The picture is the well's own, texel for pixel; the frame stands over its
//! edge, and the glass is the opening the frame leaves. At each point of the
//! glass the shader draws the picture texel the curvature's bend sends that
//! point to. A click is mapped by the same bend in the same direction, and
//! lands exactly on what was drawn under it. The other direction needs the
//! bend's inverse, which [`forward_distort`] solves for.
//!
//! Applied on every pointer path (press, release, move): `app`'s
//! window/mouse code calls [`correct_distortion`] before turning a
//! widget-space point into a terminal-grid coordinate. [`glass_point`] reads
//! the same map on the glass's side, where the bezel's clearance is measured
//! (`chassis::frame::frame_size`).

/// The screen/chassis geometry and runtime settings the distortion
/// transform needs: `width`/`height` are the well, the rectangle the
/// renderer's offscreen target covers and a pointer position arrives in;
/// `frame_size` is how far the frame stands over it, `screen_curvature(_size)`
/// and `normalized_screen_scale` are the curvature settings; and
/// `grid_left`/`grid_top` with `total_width`/`total_height` are the grid's
/// own rectangle inside that well, which is what the corrected point is
/// expressed against.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DistortionParams {
    /// The well's width in pixels: the pointer-input area, and the size of
    /// the offscreen target the renderer draws into.
    pub width: f64,
    /// The well's height in pixels.
    pub height: f64,
    /// How far the frame stands over the well's edge: the glass opening is
    /// the well less `frame_size / (1 + 2 * frame_size)` of it on each side.
    pub frame_size: f64,
    /// Screen curvature strength.
    pub screen_curvature: f64,
    /// Screen curvature size scaling factor.
    pub screen_curvature_size: f64,
    /// Scale factor normalizing curvature to the on-screen curved-glass
    /// region, measured in logical pixels ([`normalized_screen_scale`]).
    pub normalized_screen_scale: f64,
    /// Where the grid's rectangle starts inside the well, in pixels from
    /// its left: the whole pixel the renderer draws the grid from
    /// (`Well::grid_left`). A pointer read against another would report a
    /// different cell than the one drawn under it.
    pub grid_left: f64,
    /// Where it starts from the well's top (`Well::grid_top`).
    pub grid_top: f64,
    /// The grid's own width in pixels, which the frame and the margin have
    /// already been taken out of (`Well::term_size`).
    pub total_width: f64,
    /// The grid's own height in pixels.
    pub total_height: f64,
}

/// Point in the undistorted grid-texture space `correct_distortion` maps
/// into.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

/// Click to grid: a pointer coordinate in well-pixel space (`x`, `y`) maps
/// to the point in the grid's own space that the glass draws there.
///
/// The shader reads the picture at the pixel's own coordinate moved by the
/// curvature's bend (`pictureCoordinates`), so this is the pixel itself plus
/// the bend's displacement in pixels, less where the grid starts inside the
/// well. Written that way flat glass gives the pixel back to the bit under
/// any frame, and no cell boundary can flip.
///
/// The frame enters only as the span the bend is measured in. Like the
/// margin, it reaches the grid by making it smaller (`Well::term_size` takes
/// both off before dividing by the cell), and the renderer stands that
/// smaller grid in the well at `grid_left`/`grid_top`, so the grid's
/// rectangle carries their whole effect on both sides of the glass.
pub fn correct_distortion(x: f64, y: f64, p: &DistortionParams) -> Point {
    let (_, bent) = on_glass(x, y, p);
    let span = 1.0 + p.frame_size * 2.0;
    Point {
        x: x + bent[0] * p.width / span - p.grid_left,
        y: y + bent[1] * p.height / span - p.grid_top,
    }
}

/// Where a well pixel stands on the glass, in pixels of the opening: 0 at
/// the opening's left and top edges, the well's own width and height at its
/// right and bottom. The shader's `distortCoordinates` scaled to the well,
/// which is what its glass edge and its masks are drawn by.
pub fn glass_point(x: f64, y: f64, p: &DistortionParams) -> Point {
    let (padded, bent) = on_glass(x, y, p);
    Point {
        x: (padded[0] + bent[0]) * p.width,
        y: (padded[1] + bent[1]) * p.height,
    }
}

/// A well pixel in the span of the glass opening, where 0 and 1 are the
/// opening's edges, and the curvature's bend there in that same span: the
/// shader's `paddedCoords` and `bend`, in its order.
fn on_glass(x: f64, y: f64, p: &DistortionParams) -> ([f64; 2], [f64; 2]) {
    let padded = [
        x / p.width * (1.0 + p.frame_size * 2.0) - p.frame_size,
        y / p.height * (1.0 + p.frame_size * 2.0) - p.frame_size,
    ];
    let cc = [padded[0] - 0.5, padded[1] - 0.5];
    let dist = (cc[0] * cc[0] + cc[1] * cc[1])
        * p.screen_curvature
        * p.screen_curvature_size
        * p.normalized_screen_scale;
    (padded, [cc[0] * (1.0 + dist) * dist, cc[1] * (1.0 + dist) * dist])
}

/// Screen curvature size scaling constant: `0.6`. Not a config key (it has
/// no setter, no preset ever touches it, and it is not one of the
/// `compose*` keys extracted into config), so it is a constant here rather
/// than a [`config`](../../config/index.html) field.
pub const SCREEN_CURVATURE_SIZE: f64 = 0.6;

/// Normalizes curvature strength to the on-screen box the curved glass
/// fills, measured in *logical* pixels: the unit the render chain's
/// geometry normalizes the shader's curvature and frame uniforms in, so a
/// caller passes the well's physical size divided by the scale factor,
/// while the pointer position itself and [`DistortionParams::width`] and
/// `height` stay physical. A window manager free to grant no size at all
/// is why the denominator is floored at 1.
pub fn normalized_screen_scale(width: f64, height: f64) -> f64 {
    1024.0 / (0.5 * width + 0.5 * height).max(1.0)
}

/// Grid to glass: where a point in [`correct_distortion`]'s output space
/// (grid pixels) shows on the glass, in its input space (well pixels). The
/// input method's candidate window is placed by it.
///
/// The exact inverse of [`correct_distortion`]. The grid origin is put back
/// first, which gives the pixel's place in the well after the bend. The bend
/// is radial about the glass's centre, so the pixel before it lies on the
/// same ray, at a distance `r` from the centre that satisfies
/// `r * (1 + K r^2 + K^2 r^4) = R`, where `R` is the distance after it and
/// `K` the curvature's three settings multiplied together. The left side
/// rises with `r` whatever the sign of `K`, its slope `1 + 3 K r^2 + 5 K^2
/// r^4` having no real root, so there is one root and Newton's method started
/// at `R` finds it: from above for `K > 0`, where it never overshoots, and
/// from below for `K < 0`, glass bent the other way. It stops once a step
/// moves `r` by less than a part in 10^15 of `R`. The result is the pixel
/// plus a displacement, as in [`correct_distortion`], so flat glass (`K` of
/// zero, which bends nothing) gives the pixel back to the bit.
pub fn forward_distort(x: f64, y: f64, p: &DistortionParams) -> Point {
    // Back in well pixels, where the bend is measured from.
    let x = x + p.grid_left;
    let y = y + p.grid_top;
    let span = 1.0 + p.frame_size * 2.0;
    // The bent point in the opening's span, measured from its centre.
    let q = [
        x / p.width * span - p.frame_size - 0.5,
        y / p.height * span - p.frame_size - 0.5,
    ];
    let k = p.screen_curvature * p.screen_curvature_size * p.normalized_screen_scale;
    let big_r = (q[0] * q[0] + q[1] * q[1]).sqrt();
    if big_r == 0.0 || k == 0.0 {
        return Point { x, y };
    }
    let mut r = big_r;
    for _ in 0..64 {
        let d = k * r * r;
        let step = (r * (1.0 + d + d * d) - big_r) / (1.0 + 3.0 * d + 5.0 * d * d);
        r -= step;
        if step.abs() <= big_r * 1e-15 {
            break;
        }
    }
    // The centre-relative point before the bend is `q` scaled by `r / R`.
    let scale = r / big_r;
    Point {
        x: x + (q[0] * scale - q[0]) * p.width / span,
        y: y + (q[1] * scale - q[1]) * p.height / span,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx_eq(a: f64, b: f64, eps: f64) -> bool {
        (a - b).abs() <= eps
    }

    /// The required property: identity at zero curvature. With
    /// `screen_curvature == 0`, the quadratic distortion term vanishes
    /// regardless of `screen_curvature_size`/`normalized_screen_scale`, and
    /// with no frame inset and a grid filling the well the transform is the
    /// identity on the input point.
    #[test]
    fn identity_at_zero_curvature_no_frame_grid_fills_the_well() {
        let p = DistortionParams {
            width: 200.0,
            height: 150.0,
            frame_size: 0.0,
            screen_curvature: 0.0,
            screen_curvature_size: 1.0,
            normalized_screen_scale: 1.0,
            grid_left: 0.0,
            grid_top: 0.0,
            total_width: 200.0,
            total_height: 150.0,
        };
        for &(x, y) in &[(0.0, 0.0), (50.0, 30.0), (199.0, 149.0), (100.0, 75.0)] {
            let out = correct_distortion(x, y, &p);
            assert!(approx_eq(out.x, x, 1e-9), "x: {} vs {}", out.x, x);
            assert!(approx_eq(out.y, y, 1e-9), "y: {} vs {}", out.y, y);
        }
    }

    /// On flat glass a frame moves nothing: a well pixel is that pixel less
    /// where the grid starts, by exact equality and not to a tolerance,
    /// whatever the frame, so a point on a cell's edge stays on that cell.
    /// The frame only makes the grid smaller, which moves its origin.
    #[test]
    fn on_flat_glass_a_frame_moves_nothing() {
        for frame_size in [0.0, 0.015, 0.0371, 0.05, 0.25] {
            let p = DistortionParams {
                width: 1295.0,
                height: 786.0,
                frame_size,
                screen_curvature: 0.0,
                screen_curvature_size: SCREEN_CURVATURE_SIZE,
                normalized_screen_scale: 1.0 / 0.95,
                grid_left: 47.0,
                grid_top: 41.0,
                total_width: 1200.0,
                total_height: 704.0,
            };
            for &(x, y) in &[(0.0, 0.0), (47.0, 41.0), (123.25, 87.5), (647.5, 393.0), (1294.0, 785.0)] {
                let out = correct_distortion(x, y, &p);
                assert_eq!(
                    (out.x, out.y),
                    (x - 47.0, y - 41.0),
                    "({x}, {y}) under frame {frame_size}"
                );
            }
        }
    }

    /// The glass opening's edges: on flat glass the well pixel the frame's
    /// inner edge stands over, `frame_size / (1 + 2 * frame_size)` of the
    /// well in from each side, is the opening's origin and its far corner.
    #[test]
    fn the_glass_opening_starts_where_the_frame_stops() {
        let p = DistortionParams {
            width: 800.0,
            height: 600.0,
            frame_size: 0.05,
            screen_curvature: 0.0,
            screen_curvature_size: SCREEN_CURVATURE_SIZE,
            normalized_screen_scale: 1.2,
            grid_left: 40.0,
            grid_top: 30.0,
            total_width: 720.0,
            total_height: 540.0,
        };
        let inset = 0.05 / 1.1;
        let near = glass_point(inset * 800.0, inset * 600.0, &p);
        let far = glass_point((1.0 - inset) * 800.0, (1.0 - inset) * 600.0, &p);
        assert!(approx_eq(near.x, 0.0, 1e-9) && approx_eq(near.y, 0.0, 1e-9), "{near:?}");
        assert!(approx_eq(far.x, 800.0, 1e-9) && approx_eq(far.y, 600.0, 1e-9), "{far:?}");
    }

    /// Sampled points cross-checked against an independent re-implementation
    /// of the same formula (see the Python transcription reproduced inline
    /// below as the exact values it printed), so this isn't just "the Rust
    /// implementation agrees with itself".
    ///
    /// Python:
    /// ```python
    /// def correct_distortion(x, y, width, height, frame_size,
    ///                        curvature, curvature_size, scale,
    ///                        total_width, total_height):
    ///     span = 1 + 2 * frame_size
    ///     u = x / width * span - frame_size
    ///     v = y / height * span - frame_size
    ///     r2 = (u - 0.5) ** 2 + (v - 0.5) ** 2
    ///     d = r2 * curvature * curvature_size * scale
    ///     return (
    ///         x + (u - 0.5) * (1 + d) * d * width / span
    ///             - (width - total_width) // 2,
    ///         y + (v - 0.5) * (1 + d) * d * height / span
    ///             - (height - total_height) // 2,
    ///     )
    /// ```
    #[test]
    fn sampled_points_match_independent_python_reimplementation() {
        let p = DistortionParams {
            width: 300.0,
            height: 200.0,
            frame_size: 0.02,
            screen_curvature: 0.3,
            screen_curvature_size: 0.6,
            normalized_screen_scale: 1.0,
            // Where the transcription's `// 2` terms stand the grid.
            grid_left: 10.0,
            grid_top: 10.0,
            total_width: 280.0,
            total_height: 180.0,
        };

        // Well-center, corner-ish, and off-axis points; values from
        // actually running the Python transcription above at these exact
        // inputs. The center is the bend's fixed point, so it comes back as
        // the center of the grid, ten pixels in on each axis.
        let cases: &[((f64, f64), (f64, f64))] = &[
            ((150.0, 100.0), (140.0, 90.0)),
            ((10.0, 10.0), (-12.392526982477822, -7.966624488735741)),
            ((290.0, 190.0), (292.3925269824778, 187.96662448873573)),
            ((80.0, 150.0), (68.36997669231923, 141.16430236262912)),
        ];
        for &((x, y), (ex, ey)) in cases {
            let out = correct_distortion(x, y, &p);
            assert!(approx_eq(out.x, ex, 1e-6), "x: got {} want {}", out.x, ex);
            assert!(approx_eq(out.y, ey, 1e-6), "y: got {} want {}", out.y, ey);
        }
    }

    /// Cross-checked at a few points against `1024 / max(1, 0.5*width +
    /// 0.5*height)` computed by hand.
    #[test]
    fn normalized_screen_scale_matches_the_defining_formula() {
        assert!(approx_eq(
            normalized_screen_scale(1024.0, 768.0),
            1024.0 / 896.0,
            1e-9
        ));
        assert!(approx_eq(
            normalized_screen_scale(2048.0, 1536.0),
            1024.0 / 1792.0,
            1e-9
        ));
        // Floored at 1: a window manager that grants no size at all must
        // not divide by zero.
        assert!(approx_eq(normalized_screen_scale(0.0, 0.0), 1024.0, 1e-9));
    }

    /// The required property: `forward_distort(correct_distortion(x, y, p), p)`
    /// is the identity, bit for bit, at `screen_curvature == 0.0`, for a nonzero frame
    /// size and a grid smaller than the well too. The bend vanishes
    /// identically, and the grid origin `forward_distort` adds back is the
    /// one `correct_distortion` took off.
    #[test]
    fn round_trip_is_exact_identity_at_zero_curvature() {
        let p = DistortionParams {
            width: 800.0,
            height: 600.0,
            frame_size: 0.03,
            screen_curvature: 0.0,
            screen_curvature_size: SCREEN_CURVATURE_SIZE,
            normalized_screen_scale: 1.2,
            grid_left: 20.0,
            grid_top: 20.0,
            total_width: 760.0,
            total_height: 560.0,
        };
        for &fx in &[0.0, 0.25, 0.5, 0.75, 1.0] {
            for &fy in &[0.0, 0.25, 0.5, 0.75, 1.0] {
                let x = fx * p.width;
                let y = fy * p.height;
                let texture = correct_distortion(x, y, &p);
                let back = forward_distort(texture.x, texture.y, &p);
                assert!(
                    back.x == x && back.y == y,
                    "({x}, {y}) -> ({}, {}) -> ({}, {}); want ({x}, {y}) exactly",
                    texture.x,
                    texture.y,
                    back.x,
                    back.y
                );
            }
        }
    }

    /// Nonzero curvature: the round trip comes back to the starting pixel at
    /// every `screen_curvature` any bundled preset uses, and at the same
    /// strengths bent the other way, which a config file can ask for and the
    /// shader and the pointer both bend by (production-scale
    /// window geometry, a 5x5 grid of well pixels spanning the well, a frame
    /// and a grid smaller than the well). The tolerance is 1e-6 px: the
    /// bend's evaluation and the solve each round at about 1e-13 px on an
    /// 800 px well, so it leaves several orders of margin and still sits a
    /// million times below the pixel.
    #[test]
    fn round_trip_returns_to_the_starting_pixel_across_curvature() {
        let base = DistortionParams {
            width: 800.0,
            height: 600.0,
            frame_size: 0.03,
            screen_curvature: 0.0,
            screen_curvature_size: SCREEN_CURVATURE_SIZE,
            normalized_screen_scale: 1.2,
            grid_left: 20.0,
            grid_top: 20.0,
            total_width: 760.0,
            total_height: 560.0,
        };

        for curvature in [-0.7, -0.4, -0.1, 0.1, 0.2, 0.3, 0.4, 0.5, 0.7] {
            let p = DistortionParams {
                screen_curvature: curvature,
                ..base
            };
            let mut worst = 0.0_f64;
            for &fx in &[0.0, 0.25, 0.5, 0.75, 1.0] {
                for &fy in &[0.0, 0.25, 0.5, 0.75, 1.0] {
                    let x = fx * p.width;
                    let y = fy * p.height;
                    let texture = correct_distortion(x, y, &p);
                    let back = forward_distort(texture.x, texture.y, &p);
                    worst = worst.max((back.x - x).abs()).max((back.y - y).abs());
                }
            }
            assert!(
                worst <= 1e-6,
                "screen_curvature {curvature}: worst round-trip error {worst}px exceeds 1e-6px"
            );
        }
    }

    /// The case a click reproduces and every test above misses: a grid
    /// smaller than the well, which is what a nonzero `screen.margin`
    /// produces once `Well::term_size` has floored the remaining space
    /// to whole cells. On flat glass with no moulding the answer is the
    /// well pixel less where the grid starts, exactly, at the bottom of the
    /// screen as much as at the top.
    ///
    /// The geometry is the 900x700 window issue #27 was measured on, with
    /// the shipped margin: a 624-pixel-tall grid seated 38 pixels down.
    #[test]
    fn a_well_pixel_maps_to_that_pixel_less_the_grid_origin() {
        let p = DistortionParams {
            width: 900.0,
            height: 700.0,
            frame_size: 0.0,
            screen_curvature: 0.0,
            screen_curvature_size: SCREEN_CURVATURE_SIZE,
            normalized_screen_scale: 1.2,
            grid_left: 42.0,
            grid_top: 38.0,
            total_width: 816.0,
            total_height: 624.0,
        };
        for &(x, y) in &[(0.0, 0.0), (300.0, 420.0), (899.0, 699.0)] {
            let out = correct_distortion(x, y, &p);
            assert!(
                approx_eq(out.x, x - 42.0, 1e-9) && approx_eq(out.y, y - 38.0, 1e-9),
                "({x}, {y}) -> ({}, {}); want ({}, {})",
                out.x,
                out.y,
                x - 42.0,
                y - 38.0
            );
        }
    }
}
