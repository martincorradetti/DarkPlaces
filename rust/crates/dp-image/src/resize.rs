//! Other sizes of images.

use core::cell::Cell;

use crate::pixels::Pixel;

/// For each part of a row: `a`, `b`, or something between them. A weight of 65,536 would be `b`.
#[inline(always)]
fn mix(a: &[Pixel], b: &[Pixel], weights: impl Iterator<Item = u16>, out: &mut [Pixel]) {
    let parts = a.as_flattened().iter().zip(b.as_flattened()).zip(weights);
    for (out, ((&a, &b), weight)) in out.as_flattened_mut().iter_mut().zip(parts) {
        let [a, b] = [a, b].map(i16::from);
        // The same as `((b - a) * weight) >> 16`, but with signed 16-bit numbers, which processors
        // can multiply many at a time. A weight from 32,768 on is negative then, so 65,536 is
        // missing.
        let signed = weight as i16;
        let missing = (b - a) & (signed >> 15);
        let product = ((i32::from(b - a) * i32::from(signed)) >> 16) as i16;
        *out = (product + missing + a) as u8;
    }
}

/// How far to go in the old size for each pixel of the new one. 65,536 is a whole pixel.
fn step(old: usize, new: usize) -> i32 {
    (old as f32 * 65536.0 / new as f32) as i32
}

/// The pixel at a place, and how much of the next one there is.
fn split(place: i32) -> (usize, u16) {
    ((place >> 16) as usize, place as u16)
}

/// What rows need to get another width.
struct Stretch {
    /// For each new pixel, the old ones that it is between.
    places: Vec<[usize; 2]>,
    /// How much of the second one there is, for each part.
    weights: Vec<u16>,
    /// These old pixels, for the current row.
    pixels: [Vec<Pixel>; 2],
}

impl Stretch {
    /// The sizes must not be 0.
    fn new(old: usize, new: usize) -> Self {
        let step = step(old, new);
        let (places, weights): (Vec<_>, Vec<_>) = (0..new)
            .map(|i| {
                let (x, weight) = split(step.wrapping_mul(i as i32));
                // The last one has no next one to mix it with.
                (
                    [x, x.saturating_add(1)].map(|x| x.min(old - 1)),
                    [weight; 4],
                )
            })
            .unzip();
        Self {
            places,
            weights: weights.into_flattened(),
            pixels: [vec![[0; 4]; new], vec![[0; 4]; new]],
        }
    }

    fn row(&mut self, input: &[Pixel], out: &mut [Pixel]) {
        let [a, b] = &mut self.pixels;
        for (&[x, next], (a, b)) in self.places.iter().zip(a.iter_mut().zip(b.iter_mut())) {
            (*a, *b) = (input[x], input[next]);
        }
        mix(a, b, self.weights.iter().copied(), out);
    }
}

/// Resizes an image, with colors between those of the old pixels. The sizes are the width and the
/// height, and not 0. If the image gets higher, only the first of the rows that look like the last
/// old one is written.
pub fn smooth(input: &[Pixel], [width, height]: [usize; 2], out: &mut [Pixel], new: [usize; 2]) {
    let [new_width, new_height] = new;
    let row = |y: usize| input.get(y.checked_mul(width)?..)?.get(..width);
    let step = step(height, new_height);
    let mut stretch = Stretch::new(width, new_width);
    // The row at this place and the next one, both already with the new width.
    let mut rows = [vec![[0; 4]; new_width], vec![[0; 4]; new_width]];
    let mut in_rows = None;
    let mut place = 0_i32;
    for out in out.chunks_exact_mut(new_width).take(new_height) {
        let (y, weight) = split(place);
        place = place.wrapping_add(step);
        let is_last = y + 1 >= height;
        if in_rows != Some(y) {
            if y > 0 && in_rows == Some(y - 1) {
                rows.swap(0, 1);
            } else if let Some(row) = row(y) {
                stretch.row(row, &mut rows[0]);
            }
            if let Some(row) = row(y + 1).filter(|_| !is_last) {
                stretch.row(row, &mut rows[1]);
            }
            in_rows = Some(y);
        }
        if is_last {
            out.copy_from_slice(&rows[0]);
            // The rest stays as it was before, as in C, see `KNOWN_BUGS.md`.
            return;
        }
        mix(&rows[0], &rows[1], core::iter::repeat(weight), out);
    }
}

/// Resizes an image, with only colors that were there before. The sizes are the width and the
/// height, and not 0.
pub fn sharp(input: &[Pixel], [width, height]: [usize; 2], out: &mut [Pixel], new: [usize; 2]) {
    let [new_width, new_height] = new;
    let step = width * 0x10000 / new_width;
    for (y, out) in out.chunks_exact_mut(new_width).take(new_height).enumerate() {
        let row = &input[y * height / new_height * width..][..width];
        let mut place = step / 2;
        for out in out {
            *out = row[place >> 16];
            place += step;
        }
    }
}

