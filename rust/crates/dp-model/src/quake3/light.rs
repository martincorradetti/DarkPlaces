//! The light in a map: textures for its surfaces, and a grid of samples for everything else.

use dp_math::matrix::Matrix;
use dp_math::vector::Vec3;

/// Where a lightmap is in its texture.
#[derive(Clone, Copy, Debug)]
pub struct Scale {
    start: [f32; 2],
    size: [f32; 2],
}

impl Scale {
    /// Finds lightmap `index` in a texture for `columns` by `rows` of them.
    pub fn new(index: i32, [columns, rows]: [i32; 2]) -> Self {
        // A texture has at least one.
        let [columns, rows] = [columns.max(1), rows.max(1)];
        let index = index & (columns.wrapping_mul(rows) - 1);
        let size = [1.0 / columns as f32, 1.0 / rows as f32];
        Self {
            start: [
                (index % columns) as f32 * size[0],
                (index / columns) as f32 * size[1],
            ],
            size,
        }
    }

    /// Converts a place in the lightmap to one in the texture.
    pub fn apply(&self, [x, y]: [f32; 2]) -> [f32; 2] {
        [
            x * self.size[0] + self.start[0],
            y * self.size[1] + self.start[1],
        ]
    }
}

/// How square lightmaps are put together to larger textures.
///
/// If there are also directions of the light ("deluxe" maps), every second lightmap has those. They
/// get textures of their own.
#[derive(Clone, Copy, Debug)]
pub struct Lightmaps {
    /// How many there are in the file.
    pub count: usize,
    /// How wide and high each one is.
    pub size: usize,
    /// Whether every second one has directions.
    pub is_deluxe: bool,
    /// How wide and high the textures are.
    pub texture_size: [usize; 2],
    /// The binary logarithms of the number of columns and rows.
    pub powers: [u32; 2],
}

/// Where a lightmap goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tile {
    /// The number of the texture.
    pub texture: usize,
    /// Whether it has directions.
    pub is_direction: bool,
    /// The first pixel in the texture.
    pub corner: [usize; 2],
    /// Whether the texture is complete after this one.
    pub is_last: bool,
}

impl Lightmaps {
    /// Finds out whether every second lightmap has directions, if the map doesn't say so. `used` has
    /// the numbers of the lightmaps that surfaces have, and `is_black` tells whether the second
    /// lightmap is empty.
    pub fn detect_deluxe(
        count: usize,
        used: impl Iterator<Item = i32>,
        is_black: impl FnOnce() -> bool,
    ) -> bool {
        if count % 2 != 0 {
            return false;
        }
        let mut end = 0;
        for lightmap in used.filter_map(|i| usize::try_from(i).ok()) {
            end = end.max(lightmap + 1);
            if lightmap % 2 != 0 || lightmap + 1 >= count {
                // Even now, only the second lightmap could change something, and only to this.
                return false;
            }
        }
        // Compilers sometimes make an empty second one for no reason.
        !(end == 1 && count > 1 && is_black())
    }

    /// Finds a good size for the textures, which has at most `most` pixels on each side.
    pub fn new(count: usize, size: usize, is_deluxe: bool, merge: i32, most: i32) -> Self {
        let used = size * size * (count >> u32::from(is_deluxe));
        let goal = 128 << merge.clamp(0, 6);
        let most = usize::try_from(most).unwrap_or(0);
        let mut width = goal.min(most).max(size);
        while width > size && width * width / 4 >= used {
            width /= 2;
        }
        // Only if all of them fit in one texture.
        let height = if width * width / 2 >= used {
            width / 2
        } else {
            width
        };
        let power = |length: usize| {
            let mut power = 0;
            while size > 0 && length > size << power {
                power += 1;
            }
            power
        };
        Self {
            count,
            size,
            is_deluxe,
            texture_size: [width, height],
            powers: [power(width), power(height)],
        }
    }

    /// By how much a lightmap's number is shifted for the number of its texture.
    pub fn shift(&self) -> u32 {
        self.powers[0] + self.powers[1] + u32::from(self.is_deluxe)
    }

    /// How many lightmaps there are, where those with directions don't count.
    fn colored(&self) -> usize {
        self.count >> u32::from(self.is_deluxe)
    }

    /// How many textures there are.
    pub fn textures(&self) -> usize {
        self.colored()
            .div_ceil(1 << (self.powers[0] + self.powers[1]))
    }

    /// Where a lightmap goes.
    pub fn tile(&self, index: usize) -> Tile {
        let place = index >> u32::from(self.is_deluxe);
        let [columns, rows] = self.powers.map(|power| 1 << power);
        Tile {
            texture: index >> self.shift(),
            is_direction: self.is_deluxe && index % 2 != 0,
            corner: [
                (place & (columns - 1)) * self.size,
                (place >> self.powers[0] & (rows - 1)) * self.size,
            ],
            is_last: (place + 1) % (columns * rows) == 0 || place + 1 == self.colored(),
        }
    }

