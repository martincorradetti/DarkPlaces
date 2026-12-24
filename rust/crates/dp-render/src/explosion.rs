//! The shells of explosions: spheres that grow, fade, and flatten against walls.
//!
//! Derived from `r_explosion.c`. A sphere is a grid of [`GRID`] by [`GRID`] squares whose
//! corners move on their own. The upper and the lower edge are one point each.

use std::f64::consts::PI;

use dp_math::vector::{Vec3, dot};

/// The number of squares around a sphere, and from its top to its bottom.
pub const GRID: usize = 8;
/// The number of corners.
pub const CORNERS: usize = (GRID + 1) * (GRID + 1);
/// The number of triangles.
pub const TRIANGLES: usize = GRID * GRID * 2;

/// The width and height of the texture.
pub const SIZE: usize = 128;
/// An image of noise.
pub type Noise = [[u8; SIZE]; SIZE];
/// Each pixel is blue, green, red and alpha.
pub type Texture = [[[u8; 4]; SIZE]; SIZE];

/// Makes a texture of fire: two images of noise for the color, and one for the alpha.
pub fn texture([rough, fine, alpha]: &[Noise; 3]) -> Texture {
    let clamp = |x: i32| x.clamp(0, 255) as u8;
    let mut texture = [[[0; 4]; SIZE]; SIZE];
    for (y, line) in texture.iter_mut().enumerate() {
        for (x, pixel) in line.iter_mut().enumerate() {
            let heat = i32::from(rough[y][x]) * i32::from(fine[y][x]) * 3 / 256 - 128;
            let opacity = i32::from(alpha[y][x]) * 3 - 128;
            *pixel = [heat / 2, heat, heat * 2, opacity].map(clamp);
        }
    }
    texture
}

/// What is the same for all shells.
#[derive(Clone, Debug)]
pub struct Shape {
    /// The directions from the middle to the corners. Zero for corners that no triangle
    /// uses, because the edge that they are on is one point.
    pub directions: [Vec3; CORNERS],
    /// The places of the corners in the texture.
    pub texture: [[f32; 2]; CORNERS],
    /// The corners of each triangle.
    pub triangles: [[u16; 3]; TRIANGLES],
    /// The pixel for each corner in an image of [`GRID`] by [`GRID`] pixels, so that a
    /// sphere has no seam.
    noise: [usize; CORNERS],
}

impl Default for Shape {
    fn default() -> Self {
        Self::new()
    }
}

impl Shape {
    /// Calculates it.
    pub fn new() -> Self {
        let mut shape = Self {
            directions: [[0.0; 3]; CORNERS],
            texture: [[0.0; 2]; CORNERS],
            triangles: [[0; 3]; TRIANGLES],
            noise: [0; CORNERS],
        };
        for (square, triangles) in shape.triangles.chunks_exact_mut(2).enumerate() {
            let (column, row) = (square % GRID, square / GRID);
            let [a, b, c, d] = [(0, 0), (1, 0), (0, 1), (1, 1)]
                .map(|(right, down)| corner(column + right, row + down) as u16);
            triangles.copy_from_slice(&[[a, b, c], [b, d, c]]);
        }
        for row in 0..=GRID {
            for column in 0..=GRID {
                shape.set_corner(corner(column, row));
            }
        }
        shape
    }

    fn set_corner(&mut self, index: usize) {
        let (column, row) = (index % (GRID + 1), index / (GRID + 1));
        let [x, y] = [column, row].map(|x| x as f64 / GRID as f64);
        let yaw = f64::from((x * PI * 2.0) as f32);
        let pitch = f64::from(((y - 0.5) * PI) as f32);
        self.directions[index] = [
            yaw.cos() * pitch.cos(),
            yaw.sin() * pitch.cos(),
            -pitch.sin(),
        ]
        .map(|x| x as f32);
        self.texture[index] = [x as f32, y as f32];
        self.noise[index] = (row % GRID) * GRID + column % GRID;
    }
}

/// The number of a corner. The ones at the top and at the bottom are the same.
fn corner(column: usize, row: usize) -> usize {
    let column = if row == 0 || row == GRID { 0 } else { column };
    row * (GRID + 1) + column
}

/// The noise for a sphere, [`GRID`] lines of [`GRID`] pixels.
pub type SphereNoise = [u8; GRID * GRID];

/// How explosions look.
#[derive(Clone, Copy, Debug)]
pub struct Style {
    /// How long they are there, in seconds.
    pub lifetime: f32,
    /// How bright they are at the start and at the end.
    pub alpha: [f32; 2],
    /// Their average radius at the start and at the end.
    pub size: [f32; 2],
}

impl Style {
    /// Where a corner of an explosion starts, and how fast it moves.
    pub fn corner(
        &self,
        shape: &Shape,
        noise: &SphereNoise,
        origin: Vec3,
        corner: usize,
    ) -> (Vec3, Vec3) {
        let part = f32::from(noise[shape.noise[corner]]) * (1.0 / 255.0) + 0.5;
        let radius = part * self.size[0];
        let speed = part * (self.size[1] - self.size[0]) / self.lifetime;
        let direction = shape.directions[corner];
        (
            add_scaled(origin, radius, direction),
            direction.map(|x| x * speed),
        )
    }
}