/// Which of its sizes to halve.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Half {
    /// Only the width.
    Width,
    /// Only the height.
    Height,
    /// The width and the height.
    Both,
}

/// The average of two or four colors, rounded down.
fn average<const N: usize>(pixels: [Pixel; N]) -> Pixel {
    const { assert!(N == 2 || N == 4) };
    // Two parts at a time, with enough space between them for the sum.
    let half = |shift: u32| {
        let parts = pixels.map(|pixel| (u32::from_ne_bytes(pixel) >> shift) & 0x00ff_00ff);
        (parts.iter().sum::<u32>() >> N.ilog2()) & 0x00ff_00ff
    };
    (half(0) | half(8) << 8).to_ne_bytes()
}

/// Makes an image smaller. Each new pixel is the average of two or four old ones. If a size is odd,
/// its last pixels don't count. Both images can start at the same place.
pub fn halve(input: &[Cell<Pixel>], width: usize, out: &[Cell<Pixel>], half: Half) {
    if width == 0 || (width == 1 && half != Half::Height) {
        return;
    }
    let pairs = |row: usize| {
        let row = &input[row * width..][..width];
        row.chunks_exact(2)
            .map(|pair| [pair[0].get(), pair[1].get()])
    };
    let height = input.len() / width;
    match half {
        Half::Width => {
            for (y, out) in out.chunks_exact(width / 2).take(height).enumerate() {
                for (out, pair) in out.iter().zip(pairs(y)) {
                    out.set(average(pair));
                }
            }
        }
        Half::Height => {
            for (rows, out) in input.chunks_exact(2 * width).zip(out.chunks_exact(width)) {
                let (above, below) = rows.split_at(width);
                for (out, (above, below)) in out.iter().zip(above.iter().zip(below)) {
                    out.set(average([above.get(), below.get()]));
                }
            }
        }
        Half::Both => {
            for (y, out) in out.chunks_exact(width / 2).take(height / 2).enumerate() {
                let below = pairs(2 * y + 1);
                for (out, ([a, b], [c, d])) in out.iter().zip(pairs(2 * y).zip(below)) {
                    out.set(average([a, b, c, d]));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gray<const N: usize>(values: [u8; N]) -> [Pixel; N] {
        values.map(|value| [value; 4])
    }

    #[test]
    fn colors_are_mixed_or_kept() {
        let input = gray([0, 100, 200, 40]);
        let mut out = gray([9; 16]);
        smooth(&input, [2, 2], &mut out, [4, 4]);
        assert_eq!(out[..4], gray([0, 50, 100, 100]));
        assert_eq!(out[4..8], gray([100, 85, 70, 70]));
        assert_eq!(out[8..12], gray([200, 120, 40, 40]));
        assert_eq!(out[12..], gray([9; 4]));
        sharp(&input, [2, 2], &mut out, [4, 4]);
        assert_eq!(out[..8], gray([0, 0, 100, 100, 0, 0, 100, 100]));
        let mut out = gray([9; 6]);
        smooth(&input[..2], [2, 1], &mut out, [2, 3]);
        assert_eq!(out, gray([0, 100, 9, 9, 9, 9]));
    }

    #[test]
    fn all_weights_are_right() {
        for weight in (0..=u16::MAX).step_by(1021).chain([32767, 32768, u16::MAX]) {
            for a in 0..=255 {
                for b in 0..=255 {
                    let [x, y] = [a, b].map(i32::from);
                    let expected = (((y - x) * i32::from(weight)) >> 16) + x;
                    let mut out = [[0; 4]];
                    mix(
                        &[[a, 9, b, a]],
                        &[[b, 9, a, b]],
                        core::iter::repeat(weight),
                        &mut out,
                    );
                    assert_eq!(out[0].map(i32::from)[..2], [expected, 9]);
                    assert_eq!(out[0][0], out[0][3]);
                }
            }
        }
    }

    #[test]
    fn odd_sizes_lose_their_last_pixels() {
        let half = |half, width: usize| {
            let mut image = gray([10, 20, 30, 41, 50, 60, 70, 80, 90]);
            let cells = Cell::from_mut(&mut image[..]).as_slice_of_cells();
            halve(cells, width, cells, half);
            image.map(|pixel| pixel[0])
        };
        assert_eq!(half(Half::Both, 3)[..2], [30, 20]);
        assert_eq!(half(Half::Width, 3)[..4], [15, 45, 75, 41]);
        assert_eq!(half(Half::Height, 3)[..4], [25, 35, 45, 41]);
        assert_eq!(half(Half::Width, 1)[0], 10);
    }
}
