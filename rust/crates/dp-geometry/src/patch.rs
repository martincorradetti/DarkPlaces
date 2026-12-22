//! Curved surfaces: grids of quadratic Bézier patches, as Quake 3 maps use.
//!
//! Derived from `curves.c` by Ashley Rose Hale (LadyHavoc), who placed it in
//! the public domain.
//!
//! A surface is a grid of control points with an odd number of columns and
//! rows. Every 3x3 block of them, sharing its edges with its neighbours, is one
//! patch. The *tessellation* of a direction is how many segments replace each
//! half of a patch; 0 means one segment for the whole patch.

/// The control points of a surface.
#[derive(Clone, Copy, Debug)]
pub struct ControlGrid<'a> {
    values: &'a [f32],
    width: usize,
    height: usize,
    components: usize,
}

impl<'a> ControlGrid<'a> {
    /// A grid of `width` by `height` points of `components` values each, row by
    /// row. Returns `None` if a dimension is even or there are too few values.
    pub fn new(values: &'a [f32], width: usize, height: usize, components: usize) -> Option<Self> {
        let len = width.checked_mul(height)?.checked_mul(components)?;
        (is_grid_size(width) && is_grid_size(height)).then_some(Self {
            values: values.get(..len)?,
            width,
            height,
            components,
        })
    }

    fn point(&self, x: usize, y: usize) -> &'a [f32] {
        &self.values[(y * self.width + x) * self.components..][..self.components]
    }

    /// The tessellation along x that keeps the surface within `tolerance`.
    pub fn tessellation_x(&self, tolerance: f32) -> i32 {
        let areas = (0..self.height).flat_map(|y| {
            (0..self.width - 1)
                .step_by(2)
                .map(move |x| (self.point(x, y), self.point(x + 1, y), self.point(x + 2, y)))
        });
        tessellation_for(areas, tolerance)
    }

    /// The tessellation along y that keeps the surface within `tolerance`.
    pub fn tessellation_y(&self, tolerance: f32) -> i32 {
        let areas = (0..self.height - 1).step_by(2).flat_map(|y| {
            (0..self.width)
                .map(move |x| (self.point(x, y), self.point(x, y + 1), self.point(x, y + 2)))
        });
        tessellation_for(areas, tolerance)
    }

    /// Where `point` is in the grid, looking only at patch corners.
    fn find_patch_corner(&self, point: &[f32]) -> Option<GridPosition> {
        // Smaller than the finest grid of the map editor, but large enough to
        // ignore rounding.
        let same = |a: &f32, b: &f32| f64::from((a - b).abs()) <= 0.05 || (a - b).is_nan();
        (0..self.height)
            .step_by(2)
            .flat_map(|y| {
                (0..self.width)
                    .step_by(2)
                    .map(move |x| GridPosition { x, y })
            })
            .find(|at| {
                let candidate = self.point(at.x, at.y);
                point.iter().zip(candidate).all(|(a, b)| same(a, b))
            })
    }

    fn corners(&self) -> [GridPosition; 4] {
        let (right, bottom) = (self.width - 1, self.height - 1);
        [(0, 0), (right, 0), (0, bottom), (right, bottom)].map(|(x, y)| GridPosition { x, y })
    }
}

/// Whether a control grid can have this many columns or rows.
pub fn is_grid_size(size: usize) -> bool {
    size % 2 == 1
}

fn tessellation_for<'a>(
    curves: impl Iterator<Item = (&'a [f32], &'a [f32], &'a [f32])>,
    tolerance: f32,
) -> i32 {
    let largest = curves
        .map(|(start, control, end)| squared_area(start, control, end))
        .fold(
            0.0,
            |largest: f32, area| if largest < area { area } else { largest },
        );

    // The square root of twice the area between the curve and a straight line.
    let error = (f64::from(largest / 64.0).powf(0.25) / f64::from(tolerance)) as f32;
    if f64::from(error) < 0.0001 {
        0 // flat
    } else if error < 2.0 {
        1
    } else if error.is_finite() {
        (f64::from(error).ln() / 2.0_f64.ln()).floor() as i32 + 1
    } else {
        // A tolerance of zero. The original converts infinity to int, which on
        // x86 gives the smallest one, so the caller's lower limit applies.
        i32::MIN + 1
    }
}

/// Nine times the squared area between the curve and the line from its start
/// to its end, which is a measure of how far apart the two are.
fn squared_area(start: &[f32], control: &[f32], end: &[f32]) -> f32 {
    // Positions have three components; knowing that in advance is faster.
    match (start, control, end) {
        (&[a, b, c], &[d, e, f], &[g, h, i]) => {
            squared_area_of([(a, d, g), (b, e, h), (c, f, i)].into_iter())
        }
        _ => {
            let components = start.iter().zip(control).zip(end);
            squared_area_of(components.map(|((&a, &c), &b)| (a, c, b)))
        }
    }
}

