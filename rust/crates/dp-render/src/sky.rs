//! The sky: a box with six images, or a flat sphere with two layers of clouds.
//!
//! Derived from `r_sky.c`. Both are around the viewer, and the renderer scales them.

use std::f64::consts::PI;

use dp_math::matrix::Matrix;
use dp_math::vector::Vec3;

/// The distance from the middle to the sides of the box, and the radius of the sphere.
pub const SIZE: f32 = 16.0;

/// The number of sides of the box.
pub const SIDES: usize = 6;

/// How the file for a side is named, and how to turn its image.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Side {
    /// What comes after the name of the sky.
    pub suffix: &'static str,
    /// Whether left and right are swapped in the file.
    pub flip_x: bool,
    /// Whether top and bottom are swapped.
    pub flip_y: bool,
    /// Whether rows and columns are swapped.
    pub flip_diagonal: bool,
}

const fn side(suffix: &'static str, [flip_x, flip_y, flip_diagonal]: [bool; 3]) -> Side {
    Side {
        suffix,
        flip_x,
        flip_y,
        flip_diagonal,
    }
}

const AS_IT_IS: [bool; 3] = [false; 3];

/// The ways to name the files of a sky, by the directions in which the sides are.
pub const NAMINGS: [[Side; SIDES]; 3] = [
    [
        side("px", AS_IT_IS),
        side("nx", AS_IT_IS),
        side("py", AS_IT_IS),
        side("ny", AS_IT_IS),
        side("pz", AS_IT_IS),
        side("nz", AS_IT_IS),
    ],
    [
        side("posx", AS_IT_IS),
        side("negx", AS_IT_IS),
        side("posy", AS_IT_IS),
        side("negy", AS_IT_IS),
        side("posz", AS_IT_IS),
        side("negz", AS_IT_IS),
    ],
    // As in Quake 2.
    [
        side("rt", [false, false, true]),
        side("lf", [true, true, true]),
        side("bk", [false, true, false]),
        side("ft", [true, false, false]),
        side("up", [false, false, true]),
        side("dn", [false, false, true]),
    ],
];

/// The most characters of the name of a sky.
pub const MAX_NAME: usize = 127;

/// Where to look for the files of a sky: what comes before its name, and between the name
/// and the suffix.
pub const PLACES: [[&str; 2]; 4] = [["", "_"], ["", ""], ["env/", ""], ["gfx/env/", ""]];

/// The name of a file, without its type and with at least one zero at the end.
pub type FileName = [u8; MAX_NAME + 16];

/// The name of the file for a side. The end is missing if the name of the sky is longer than
/// [`MAX_NAME`].
pub fn file_name([before, between]: [&str; 2], sky: &[u8], side: &Side) -> FileName {
    let mut name = [0; MAX_NAME + 16];
    let parts = [before.as_bytes(), sky, between.as_bytes()];
    let bytes = parts.into_iter().chain([side.suffix.as_bytes()]).flatten();
    for (out, byte) in name[..MAX_NAME + 15].iter_mut().zip(bytes) {
        *out = *byte;
    }
    name
}

/// The size of an image in bytes, with 4 for each pixel.
pub fn image_size(width: i32, height: i32) -> Option<usize> {
    let size = width.checked_mul(height)?.checked_mul(4)?;
    usize::try_from(size).ok()
}

/// The corners of each side of the box.
pub static BOX_CORNERS: [[Vec3; 4]; SIDES] = {
    const S: f32 = SIZE;
    [
        [[S, -S, S], [S, -S, -S], [S, S, -S], [S, S, S]],
        [[-S, S, S], [-S, S, -S], [-S, -S, -S], [-S, -S, S]],
        [[S, S, S], [S, S, -S], [-S, S, -S], [-S, S, S]],
        [[-S, -S, S], [-S, -S, -S], [S, -S, -S], [S, -S, S]],
        [[-S, -S, S], [S, -S, S], [S, S, S], [-S, S, S]],
        [[S, -S, -S], [-S, -S, -S], [-S, S, -S], [S, S, -S]],
    ]
};

