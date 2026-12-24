//! Beams of lightning: the shape that is drawn for one, and a texture for it.
//!
//! Derived from `r_lightning.c`. A beam is three flat stripes that cross each other in
//! its middle and show different parts of the texture. Together they look as if the
//! lightning curls around the beam.

use dp_math::vector::{Vec3, cross, dot, normalize_once};

/// The size of the texture. The beam goes from left to right.
pub const WIDTH: usize = 128;
/// See [`WIDTH`].
pub const HEIGHT: usize = 64;

/// The lines of the texture. Each pixel is blue, green, red and alpha.
pub type Texture = [[[u8; 4]; WIDTH]; HEIGHT];

/// The number of points that the lightning in the texture goes through.
const POINTS: usize = 16;

/// Makes a texture of lightning that can be repeated. `random` gives numbers from 0 to 1.
pub fn texture(mut random: impl FnMut() -> f64) -> Texture {
    const THICKNESS: f32 = HEIGHT as f32 * 0.25;
    const BORDER: f32 = THICKNESS + 2.0;
    let mut between =
        |low: f32, high: f32| (random() * f64::from(high - low) + f64::from(low)) as f32;
    // How high the middle of the lightning is, and how bright.
    let points: [[f32; 2]; POINTS] =
        std::array::from_fn(|_| [between(BORDER, HEIGHT as f32 - BORDER), between(0.2, 1.0)]);

    let mut texture = [[[0, 0, 0, 255]; WIDTH]; HEIGHT];
    for x in 0..WIDTH {
        let place = x as f32 * POINTS as f32 / WIDTH as f32;
        let point = place as usize;
        let part = place - point as f32;
        let (a, b) = (points[point], points[(point + 1) % POINTS]);
        let [center, brightness] = [0, 1].map(|i| a[i] * (1.0 - part) + b[i] * part);
        for (y, line) in texture.iter_mut().enumerate() {
            let distance = ((y as f32 - center) * (1.0 / THICKNESS)).abs();
            let intensity = 1.0 - distance;
            if intensity > 0.0 {
                let glow = intensity * brightness;
                let glow = glow * glow;
                // Values over 255 become 255.
                let [red, green, blue] = [1.0, 2.0, 4.0].map(|color| (glow * color * 255.0) as u8);
                line[x] = [blue, green, red, 255];
            }
        }
    }
    texture
}

/// A bit more than `FRAC_1_SQRT_2`, the next `f32` after it.
#[allow(clippy::approx_constant, reason = "beams are drawn with this one")]
const DIAGONAL: f32 = 0.707_106_8;

/// How beams look.
#[derive(Clone, Copy, Debug)]
pub struct Style {
    /// Half of the width of a stripe.
    pub thickness: f32,
    /// How often the texture moves along the beam in a second.
    pub scroll: f32,
    /// How long the texture is on the beam.
    pub repeat: f32,
}

/// A corner of a stripe.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Corner {
    /// Where it is.
    pub position: Vec3,
    /// The direction that the stripe faces.
    pub normal: Vec3,
    /// The place in the texture.
    pub texture: [f32; 2],
}

/// The stripes of a beam at a time in seconds: two at the start of the beam, and two at
/// its end. The first stripe faces the viewer.
pub fn stripes(start: Vec3, end: Vec3, viewer: Vec3, time: f64, style: Style) -> [[Corner; 4]; 3] {
    let scroll = (time * f64::from(-style.scroll)) as f32;
    let repeats = 1.0 / style.repeat;

    let along = sub(end, start);
    let length = dot(along, along).sqrt();
    let scale = 1.0 / length;
    let along = along.map(|x| x * scale);

    // From the beam to the viewer, at a right angle.
    let up = sub(viewer, start);
    let up = add_scaled(up, -dot(up, along), along);
    let right = normalize_once(cross(along, up));
    let up = normalize_once(up);

    let first = scroll - scroll as i32 as f32;
    let last = first + repeats * length;

    let thickness = style.thickness;
    let diagonal = thickness * DIAGONAL;
    let offsets = [
        right.map(|x| thickness * x),
        add_scaled(right.map(|x| diagonal * x), diagonal, up),
        add_scaled(right.map(|x| diagonal * x), -diagonal, up),
    ];
    let places = [first, last];
    [
        stripe(start, end, offsets[0], places),
        stripe(start, end, offsets[1], places.map(|x| x + 0.33)),
        stripe(start, end, offsets[2], places.map(|x| x + 0.66)),
    ]
}

/// A stripe that is `offset` wide to both sides. `texture` has the places in the texture
/// of its start and end.
fn stripe(start: Vec3, end: Vec3, offset: Vec3, texture: [f32; 2]) -> [Corner; 4] {
    let normal = normalize_once(cross(sub(end, start), offset));
    let corner = |position, x, y| Corner {
        position,
        normal,
        texture: [x, y],
    };
    [
        corner(add(start, offset), texture[0], 0.0),
        corner(sub(start, offset), texture[0], 1.0),
        corner(sub(end, offset), texture[1], 1.0),
        corner(add(end, offset), texture[1], 0.0),
    ]
}

fn add(a: Vec3, b: Vec3) -> Vec3 {
    std::array::from_fn(|i| a[i] + b[i])
}

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    std::array::from_fn(|i| a[i] - b[i])
}

/// `a + scale * b`
fn add_scaled(a: Vec3, scale: f32, b: Vec3) -> Vec3 {
    std::array::from_fn(|i| a[i] + scale * b[i])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_texture_is_brightest_in_its_middle_and_repeats() {
        // All points are in the middle and as bright as possible.
        let mut numbers = [0.5, 1.0].into_iter().cycle();
        let texture = texture(|| numbers.next().unwrap());
        assert!(texture[HEIGHT / 2].iter().all(|&pixel| pixel == [255; 4]));
        assert!(
            texture[HEIGHT / 2 - 16]
                .iter()
                .all(|&pixel| pixel == [0, 0, 0, 255])
        );
        assert_eq!(texture[HEIGHT / 2 + 8][5], [255, 127, 63, 255]);
    }

    #[test]
    fn the_first_stripe_faces_the_viewer() {
        let style = Style {
            thickness: 8.0,
            scroll: 0.0,
            repeat: 128.0,
        };
        let stripes = stripes([0.0; 3], [256.0, 0.0, 0.0], [100.0, 0.0, 50.0], 1.0, style);
        let [a, b, c, d] = stripes[0];
        assert_eq!(a.normal[2].abs(), 1.0);
        assert_eq!((a.position[1] - b.position[1]).abs(), 16.0);
        assert_eq!((c.position[0], d.position[0]), (256.0, 256.0));
        assert_eq!((a.texture, c.texture), ([0.0, 0.0], [2.0, 1.0]));
        assert_eq!(stripes[1][0].texture, [0.33, 0.0]);
    }
}
