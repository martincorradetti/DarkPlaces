//! Changes of the colors of an image, and of the order of its pixels.

use core::cell::Cell;
use std::sync::LazyLock;

use dp_math::vector;

/// Blue, green, red and opacity.
pub type Pixel = [u8; 4];

/// Where a part of a new pixel comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// This part of the pixel.
    Part(usize),
    /// It is always this.
    Value(u8),
}

/// How an image is turned.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Turn {
    /// Left and right are swapped.
    pub flip_x: bool,
    /// Up and down are swapped.
    pub flip_y: bool,
    /// Rows become columns, after the others.
    pub flip_diagonal: bool,
}

/// Does something with each item, from the first to the last one or the other way around.
fn each<T>(items: impl DoubleEndedIterator<Item = T>, backwards: bool, act: impl FnMut(T)) {
    if backwards {
        items.rev().for_each(act);
    } else {
        items.for_each(act);
    }
}

/// Goes through the pixels of an image in the order that they have after turning it. The image and
/// `parts` must not be empty.
fn walk(input: &[u8], width: usize, parts: usize, turn: Turn, mut put: impl FnMut(&[u8])) {
    let rows = input.chunks_exact(width * parts);
    if turn.flip_diagonal {
        each(0..width, turn.flip_x, |x| {
            each(rows.clone(), turn.flip_y, |row| {
                put(&row[x * parts..][..parts])
            });
        });
    } else {
        each(rows, turn.flip_y, |row| {
            each(row.chunks_exact(parts), turn.flip_x, &mut put);
        });
    }
}

/// What each part of a new pixel with `N` parts is, for whole pixels at a time.
#[derive(Clone, Copy)]
struct Rearrangement<const N: usize> {
    /// How many bits a part is away from the lowest ones, and which of them count.
    parts: [(u32, u32); N],
    /// The parts that are always the same.
    constant: u32,
}

impl<const N: usize> Rearrangement<N> {
    fn new(sources: &[Source; N]) -> Self {
        const { assert!(N <= 4) };
        let mut new = Self {
            parts: [(0, 0); N],
            constant: 0,
        };
        for (i, source) in sources.iter().enumerate() {
            match *source {
                Source::Part(part) => {
                    assert!(part < 4);
                    new.parts[i] = (8 * part as u32, 0xff);
                }
                Source::Value(value) => new.constant |= u32::from(value) << (8 * i),
            }
        }
        new
    }

    #[inline(always)]
    fn pixel(self, pixel: &[u8]) -> [u8; N] {
        let pixel = pixel
            .first_chunk()
            .map_or(0, |pixel| u32::from_le_bytes(*pixel));
        let mut new = self.constant;
        for (i, (shift, mask)) in self.parts.into_iter().enumerate() {
            new |= ((pixel >> shift) & mask) << (8 * i);
        }
        let new = new.to_le_bytes();
        core::array::from_fn(|i| new[i])
    }

    /// Fills `out` with pixels.
    #[inline(always)]
    fn fill<'a>(self, out: &mut [u8], pixels: impl Iterator<Item = &'a [u8]>) {
        for (out, pixel) in out.chunks_exact_mut(N).zip(pixels) {
            out.copy_from_slice(&self.pixel(pixel));
        }
    }

    /// The usual case of [`rearrange`]: pixels with four parts.
    fn image(self, out: &mut [u8], input: &[u8], width: usize, turn: Turn) {
        let rows = input.chunks_exact(4 * width);
        if turn.flip_diagonal {
            let columns = out.chunks_exact_mut((N * rows.len()).max(1));
            for (i, out) in columns.take(width).enumerate() {
                let x = if turn.flip_x { width - 1 - i } else { i };
                let pixels = rows.clone().map(|row| &row[4 * x..]);
                if turn.flip_y {
                    self.fill(out, pixels.rev());
                } else {
                    self.fill(out, pixels);
                }
            }
            return;
        }
        let height = rows.len();
        for (i, out) in out.chunks_exact_mut(N * width).take(height).enumerate() {
            let y = if turn.flip_y { height - 1 - i } else { i };
            let pixels = input[4 * width * y..][..4 * width].chunks_exact(4);
            if turn.flip_x {
                self.fill(out, pixels.rev());
            } else {
                self.fill(out, pixels);
            }
        }
    }
}

