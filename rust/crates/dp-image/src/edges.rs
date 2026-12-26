//! Colors for invisible pixels, which show at the edges of what is visible when an image is drawn
//! larger or smaller.

use crate::pixels::Pixel;

/// The pixel needs a color.
const NEEDED: u8 = 1;
/// The pixel next to it has one.
const LEFT: u8 = 2;
const RIGHT: u8 = 4;
const UP: u8 = 8;
const DOWN: u8 = 16;
/// The pixel has just got a color.
const FIXED: u8 = 32;

/// The places of an image, which continues with its other side.
#[derive(Clone, Copy)]
struct Places {
    width: usize,
    height: usize,
}

impl Places {
    /// The places next to one, and what they are for it.
    fn around(self, [x, y]: [usize; 2]) -> [(usize, u8); 4] {
        let Self { width, height } = self;
        let left = if x == 0 { width - 1 } else { x - 1 };
        let right = if x + 1 == width { 0 } else { x + 1 };
        let up = if y == 0 { height - 1 } else { y - 1 };
        let down = if y + 1 == height { 0 } else { y + 1 };
        [
            (up * width + x, UP),
            (down * width + x, DOWN),
            (y * width + left, LEFT),
            (y * width + right, RIGHT),
        ]
    }

    /// Tells the places next to one that it has a color.
    fn spread(self, flags: &mut [u8], place: [usize; 2]) {
        for (next, direction) in self.around(place) {
            flags[next] |= match direction {
                UP => DOWN,
                DOWN => UP,
                LEFT => RIGHT,
                _ => LEFT,
            };
        }
    }
}

/// The average of some colors. The more visible a pixel is, the more it counts.
fn average(pixels: impl Iterator<Item = Pixel> + Clone) -> Option<[u8; 3]> {
    let sum = |weight: &dyn Fn(u32) -> u32| {
        let (mut sums, mut weights) = ([0; 3], 0);
        for [blue, green, red, alpha] in pixels.clone() {
            let weight = weight(alpha.into());
            for (sum, part) in sums.iter_mut().zip([blue, green, red]) {
                *sum += u32::from(part) * weight;
            }
            weights += weight;
        }
        (weights != 0).then(|| sums.map(|sum| ((sum + weights / 2) / weights) as u8))
    };
    sum(&|alpha| alpha).or_else(|| sum(&|_| 1))
}

/// Gives all invisible pixels the color of what is next to them, from the edges to the middle.
/// Returns how many changes there were.
pub fn fix(image: &mut [Pixel], width: usize) -> usize {
    let width = width.max(1);
    let height = image.len() / width;
    let places = Places { width, height };
    let mut flags = vec![0; image.len()];
    let mut left = 0;
    for (y, row) in image.chunks_exact(width).enumerate() {
        for (x, pixel) in row.iter().enumerate() {
            if pixel[3] == 0 {
                flags[y * width + x] |= NEEDED;
                left += 1;
            } else {
                places.spread(&mut flags, [x, y]);
            }
        }
    }
    if left == image.len() {
        return 0;
    }
    let mut changed = 0;
    while left > 0 {
        for (y, row) in flags.chunks_exact_mut(width).enumerate() {
            for (x, flags) in row.iter_mut().enumerate() {
                if *flags & NEEDED == 0 {
                    continue;
                }
                let around = places.around([x, y]).into_iter();
                let around = around.filter(|&(_, direction)| *flags & direction != 0);
                let Some(color) = average(around.map(|(next, _)| image[next])) else {
                    continue;
                };
                let pixel = &mut image[y * width + x];
                changed += usize::from(pixel[..3] != color);
                pixel[..3].copy_from_slice(&color);
                *flags |= FIXED;
            }
        }
        for y in 0..height {
            for x in 0..width {
                let known = &mut flags[y * width + x];
                if *known & FIXED != 0 {
                    *known &= !(NEEDED | FIXED);
                    places.spread(&mut flags, [x, y]);
                    left -= 1;
                }
            }
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_spread_from_visible_pixels() {
        let mut image = [[9, 9, 9, 0]; 6];
        image[0] = [10, 20, 30, 255];
        assert_eq!(fix(&mut image, 6), 5);
        assert_eq!(image[3], [10, 20, 30, 0]);
        assert_eq!(fix(&mut image, 6), 0);
        // More visible ones count more.
        let mut image = [[100, 0, 0, 30], [0; 4], [0, 100, 0, 10]];
        assert_eq!(fix(&mut image, 3), 1);
        assert_eq!(image[1], [75, 25, 0, 0]);
        let mut invisible = [[1, 2, 3, 0]; 4];
        assert_eq!(fix(&mut invisible, 2), 0);
        assert_eq!(fix(&mut [], 0), 0);
    }
}