    /// Copies a lightmap to its texture. `N` is how many bytes a pixel has, and `order` where its
    /// blue, green and red are. What isn't there stays as it is.
    pub fn copy<const N: usize>(
        &self,
        tile: &Tile,
        pixels: &[u8],
        order: [usize; 3],
        texture: &mut [[u8; 4]],
    ) {
        let [x, y] = tile.corner;
        let width = self.texture_size[0];
        let lines = texture.chunks_exact_mut(width.max(1)).skip(y);
        for (line, pixels) in lines
            .zip(pixels.chunks_exact((self.size * N).max(1)))
            .take(self.size)
        {
            let line = line.get_mut(x..).unwrap_or_default();
            for (out, pixel) in line.iter_mut().zip(pixels.chunks_exact(N)) {
                let [blue, green, red] = order.map(|i| pixel[i]);
                *out = [blue, green, red, 255];
            }
        }
    }
}

/// The light at one place: the color from everywhere, the color from one direction, and the two
/// angles of that direction.
pub type LightSample = [u8; 8];

/// The grid of samples.
#[derive(Clone, Copy, Debug)]
pub struct LightGrid {
    /// The distance between samples.
    pub cell: Vec3,
    /// How many there are for a unit.
    pub scale: Vec3,
    /// The lowest and the highest places, in cells.
    pub corners: [[i32; 3]; 2],
    /// How many samples there are along each axis.
    pub size: [i32; 3],
}

/// The grid as a texture with three layers: the color from everywhere, the color from the direction,
/// and the direction.
#[derive(Clone, Debug)]
pub struct LightTexture {
    /// Its size.
    pub size: [i32; 3],
    /// From a position to the place in the texture.
    pub place: Matrix,
    /// Its pixels.
    pub pixels: Vec<[u8; 4]>,
}

impl LightGrid {
    /// The grid for a map of this size.
    pub fn new(cell: Vec3, [mins, maxs]: [Vec3; 2]) -> Self {
        let scale = cell.map(|x| 1.0 / x);
        let mins = [0, 1, 2].map(|i| (mins[i] * scale[i]).ceil() as i32);
        let maxs = [0, 1, 2].map(|i| (maxs[i] * scale[i]).floor() as i32);
        Self {
            cell,
            scale,
            corners: [mins, maxs],
            size: [0, 1, 2].map(|i| maxs[i].wrapping_sub(mins[i]).wrapping_add(1)),
        }
    }

    /// How many samples it needs. `None` if it can't be.
    pub fn count(&self) -> Option<usize> {
        let sizes = self.size.map(|size| usize::try_from(size).ok());
        sizes
            .into_iter()
            .try_fold(1_usize, |all, size| all.checked_mul(size?))
    }

    /// From a position to the place in the grid.
    pub fn place(&self) -> Matrix {
        let offset =
            [0, 1, 2].map(|i| f64::from(self.corners[0][i].wrapping_neg() as f32 * self.cell[i]));
        Matrix::scaling(self.scale.map(f64::from)).concat(&Matrix::translation(offset))
    }

    /// Makes a texture of all samples. `sine` has the sines for 256 parts of a circle, and those for
    /// another quarter. `None` if it would be too large.
    pub fn texture(&self, samples: &[LightSample], sine: &[f32; 320]) -> Option<LightTexture> {
        let [width, height, depth] = self.size.map(|size| usize::try_from(size).unwrap_or(0));
        // The size in bytes has to fit in 32 bits.
        let slice = width.checked_mul(height)?;
        let pixels = slice.checked_mul(depth.checked_add(2)?)?.checked_mul(3)?;
        if pixels > i32::MAX as usize / 4 {
            return None;
        }
        // Each layer has an empty slice before and after it, so that they don't mix.
        let layer = slice * (depth + 2);
        let mut pixels = vec![[0; 4]; layer * 3];
        let (colors, directions) = pixels.split_at_mut(layer * 2);
        let (ambient, diffuse) = colors.split_at_mut(layer);
        // For directions, these are neutral.
        directions[..slice].fill([127, 127, 127, 255]);
        directions[layer - slice..].fill([127, 127, 127, 255]);
        for (i, sample) in (slice..layer - slice).zip(samples) {
            let [red, green, blue, red2, green2, blue2, pitch, yaw] = *sample;
            ambient[i] = [red, green, blue, 255];
            diffuse[i] = [red2, green2, blue2, 255];
            let [pitch, yaw] = [usize::from(pitch), usize::from(yaw)];
            let direction = [
                sine[64 + yaw] * sine[pitch],
                sine[yaw] * sine[pitch],
                sine[64 + pitch],
            ];
            let [x, y, z] = direction.map(|x| (x * 127.0 + 127.0) as i32 as u8);
            directions[i] = [x, y, z, 255];
        }

        let size = [
            self.size[0],
            self.size[1],
            self.size[2].wrapping_add(2).wrapping_mul(3),
        ];
        let sizes = size.map(|x| x as f32);
        let mut rows = [[0.0; 4]; 4];
        for (i, before) in [0.5, 0.5, 1.5].into_iter().enumerate() {
            rows[i][i] = self.scale[i] / sizes[i];
            rows[i][3] = -(self.corners[0][i] as f32 - before) / sizes[i];
        }
        rows[3][3] = 1.0;
        Some(LightTexture {
            size,
            place: Matrix(rows),
            pixels,
        })
    }
}
