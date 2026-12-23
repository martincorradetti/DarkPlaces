//! Random patterns: square images of fractal noise, and noise that varies
//! smoothly over space and time.
//!
//! Random numbers come from the caller, because the engine shares one sequence
//! between all of its code.

/// Why no noise was made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The width of the image isn't a power of two.
    Size,
    /// The width of the coarsest squares isn't a power of two.
    Grid,
}

/// A cell of an image while its noise is being made.
trait Cell: Copy + Default + Into<u32> {
    /// Keeps the bits that fit.
    fn truncate(value: u32) -> Self;
}

impl Cell for u8 {
    fn truncate(value: u32) -> Self {
        value as u8
    }
}

impl Cell for u32 {
    fn truncate(value: u32) -> Self {
        value
    }
}

/// Checks the arguments. Returns the width of the coarsest squares, which are at
/// most as large as the image.
fn check(size: usize, grid: usize) -> Result<usize, Error> {
    if !size.is_power_of_two() {
        return Err(Error::Size);
    }
    if !grid.is_power_of_two() {
        return Err(Error::Grid);
    }
    Ok(grid.min(size))
}

/// Fills an image that is `size` cells wide and wraps around at the edges.
/// Starts with random values in the corners of squares that are `grid` wide,
/// then halves the squares again and again. Each time it interpolates the new
/// corners, and adds random values half as large as before.
fn subdivide<T: Cell>(
    cells: &mut [T],
    size: usize,
    grid: usize,
    mut amplitude: u32,
    mut random: impl FnMut() -> u32,
) {
    let cells = &mut cells[..size * size];
    cells.fill(T::default());
    let wrap = size - 1;
    let mut step = grid;
    while step > 0 {
        amplitude >>= 1;
        for row in cells.chunks_exact_mut(size).step_by(step) {
            for cell in row.iter_mut().step_by(step) {
                *cell = T::truncate((*cell).into() + (random() & amplitude));
            }
        }

        let half = step / 2;
        if half > 0 {
            let average = |cells: &[T], at: [usize; 4]| {
                let [a, b, c, d] = at.map(|i| cells[i].into());
                T::truncate((a + b + c + d) >> 2)
            };
            // The centre of each square, from its corners.
            for y in (0..size).step_by(step) {
                let (top, middle, bottom) =
                    (y * size, (y + half) * size, ((y + step) & wrap) * size);
                for x in (0..size).step_by(step) {
                    let right = (x + step) & wrap;
                    cells[middle + x + half] =
                        average(cells, [top + x, top + right, bottom + x, bottom + right]);
                }
            }
            // The middle of its top and left edges, from the ends of the edge and
            // the centres on both sides.
            for y in (0..size).step_by(step) {
                let (top, middle, bottom) =
                    (y * size, (y + half) * size, ((y + step) & wrap) * size);
                let above = (y.wrapping_sub(half) & wrap) * size;
                for x in (0..size).step_by(step) {
                    let (centre, right) = (x + half, (x + step) & wrap);
                    let left = x.wrapping_sub(half) & wrap;
                    cells[top + centre] = average(
                        cells,
                        [top + x, top + right, above + centre, middle + centre],
                    );
                    cells[middle + x] =
                        average(cells, [top + x, bottom + x, middle + left, middle + centre]);
                }
            }
        }
        step = half;
    }
}

/// Fills an image that is `size` pixels wide with noise, scaled so that the
/// brightest pixel is 255. The largest features are `grid` pixels wide.
///
/// # Panics
///
/// If `pixels` has fewer than `size * size` elements.
pub fn fractal(
    pixels: &mut [u8],
    size: usize,
    grid: usize,
    random: impl FnMut() -> u32,
) -> Result<(), Error> {
    let grid = check(size, grid)?;
    let pixels = &mut pixels[..size * size];
    let mut cells = vec![0_u32; pixels.len()];
    subdivide(&mut cells, size, grid, 0xffff, random);
    let range = cells.iter().max().map_or(1, |max| max + 1);
    for (pixel, cell) in pixels.iter_mut().zip(cells) {
        *pixel = (cell * 256 / range) as u8;
    }
    Ok(())
}