fn squared_area_of(components: impl Iterator<Item = (f32, f32, f32)>) -> f32 {
    // The area under a quadratic curve is 2/3 of its control triangle. The
    // number of components isn't always three, which rules out a cross product.
    let (mut aa, mut bb, mut ab) = (0.0, 0.0, 0.0);
    for (start, control, end) in components {
        let (a, b) = (start - control, end - control);
        aa += a * a;
        ab += a * b;
        bb += b * b;
    }
    aa * bb - ab * ab
}

/// How many points `size` control points become.
pub fn tessellated_size(size: usize, tessellation: usize) -> usize {
    match tessellation {
        0 => (size - 1) / 2 + 1,
        n => (size - 1) * n + 1,
    }
}

/// Evaluates a surface at a regular grid of points.
///
/// `width` and `height` are the odd dimensions of the control grid and `tess_x`
/// and `tess_y` its tessellation. `control` is asked for control points by
/// index. `output` receives an index and a point, in no particular order within
/// a patch, for a grid of [`tessellated_size`] columns and rows. Points on an
/// edge between two patches are given once for each patch, and the last one
/// counts.
#[inline]
pub fn tessellate<const N: usize>(
    (width, height): (usize, usize),
    (tess_x, tess_y): (usize, usize),
    control: impl Fn(usize) -> [f32; N],
    mut output: impl FnMut(usize, [f32; N]),
) {
    assert!(is_grid_size(width) && is_grid_size(height));
    const COLUMNS: usize = 32;
    let (steps_x, steps_y) = ((2 * tess_x).max(1), (2 * tess_y).max(1));
    let output_width = tessellated_size(width, tess_x);

    for top in (0..height - 1).step_by(2) {
        for left in (0..width - 1).step_by(2) {
            let grid: [[[f32; N]; 3]; 3] = core::array::from_fn(|y| {
                core::array::from_fn(|x| control((top + y) * width + left + x))
            });
            let corner = (top / 2 * steps_y) * output_width + left / 2 * steps_x;
            // Every row needs the same weights along x, so calculate them once
            // for as many columns as fit in a small buffer.
            for first in (0..=steps_x).step_by(COLUMNS) {
                let mut buffer = [[0.0; 3]; COLUMNS];
                let columns = &mut buffer[..(steps_x + 1 - first).min(COLUMNS)];
                for (x, weights) in columns.iter_mut().enumerate() {
                    *weights = quadratic_weights(first + x, steps_x);
                }
                for y in 0..=steps_y {
                    // Collapse the three rows into the control points of one
                    // curve.
                    let weights = quadratic_weights(y, steps_y);
                    let curve: [[f32; N]; 3] = core::array::from_fn(|x| {
                        blend(&[grid[0][x], grid[1][x], grid[2][x]], weights)
                    });
                    let start = corner + y * output_width + first;
                    for (x, weights) in columns.iter().enumerate() {
                        output(start + x, blend(&curve, *weights));
                    }
                }
            }
        }
    }
}

fn quadratic_weights(step: usize, steps: usize) -> [f32; 3] {
    // Converting from a signed 32-bit integer is the fastest.
    let t = step as i32 as f32 / steps as i32 as f32;
    [(1.0 - t) * (1.0 - t), (1.0 - t) * (2.0 * t), t * t]
}

fn blend<const N: usize>(points: &[[f32; N]; 3], weights: [f32; 3]) -> [f32; N] {
    core::array::from_fn(|i| {
        points[0][i] * weights[0] + points[1][i] * weights[1] + points[2][i] * weights[2]
    })
}

/// Fills `elements` with the triangles of a grid of `width` by `height` points
/// whose first point has index `first`. Each cell takes six elements.
pub fn grid_triangles(elements: &mut [i32], width: usize, height: usize, first: i32) {
    if width < 2 || height < 2 {
        return;
    }
    let stride = width as i32;
    let rows = elements.chunks_exact_mut((width - 1) * 6).take(height - 1);
    for (y, row) in rows.enumerate() {
        let start = first + y as i32 * stride;
        // Odd rows run backwards, so that neighbouring triangles stay close
        // together in the list.
        let backwards = y % 2 == 1;
        for (x, cell) in row.chunks_exact_mut(6).enumerate() {
            let x = x as i32;
            let above = start + if backwards { stride - 2 - x } else { x };
            let below = above + stride;
            cell.copy_from_slice(&if backwards {
                [below, below + 1, above + 1, above, below, above + 1]
            } else {
                [above, below, above + 1, below, below + 1, above + 1]
            });
        }
    }
}

/// The tessellation of a surface in both directions.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tessellation {
    /// Along x.
    pub x: i32,
    /// Along y.
    pub y: i32,
}