/// An explosion.
#[derive(Clone, Copy, Debug)]
pub struct Shell {
    /// How bright it is. If this is 0, there is no explosion.
    pub alpha: f32,
    /// How much darker it gets in a second.
    fade: f32,
    /// When it was moved the last time.
    time: f32,
    /// When it ends.
    end: f32,
    /// Its middle.
    pub origin: Vec3,
    /// Whether walls stop it.
    pub clip: bool,
    /// Where its corners are.
    pub corners: [Vec3; CORNERS],
    /// How fast they move. The ones that don't are left alone.
    pub velocities: [Vec3; CORNERS],
}

impl Shell {
    /// No explosion.
    pub const NONE: Self = Self {
        alpha: 0.0,
        fade: 0.0,
        time: 0.0,
        end: 0.0,
        origin: [0.0; 3],
        clip: false,
        corners: [[0.0; 3]; CORNERS],
        velocities: [[0.0; 3]; CORNERS],
    };

    /// Starts an explosion, except for its corners.
    pub fn start(&mut self, origin: Vec3, time: f64, style: &Style, clip: bool) {
        self.time = time as f32;
        self.end = (time + f64::from(style.lifetime)) as f32;
        self.alpha = style.alpha[0];
        self.fade = (style.alpha[0] - style.alpha[1]) / style.lifetime;
        self.clip = clip;
        self.origin = origin;
    }

    /// Makes it darker. Returns the time since the last call, or `None` if it is over.
    pub fn fade(&mut self, time: f64) -> Option<f32> {
        let passed = (time - f64::from(self.time)) as f32;
        self.time = time as f32;
        self.alpha -= self.fade * passed;
        if self.alpha < 0.0 || time > f64::from(self.end) {
            self.alpha = 0.0;
            return None;
        }
        Some(passed)
    }

    /// Where a corner would be after some time, or `None` if it doesn't move.
    pub fn target(&self, corner: usize, passed: f32) -> Option<Vec3> {
        let velocity = self.velocities[corner];
        let moves = velocity.iter().any(|&x| x != 0.0);
        moves.then(|| add_scaled(self.corners[corner], passed, velocity))
    }

    /// Makes a corner move along a wall that it has hit.
    pub fn slide(&mut self, corner: usize, wall: Vec3) {
        let velocity = &mut self.velocities[corner];
        *velocity = add_scaled(*velocity, -dot(*velocity, wall), wall);
    }
}

/// `a + scale * b`
fn add_scaled(a: Vec3, scale: f32, b: Vec3) -> Vec3 {
    std::array::from_fn(|i| a[i] + scale * b[i])
}

#[cfg(test)]
mod tests {
    use super::*;

    const STYLE: Style = Style {
        lifetime: 2.0,
        alpha: [1.0, 0.5],
        size: [10.0, 30.0],
    };

    #[test]
    fn the_sphere_is_closed_and_round() {
        let shape = Shape::new();
        let mut edges = std::collections::HashMap::new();
        for [a, b, c] in shape.triangles {
            for corner in [a, b, c] {
                let direction = shape.directions[usize::from(corner)];
                assert!((dot(direction, direction) - 1.0).abs() < 1e-6);
            }
            if a == b || b == c {
                continue; // next to an edge that is a point
            }
            for (a, b) in [(a, b), (b, c), (c, a)] {
                *edges.entry((a.min(b), a.max(b))).or_insert(0) += 1;
            }
        }
        // Only the ones along the seam have a single triangle.
        let single = edges.values().filter(|&&count| count == 1);
        assert_eq!(single.count(), 2 * GRID);
    }

    #[test]
    fn a_shell_grows_fades_and_ends() {
        let (shape, noise) = (Shape::new(), [255; GRID * GRID]);
        let mut shell = Shell::NONE;
        shell.start([1.0, 2.0, 3.0], 100.0, &STYLE, true);
        let last = CORNERS - GRID - 1; // the lowest one
        let (place, velocity) = STYLE.corner(&shape, &noise, shell.origin, last);
        assert_eq!((place[2], velocity[2]), (3.0 - 15.0, -15.0));
        shell.corners[last] = place;
        shell.velocities[last] = velocity;
        assert_eq!(shell.fade(101.0), Some(1.0));
        assert_eq!(shell.alpha, 0.75);
        assert_eq!(shell.target(last, 1.0).unwrap()[2], -27.0);
        assert_eq!(shell.target(1, 1.0), None);
        shell.slide(last, [0.0, 0.0, 1.0]);
        assert_eq!(shell.velocities[last][2], 0.0);
        assert_eq!(shell.fade(102.5), None);
        assert_eq!(shell.alpha, 0.0);
    }

    #[test]
    fn the_texture_glows_where_there_is_noise() {
        let bright = [[255; SIZE]; SIZE];
        let dark = [[0; SIZE]; SIZE];
        assert_eq!(texture(&[bright, bright, dark])[5][6], [255, 255, 255, 0]);
        let middle = [[128; SIZE]; SIZE];
        assert_eq!(texture(&[middle, middle, middle])[0][0], [32, 64, 128, 255]);
    }
}