/// Copies and turns an image with so many pixels in a row and `parts` bytes for each of them. The
/// new pixels have one byte for each source.
pub fn rearrange(
    out: &mut [u8],
    input: &[u8],
    width: usize,
    turn: Turn,
    parts: usize,
    sources: &[Source],
) {
    if width == 0 || parts == 0 || sources.is_empty() {
        return;
    }
    if parts == 4 {
        if let Ok(sources) = sources.try_into() {
            return Rearrangement::<4>::new(sources).image(out, input, width, turn);
        }
        if let Ok(sources) = sources.try_into() {
            return Rearrangement::<3>::new(sources).image(out, input, width, turn);
        }
    }
    let mut out = out.chunks_exact_mut(sources.len());
    walk(input, width, parts, turn, |pixel| {
        for (out, &source) in out.next().into_iter().flatten().zip(sources) {
            *out = match source {
                Source::Part(part) => pixel[part],
                Source::Value(value) => value,
            };
        }
    });
}

/// Replaces the red, green and blue of each pixel with what its table says. Both images can be the
/// same.
pub fn remap(input: &[Cell<[u8; 3]>], out: &[Cell<[u8; 3]>], [red, green, blue]: [&[u8; 256]; 3]) {
    for (input, out) in input.iter().zip(out) {
        let [r, g, b] = input.get().map(usize::from);
        out.set([red[r], green[g], blue[b]]);
    }
}

/// The amount of light, from 0 to 1, for a value as in image files.
fn linear(value: f32) -> f32 {
    if value <= 0.04045 {
        value * (1.0 / 12.92)
    } else {
        f64::from((value + 0.055) * (1.0 / 1.055)).powf(f64::from(2.4_f32)) as f32
    }
}

/// The value as in image files for an amount of light.
fn srgb(light: f32) -> f32 {
    if light < 0.003_130_8 {
        light * 12.92
    } else {
        1.055 * f64::from(light).powf(f64::from(1.0_f32 / 2.4)) as f32 - 0.055
    }
}

/// How bright the bytes in an image are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Brightness {
    /// They are evenly spaced.
    Even,
    /// They are as in image files, and become amounts of light.
    ToLinear,
    /// They are amounts of light in a lightmap, and become as in image files.
    LightmapToSrgb,
}

impl Brightness {
    fn of(self, byte: f32) -> f32 {
        match self {
            Self::Even => byte * (1.0 / 255.0),
            Self::ToLinear => linear(byte * (1.0 / 255.0)),
            // Lightmaps can be twice as bright as anything else.
            Self::LightmapToSrgb => srgb(byte * (2.0 / 255.0)) * 0.5,
        }
    }

    /// The value of each byte, usually from 0 to 1.
    pub fn values(self) -> [f32; 256] {
        core::array::from_fn(|i| self.of(i as f32))
    }

    /// The same as bytes.
    pub fn bytes(self) -> [u8; 256] {
        table(|i| self.of(i))
    }
}

/// What each byte becomes.
type Table = LazyLock<[u8; 256]>;

fn table(value: impl Fn(f32) -> f32) -> [u8; 256] {
    core::array::from_fn(|i| (value(i as f32).clamp(0.0, 1.0) * 255.0 + 0.5).floor() as u8)
}

static TO_LINEAR: Table = LazyLock::new(|| Brightness::ToLinear.bytes());
static LIGHTMAP_TO_SRGB: Table = LazyLock::new(|| Brightness::LightmapToSrgb.bytes());

fn change(input: &[Cell<Pixel>], out: &[Cell<Pixel>], table: &[u8; 256]) {
    for (input, out) in input.iter().zip(out) {
        let [blue, green, red, alpha] = input.get();
        let [blue, green, red] = [blue, green, red].map(|part| table[usize::from(part)]);
        out.set([blue, green, red, alpha]);
    }
}