impl Tessellation {
    fn along(&mut self, axis: Axis) -> &mut i32 {
        match axis {
            Axis::X => &mut self.x,
            Axis::Y => &mut self.y,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct GridPosition {
    x: usize,
    y: usize,
}

#[derive(Clone, Copy, Debug)]
enum Axis {
    X,
    Y,
}

/// If both positions are on one row or column, its axis and their distance.
fn side_between(a: GridPosition, b: GridPosition) -> Option<(Axis, usize)> {
    match (a.x.abs_diff(b.x), a.y.abs_diff(b.y)) {
        (0, 0) => None,
        (0, dy) => Some((Axis::Y, dy)),
        (dx, 0) => Some((Axis::X, dx)),
        _ => None,
    }
}

/// Raises the tessellation of either surface where they share an edge, so that
/// no gap shows between them. Entry `i` of `first_levels` and `second_levels`
/// are the same level of detail. Returns whether anything changed.
pub fn match_tessellation(
    first: &ControlGrid,
    first_levels: &mut [Tessellation],
    second: &ControlGrid,
    second_levels: &mut [Tessellation],
) -> bool {
    // Every corner of one surface that the other surface has too. Two such
    // points make a shared edge.
    let mut shared = [None; 8];
    let (of_first, of_second) = shared.split_at_mut(4);
    for (pair, corner) in of_first.iter_mut().zip(first.corners()) {
        let point = first.point(corner.x, corner.y);
        *pair = second.find_patch_corner(point).map(|other| (corner, other));
    }
    for (pair, corner) in of_second.iter_mut().zip(second.corners()) {
        let point = second.point(corner.x, corner.y);
        *pair = first.find_patch_corner(point).map(|other| (other, corner));
    }

    let mut changed = false;
    for (i, a) in shared.iter().enumerate() {
        for b in &shared[i + 1..] {
            let (Some(a), Some(b)) = (a, b) else { continue };
            let (Some((axis1, length1)), Some((axis2, length2))) =
                (side_between(a.0, b.0), side_between(a.1, b.1))
            else {
                continue;
            };
            if length1 != length2 {
                continue; // the edge has a different number of control points
            }
            for (level1, level2) in first_levels.iter_mut().zip(second_levels.iter_mut()) {
                let (tess1, tess2) = (level1.along(axis1), level2.along(axis2));
                if tess1 != tess2 {
                    let finer = (*tess1).max(*tess2);
                    (*tess1, *tess2) = (finer, finer);
                    changed = true;
                }
            }
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A quarter cylinder: flat along y, curved along x.
    const ARCH: [f32; 27] = [
        0.0, 0.0, 0.0, 0.0, 0.0, 64.0, 64.0, 0.0, 64.0, //
        0.0, 32.0, 0.0, 0.0, 32.0, 64.0, 64.0, 32.0, 64.0, //
        0.0, 64.0, 0.0, 0.0, 64.0, 64.0, 64.0, 64.0, 64.0,
    ];

    #[test]
    fn only_the_curved_direction_is_subdivided() {
        let grid = ControlGrid::new(&ARCH, 3, 3, 3).unwrap();
        assert!(grid.tessellation_x(1.0) > 1);
        assert_eq!(grid.tessellation_y(1.0), 0);
    }

    #[test]
    fn grids_with_even_sizes_or_missing_points_are_rejected() {
        assert!(ControlGrid::new(&ARCH, 2, 3, 3).is_none());
        assert!(ControlGrid::new(&ARCH, 3, 5, 3).is_none());
    }

    #[test]
    fn tessellation_covers_every_output_point_and_keeps_the_corners() {
        let (tx, ty) = (4, 0);
        let (w, h) = (tessellated_size(3, tx), tessellated_size(3, ty));
        let mut out = vec![[f32::NAN; 3]; w * h];
        let point = |i: usize| [ARCH[3 * i], ARCH[3 * i + 1], ARCH[3 * i + 2]];
        tessellate((3, 3), (tx, ty), point, |i, p| out[i] = p);
        assert!(out.iter().flatten().all(|v| v.is_finite()));
        assert_eq!(out[0], point(0));
        assert_eq!(out[w * h - 1], point(8));
    }

    #[test]
    fn neighbours_get_the_finer_tessellation_on_the_shared_edge() {
        let shifted: Vec<f32> = ARCH
            .chunks(3)
            .flat_map(|p| [p[0], p[1] + 64.0, p[2]])
            .collect();
        let a = ControlGrid::new(&ARCH, 3, 3, 3).unwrap();
        let b = ControlGrid::new(&shifted, 3, 3, 3).unwrap();
        let mut a_levels = [Tessellation { x: 2, y: 1 }];
        let mut b_levels = [Tessellation { x: 5, y: 3 }];
        assert!(match_tessellation(&a, &mut a_levels, &b, &mut b_levels));
        assert_eq!(a_levels, [Tessellation { x: 5, y: 1 }]);
        assert_eq!(b_levels, [Tessellation { x: 5, y: 3 }]);
        assert!(!match_tessellation(&a, &mut a_levels, &b, &mut b_levels));
    }
}
