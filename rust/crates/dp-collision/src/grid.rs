//! The grid that finds the objects near a place: square columns seen from above,
//! each with a list of the objects in it.

use core::ops::Range;

use dp_math::vector::Vec3;

/// The number of cells along each side.
pub const SIDE: usize = 128;

/// Where the cells are. The layout is a part of `world_t`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Grid {
    /// What to add to a position before scaling it.
    pub bias: Vec3,
    /// Cells per unit.
    pub scale: Vec3,
    /// The lowest corner.
    pub mins: Vec3,
    /// The highest corner.
    pub maxs: Vec3,
    /// The distance between the two.
    pub size: Vec3,
}

/// A rectangle of cells. A range that ends before it starts is empty.
#[derive(Clone, Debug, PartialEq)]
pub struct Cells {
    /// Cells along the first axis.
    pub columns: Range<i32>,
    /// Cells along the second axis.
    pub rows: Range<i32>,
}

impl Grid {
    /// A grid around a box, with cells of at least the size `smallest`.
    pub fn new(mins: Vec3, maxs: Vec3, smallest: f32) -> Self {
        let mut grid = Self::default();
        for i in 0..3 {
            let (size, least) = (maxs[i] - mins[i], SIDE as f32 * smallest);
            // Not `max`, which differs if one of them isn't a number.
            let size = if size > least { size } else { least };
            grid.size[i] = size;
            grid.mins[i] = (mins[i] + maxs[i] - size) * 0.5;
            grid.maxs[i] = (mins[i] + maxs[i] + size) * 0.5;
            grid.bias[i] = -grid.mins[i];
            grid.scale[i] = SIDE as f32 / size;
        }
        grid
    }

    /// The cells that a box touches, including those outside of the grid.
    fn touched(&self, mins: &Vec3, maxs: &Vec3) -> Cells {
        let cell = |v: &Vec3, i: usize| whole((v[i] + self.bias[i]) * self.scale[i]);
        Cells {
            columns: cell(mins, 0)..cell(maxs, 0).wrapping_add(1),
            rows: cell(mins, 1)..cell(maxs, 1).wrapping_add(1),
        }
    }

    /// The cells to search for objects that touch a box.
    pub fn search(&self, mins: &Vec3, maxs: &Vec3) -> Cells {
        let Cells { columns, rows } = self.touched(mins, maxs);
        let inside = |cells: Range<i32>| cells.start.max(0)..cells.end.min(SIDE as i32);
        Cells {
            columns: inside(columns),
            rows: inside(rows),
        }
    }

    /// The cells to put an object in, or `None` if it is partly outside of the grid
    /// or needs more than `most` cells.
    ///
    /// If the object reaches so far that the last cell doesn't fit in an integer, it is
    /// outside, too. In C it depends on the compiler whether it is lost.
    pub fn place(&self, mins: &Vec3, maxs: &Vec3, most: i64) -> Option<Cells> {
        const TOO_FAR: i32 = i32::MIN + 1;
        let cells = self.touched(mins, maxs);
        let Cells { columns, rows } = &cells;
        let length = |cells: &Range<i32>| i64::from(cells.end) - i64::from(cells.start);
        let inside = |cells: &Range<i32>| {
            cells.start >= 0 && cells.end <= SIDE as i32 && cells.end != TOO_FAR
        };
        (inside(columns) && inside(rows) && length(columns) * length(rows) <= most).then_some(cells)
    }
}

impl Cells {
    /// The places of the cells in a list of all, row by row.
    pub fn iter(&self) -> impl Iterator<Item = usize> + use<> {
        let columns = self.columns.clone();
        self.rows.clone().flat_map(move |row| {
            columns
                .clone()
                .map(move |column| row as usize * SIDE + column as usize)
        })
    }
}

/// Rounds down. If the result doesn't fit, this gives the lowest number, as x86
/// processors do. So nothing is found in the grid for a box that reaches more than
/// 2^31 cells far (bug 21 in `KNOWN_BUGS.md`).
fn whole(value: f32) -> i32 {
    const LIMIT: f32 = 2_147_483_648.0;
    if (-LIMIT..LIMIT).contains(&value) {
        // Faster than `floor`, which is a function call on older processors.
        let towards_zero = value as i32;
        towards_zero - i32::from(towards_zero as f32 > value)
    } else {
        i32::MIN
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounding_is_down() {
        let values = [
            -2.5,
            -2.0,
            -0.1,
            -0.0,
            0.9,
            1.0,
            -2_147_483_648.0,
            2_147_483_648.0,
        ];
        assert_eq!(values.map(whole), [-3, -2, -1, 0, 0, 1, i32::MIN, i32::MIN]);
    }

    #[test]
    fn small_worlds_get_the_smallest_cells() {
        let grid = Grid::new([-100.0; 3], [100.0; 3], 128.0);
        assert_eq!(grid.size, [16384.0; 3]);
        assert_eq!((grid.mins, grid.maxs), ([-8192.0; 3], [8192.0; 3]));
        let cells = grid.search(&[0.0; 3], &[127.0, 128.0, 0.0]);
        assert_eq!(
            (cells.columns.clone(), cells.rows.clone()),
            (64..65, 64..66)
        );
        assert_eq!(cells.iter().collect::<Vec<_>>(), [64 * 129, 65 * 128 + 64]);
    }

    #[test]
    fn objects_have_to_fit() {
        let grid = Grid::new([0.0; 3], [16384.0; 3], 128.0);
        assert!(grid.place(&[0.0; 3], &[511.0; 3], 16).is_some());
        assert!(grid.place(&[0.0; 3], &[512.0; 3], 16).is_none());
        assert!(grid.place(&[-1.0; 3], &[1.0; 3], 16).is_none());
        assert!(grid.place(&[16383.0; 3], &[16384.0; 3], 16).is_none());
        assert!(grid.place(&[0.0; 3], &[1e30, 1.0, 1.0], 16).is_none());
        assert!(grid.place(&[0.0; 3], &[1.0, f32::NAN, 1.0], 16).is_none());
    }

    #[test]
    fn searches_stay_inside() {
        let grid = Grid::new([0.0; 3], [16384.0; 3], 128.0);
        assert_eq!(
            grid.search(&[-1e9; 3], &[1e9; 3]).iter().count(),
            SIDE * SIDE
        );
        assert_eq!(grid.search(&[-1e30; 3], &[1e30; 3]).iter().count(), 0);
        assert_eq!(
            grid.search(&[f32::NAN; 3], &[f32::NAN; 3]).iter().count(),
            0
        );
        assert_eq!(grid.search(&[9.0; 3], &[-900.0; 3]).iter().count(), 0);
    }
}