/// Like [`fractal`], but coarser: it calculates with 8 bits and doesn't scale
/// the result. In return it needs no other memory.
///
/// # Panics
///
/// If `pixels` has fewer than `size * size` elements.
pub fn fractal_quick(
    pixels: &mut [u8],
    size: usize,
    grid: usize,
    random: impl FnMut() -> u32,
) -> Result<(), Error> {
    let grid = check(size, grid)?;
    subdivide(pixels, size, grid, 0xff, random);
    Ok(())
}

/// Noise in four dimensions: random values at whole coordinates, interpolated in
/// between. It repeats every 256 units.
pub struct Lattice {
    values: [f32; 256],
    /// Scrambles the coordinates, differently for each dimension.
    order: [u8; 256],
}

impl Lattice {
    /// Draws the values from a source of random numbers from 0 to `max`.
    pub fn new(mut random: impl FnMut() -> u32, max: u32) -> Self {
        let max = f64::from(max);
        Self {
            values: std::array::from_fn(|_| (f64::from(random()) / max * 2.0 - 1.0) as f32),
            order: std::array::from_fn(|_| (f64::from(random()) * 256.0 / (max + 1.0)) as u8),
        }
    }

    /// The noise at a point, between -1 and 1.
    pub fn at(&self, point: [f32; 4]) -> f32 {
        let [x, y, z, w] = point.map(Position::new);
        let hash = |value: u8| self.order[usize::from(value)];
        let value = |value: u8| self.values[usize::from(value)];
        let line = |row: u8| x.mix(|x| value(row ^ x));
        let plane = |layer: u8| y.mix(|y| line(hash(layer ^ y)));
        let space = |volume: u8| z.mix(|z| plane(hash(volume ^ z)));
        w.mix(|w| space(hash(w)))
    }
}

/// Where a coordinate is between two whole numbers.
#[derive(Clone, Copy)]
struct Position {
    /// The number below, modulo 256.
    below: u8,
    /// The distance from it.
    fraction: f32,
}

impl Position {
    fn new(coordinate: f32) -> Self {
        let coordinate = f64::from(coordinate);
        let below = coordinate.floor();
        Self {
            below: below as i64 as u8,
            fraction: (coordinate - below) as f32,
        }
    }

    /// Interpolates between the values at the whole numbers on either side.
    fn mix(self, value: impl Fn(u8) -> f32) -> f32 {
        (1.0 - self.fraction) * value(self.below)
            + self.fraction * value(self.below.wrapping_add(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counter() -> impl FnMut() -> u32 {
        let mut state = 1_u32;
        move || {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            state >> 16
        }
    }

    #[test]
    fn noise_is_scaled() {
        let mut pixels = [0; 64 * 64];
        fractal(&mut pixels, 64, 16, counter()).unwrap();
        assert_eq!(pixels.iter().max(), Some(&255));
        assert!(*pixels.iter().min().unwrap() < 64);
    }

    #[test]
    fn sizes_must_be_powers_of_two() {
        let mut pixels = [7; 64];
        for (size, grid, error) in [
            (0, 1, Error::Size),
            (6, 3, Error::Size),
            (8, 3, Error::Grid),
            (8, 0, Error::Grid),
        ] {
            assert_eq!(fractal(&mut pixels, size, grid, || 0), Err(error));
            assert_eq!(fractal_quick(&mut pixels, size, grid, || 0), Err(error));
        }
        assert_eq!(pixels, [7; 64]);
    }

    #[test]
    fn the_lattice_repeats_and_has_its_values_at_whole_numbers() {
        let lattice = Lattice::new(counter(), 0xffff);
        let value = lattice.at([3.0, -7.0, 0.0, 255.0]);
        assert!(lattice.values.contains(&value));
        assert_eq!(value, lattice.at([259.0, 249.0, -256.0, -1.0]));
    }
}