/// Where the corners are in the images.
pub static BOX_TEXTURE: [[[f32; 2]; 4]; SIDES] = [
    [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
    [[1.0, 0.0], [0.0, 0.0], [0.0, 1.0], [1.0, 1.0]],
    [[1.0, 1.0], [1.0, 0.0], [0.0, 0.0], [0.0, 1.0]],
    [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]],
    [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
    [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
];

/// Triangles as numbers of their corners. The renderer wants both kinds of numbers.
#[derive(Clone, Debug)]
pub struct Triangles<const N: usize> {
    /// For graphics cards that support it.
    pub short: [[u16; 3]; N],
    /// The same.
    pub long: [[i32; 3]; N],
}

/// The number of triangles of the box.
pub const BOX_TRIANGLES: usize = SIDES * 2;

/// The triangles of the box, two for each side.
pub static BOX_ELEMENTS: Triangles<BOX_TRIANGLES> = {
    let mut elements = Triangles {
        short: [[0; 3]; BOX_TRIANGLES],
        long: [[0; 3]; BOX_TRIANGLES],
    };
    let mut i = 0;
    while i < BOX_TRIANGLES {
        let first = i / 2 * 4;
        let [b, c] = [first + 1 + i % 2, first + 2 + i % 2];
        elements.short[i] = [first as u16, b as u16, c as u16];
        elements.long[i] = [first as i32, b as i32, c as i32];
        i += 1;
    }
    elements
};

/// The number of squares around the sphere, and across it.
const GRID: usize = 32;
/// The number of corners in a row.
const ROW: usize = GRID + 1;
/// The number of corners of the sphere.
pub const SPHERE_CORNERS: usize = ROW * ROW;
/// The number of its triangles.
pub const SPHERE_TRIANGLES: usize = GRID * GRID * 2;

/// The sphere.
#[derive(Clone, Debug)]
pub struct Sphere {
    /// Its corners. It is only a third as high as it is wide.
    pub corners: [Vec3; SPHERE_CORNERS],
    /// Where they are in the images, which go on in all directions.
    pub texture: [[f32; 2]; SPHERE_CORNERS],
    /// Its triangles.
    pub elements: Triangles<SPHERE_TRIANGLES>,
}

impl Default for Sphere {
    fn default() -> Self {
        Self::new()
    }
}

impl Sphere {
    /// Calculates it.
    pub fn new() -> Self {
        let mut sphere = Self {
            corners: [[0.0; 3]; SPHERE_CORNERS],
            texture: [[0.0; 2]; SPHERE_CORNERS],
            elements: Triangles {
                short: [[0; 3]; SPHERE_TRIANGLES],
                long: [[0; 3]; SPHERE_TRIANGLES],
            },
        };
        for i in 0..SPHERE_CORNERS {
            let corner = Self::corner(i / ROW, i % ROW);
            sphere.corners[i] = corner;
            sphere.texture[i] = Self::project(corner);
        }
        for i in 0..SPHERE_TRIANGLES {
            let (row, column) = (i / 2 / GRID, i / 2 % GRID);
            let [a, b, c, d] = [(0, 0), (0, 1), (1, 0), (1, 1)]
                .map(|(down, right)| (row + down) * ROW + column + right);
            let triangle = if i % 2 == 0 { [a, b, c] } else { [b, d, c] };
            sphere.elements.short[i] = triangle.map(|x| x as u16);
            sphere.elements.long[i] = triangle.map(|x| x as i32);
        }
        sphere
    }

    /// Rows go around the sphere, columns from its top to its bottom.
    fn corner(row: usize, column: usize) -> Vec3 {
        let yaw = row as f64 / GRID as f64 * PI * 2.0;
        let pitch = (column as f64 / GRID as f64 + 0.5) * PI;
        let direction = [yaw.cos() as f32, -yaw.sin() as f32];
        let part = pitch.cos() as f32;
        let height = SIZE / 3.0;
        let [x, y] = direction.map(|direction| direction * part * SIZE);
        [x, y, (-pitch.sin() * f64::from(height)) as f32]
    }

    fn project([x, y, z]: Vec3) -> [f32; 2] {
        let length = f64::from(x * x + y * y + z * z * 9.0).sqrt();
        let scale = (3.0 / length) as f32;
        [x * scale, y * scale]
    }
}

/// How far the clouds have moved, as a transform for their place in the image. This is
/// less than 1, so that no precision gets lost.
pub fn scroll(time: f64, speed: f32) -> Matrix {
    let distance = time * f64::from(speed) * 8.0 / 128.0;
    let part = distance - distance.floor();
    Matrix::translation([part, part, 0.0])
}

/// The transform for the box or the sphere, and its opposite. They have to be closer than
/// `far`, the furthest that can be seen.
pub fn placement(viewer: Vec3, far: f32) -> (Matrix, Matrix) {
    let scale = far * (0.5 / SIZE);
    let matrix = Matrix::entity(viewer.map(f64::from), [0.0; 3], f64::from(scale));
    (matrix, matrix.simple_inverse())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_box_has_a_square_on_each_side() {
        for (side, corners) in BOX_CORNERS.iter().enumerate() {
            let axis = side / 2;
            let place = if side % 2 == 0 { SIZE } else { -SIZE };
            assert!(corners.iter().all(|corner| corner[axis] == place));
            for corner in &BOX_ELEMENTS.long[2 * side..2 * side + 2] {
                assert!(corner.iter().all(|&i| i as usize / 4 == side));
            }
        }
        assert_eq!(BOX_ELEMENTS.short[11], [20, 22, 23]);
    }

    #[test]
    fn files_have_names_with_a_direction() {
        let name = |place: usize, sky: &[u8], side| {
            let name = file_name(PLACES[place], sky, side);
            let end = name.iter().position(|&byte| byte == 0).unwrap();
            String::from_utf8(name[..end].to_vec()).unwrap()
        };
        assert_eq!(name(0, b"desert", &NAMINGS[2][0]), "desert_rt");
        assert_eq!(name(3, b"desert", &NAMINGS[1][5]), "gfx/env/desertnegz");
        assert_eq!(name(3, &[b'a'; MAX_NAME], &NAMINGS[1][5]).len(), 139);
    }

    #[test]
    fn images_have_a_size() {
        assert_eq!(image_size(16, 8), Some(512));
    }

    #[test]
    fn the_sphere_is_closed_and_flat() {
        let sphere = Sphere::new();
        for corner in sphere.corners {
            let [x, y, z] = corner.map(|x| x / SIZE);
            assert!((x * x + y * y + z * z * 9.0 - 1.0).abs() < 1e-5);
        }
        // The first and the last row are at the same place.
        for i in 0..ROW {
            let (a, b) = (sphere.corners[i], sphere.corners[GRID * ROW + i]);
            assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-4));
        }
        assert_eq!(sphere.elements.long[1], [1, 34, 33]);
        assert_eq!(sphere.elements.short[2047], [1055, 1088, 1087]);
    }

    #[test]
    fn clouds_move_in_a_circle() {
        assert_eq!(scroll(24.0, 1.0), Matrix::translation([0.5, 0.5, 0.0]));
        assert_eq!(scroll(4.0, -1.0), Matrix::translation([0.75, 0.75, 0.0]));
    }

    #[test]
    fn the_sky_is_around_the_viewer() {
        let (matrix, inverse) = placement([1.0, 2.0, 3.0], 64.0);
        assert_eq!(matrix.point([SIZE, 0.0, 0.0]), [33.0, 2.0, 3.0]);
        assert_eq!(inverse.point([33.0, 2.0, 3.0]), [SIZE, 0.0, 0.0]);
    }
}