/// Converts colors as in image files to amounts of light. Both images can be the same.
pub fn make_linear(input: &[Cell<Pixel>], out: &[Cell<Pixel>]) {
    change(input, out, &TO_LINEAR);
}

/// Converts the amounts of light in a lightmap to colors as in image files. Both images can be the
/// same.
pub fn lightmap_to_srgb(input: &[Cell<Pixel>], out: &[Cell<Pixel>]) {
    change(input, out, &LIGHTMAP_TO_SRGB);
}

/// Makes an image with the direction of the surface at each pixel, if brighter pixels are higher.
/// The image is like a tile: it continues with its other side.
pub fn directions(input: &[Pixel], out: &mut [Pixel], width: usize, scale: f32) {
    if width == 0 {
        return;
    }
    let height = input.len() / width;
    let up = (255.0 * 6.0) / scale;
    let row = |y: usize| &input[y * width..][..width];
    let sum = |&[blue, green, red, _]: &Pixel| i32::from(blue) + i32::from(green) + i32::from(red);
    for (y, out) in out.chunks_exact_mut(width).take(height).enumerate() {
        let above = row(if y == 0 { height - 1 } else { y - 1 }).iter().map(sum);
        let below = row(if y + 1 == height { 0 } else { y + 1 }).iter().map(sum);
        let middle = row(y);
        let next = middle[1..].iter().chain(&middle[..1]).map(sum);
        let (mut left, mut center) = (sum(&middle[width - 1]), sum(&middle[0]));
        for (((out, above), below), right) in out.iter_mut().zip(above).zip(below).zip(next) {
            let slopes = [left - right, below - above];
            let normal = vector::normalize_once([slopes[0] as f32, slopes[1] as f32, up]);
            let [red, green, blue] = normal.map(|n| (128.0 + n * 127.0) as i32 as u8);
            *out = [blue, green, red, (center / 3) as u8];
            (left, center) = (center, right);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn images_are_turned() {
        let input: [u8; 6] = [1, 2, 3, 4, 5, 6];
        let turned = |flip_x, flip_y, flip_diagonal| {
            let turn = Turn {
                flip_x,
                flip_y,
                flip_diagonal,
            };
            let mut out = [0; 6];
            rearrange(&mut out, &input, 3, turn, 1, &[Source::Part(0)]);
            out
        };
        assert_eq!(turned(false, false, false), input);
        assert_eq!(turned(true, false, false), [3, 2, 1, 6, 5, 4]);
        assert_eq!(turned(false, true, false), [4, 5, 6, 1, 2, 3]);
        assert_eq!(turned(false, false, true), [1, 4, 2, 5, 3, 6]);
        assert_eq!(turned(true, true, true), [6, 3, 5, 2, 4, 1]);
        let mut out = [0; 6];
        let sources = [Source::Part(1), Source::Value(9), Source::Part(0)];
        rearrange(&mut out, &input[..4], 2, Turn::default(), 2, &sources);
        assert_eq!(out, [2, 9, 1, 4, 9, 3]);
    }

    #[test]
    fn brightness_keeps_its_ends() {
        assert_eq!([TO_LINEAR[0], TO_LINEAR[128], TO_LINEAR[255]], [0, 55, 255]);
        assert_eq!([LIGHTMAP_TO_SRGB[0], LIGHTMAP_TO_SRGB[255]], [0, 173]);
        let mut image = [[128, 255, 0, 128]];
        let cells = Cell::from_mut(&mut image[..]).as_slice_of_cells();
        make_linear(cells, cells);
        assert_eq!(image, [[55, 255, 0, 128]]);
    }

    #[test]
    fn flat_images_point_up() {
        let mut out = [[0; 4]; 6];
        directions(&[[30, 60, 90, 0]; 6], &mut out, 3, 4.0);
        assert_eq!(out, [[255, 128, 128, 60]; 6]);
    }
}
