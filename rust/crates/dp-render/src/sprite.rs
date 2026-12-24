//! Where sprites are and how they are turned: flat pictures, most of which face the viewer.
//!
//! Derived from `r_sprites.c`. Labels are sprites that have the same size on the screen
//! from any distance. If they are out of view, they stay at the edge of the screen and
//! point to where they are.

use std::f64::consts::PI;

use dp_math::matrix::Matrix;
use dp_math::plane::Plane;
use dp_math::vector::{Vec3, cross, dot, normalize_once};

/// How a sprite is turned (`SPR_` in `spritegn.h`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Vertical, parallel to the screen.
    ParallelUpright,
    /// Vertical, facing the viewer.
    FacingUpright,
    /// Parallel to the screen.
    Parallel,
    /// As its entity.
    Oriented,
    /// Parallel to the screen, and turned there as its entity.
    ParallelOriented,
    /// A label with the same size for all entities.
    Label,
    /// A label that has the scale of its entity.
    ScaledLabel,
    /// For games that are seen from above.
    Overhead,
}

impl Kind {
    /// The kind with this number, if there is one.
    pub fn new(number: i32) -> Option<Self> {
        Some(match number {
            0 => Self::ParallelUpright,
            1 => Self::FacingUpright,
            2 => Self::Parallel,
            3 => Self::Oriented,
            4 => Self::ParallelOriented,
            5 => Self::Label,
            6 => Self::ScaledLabel,
            7 => Self::Overhead,
            _ => return None,
        })
    }

    /// Whether it belongs to the information on the screen, and not to the world.
    pub fn is_label(self) -> bool {
        matches!(self, Self::Label | Self::ScaledLabel)
    }
}

/// From where and how the scene is seen.
#[derive(Clone, Copy, Debug)]
pub struct View<'a> {
    /// The place of the viewer.
    pub origin: Vec3,
    /// The direction that the viewer looks in.
    pub forward: Vec3,
    /// See [`forward`](Self::forward).
    pub left: Vec3,
    /// See [`forward`](Self::forward).
    pub up: Vec3,
    /// Transforms places to how the viewer sees them: forward, left and up.
    pub inverse: &'a Matrix,
    /// The sides of what is in view. The normals point to the inside.
    pub sides: &'a [Plane; 4],
    /// Half of the width and height of what is in view, at a distance of 1.
    pub slope: [f32; 2],
    /// The width and height in pixels.
    pub pixels: [i32; 2],
    /// The width and height in the units of menus and the status bar.
    pub units: [i32; 2],
}

/// The settings for sprites.
#[derive(Clone, Copy, Debug)]
pub struct Settings {
    /// How large labels are.
    pub label_scale: f32,
    /// Whether a pixel of a [`Kind::Label`] should be a whole number of pixels.
    pub round_labels: bool,
    /// Whether labels that are out of view stay at the edge of the screen.
    pub track: bool,
    /// Whether to turn those, so that they point to where they are.
    pub rotate: bool,
    /// Whether to turn them to any angle, and not only to their edge of the screen.
    pub any_angle: bool,
    /// Their additional width and height.
    pub tracked_scale: [f32; 2],
    /// How much [`Kind::Overhead`] leans, depending on the place on the screen.
    pub perspective: f32,
    /// How far it is moved to the viewer.
    pub pushback: f32,
    /// Its additional width and height.
    pub overhead_scale: [f32; 2],
}

/// An edge of the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    /// Above.
    Top,
    /// To the left.
    Left,
    /// Below.
    Bottom,
    /// To the right.
    Right,
}

/// Where a label is that isn't in view.
#[derive(Clone, Copy, Debug)]
pub struct Hint {
    /// The edge of the screen that it is at now.
    edge: Edge,
    /// The direction to it on the screen in degrees, if that is needed.
    angle: f32,
}

/// How far a picture goes from the place of its sprite in each direction. Usually `left`
/// and `down` are negative.
#[derive(Clone, Copy, Debug)]
pub struct Extent {
    /// Upwards.
    pub up: f32,
    /// Downwards.
    pub down: f32,
    /// To the left.
    pub left: f32,
    /// To the right.
    pub right: f32,
}

/// Where to draw a sprite.
#[derive(Clone, Copy, Debug)]
pub struct Placement {
    /// The place of the sprite.
    pub origin: Vec3,
    /// The direction to the left, as long as a pixel of its picture is wide.
    pub left: Vec3,
    /// The same for the height.
    pub up: Vec3,
    /// For labels that are out of view, until they are turned.
    pub hint: Option<Hint>,
}

/// Something closer to the edge than this is still in view.
const EPSILON: f32 = 1.0 / 32.0;
/// What counts as zero.
const MIN_EPSILON: f32 = 0.0001;

fn scale(v: Vec3, scale: f32) -> Vec3 {
    v.map(|x| x * scale)
}

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    std::array::from_fn(|i| a[i] - b[i])
}

/// `a + scale * b`
fn add_scaled(a: Vec3, scale: f32, b: Vec3) -> Vec3 {
    std::array::from_fn(|i| a[i] + scale * b[i])
}

/// `a + scale * b`, rounded once
fn add_scaled_wide(a: Vec3, scale: f64, b: Vec3) -> Vec3 {
    std::array::from_fn(|i| (f64::from(a[i]) + scale * f64::from(b[i])) as f32)
}

/// The square root of a sum of squares, before it is rounded.
fn length(square: f32) -> f64 {
    f64::from(square).sqrt()
}

/// The angle in degrees of a direction, from its slope and whether it points to the left.
fn degrees(slope: f32, backwards: bool) -> f32 {
    let angle = (f64::from(slope).atan() * 180.0 / PI) as f32;
    if backwards { angle + 180.0 } else { angle }
}

impl Placement {
    /// Where to draw a sprite. `matrix` is the transform of its entity.
    pub fn new(
        kind: Kind,
        matrix: &Matrix,
        entity_scale: f32,
        view: &View,
        settings: &Settings,
    ) -> Self {
        // Closer to the viewer, so that it isn't in a wall.
        let origin = sub(matrix.column(3), view.forward);
        // To the left of a direction on the ground, and up.
        let upright = |x: f32, y: f32| {
            let scale = (f64::from(entity_scale) / length(x * x + y * y)) as f32;
            ([-y * scale, x * scale, 0.0], [0.0, 0.0, entity_scale])
        };
        let (left, up) = match kind {
            Kind::ParallelUpright => upright(view.forward[0], view.forward[1]),
            // Here the direction is the one to the viewer.
            Kind::FacingUpright => {
                let [x, y, _] = sub(origin, view.origin);
                upright(-x, -y)
            }
            Kind::Parallel => (scale(view.left, entity_scale), scale(view.up, entity_scale)),
            Kind::Oriented => (matrix.column(1), matrix.column(2)),
            Kind::ParallelOriented => {
                let turn = |v: Vec3| {
                    std::array::from_fn(|i| {
                        v[0] * view.forward[i] + v[1] * view.left[i] + v[2] * view.up[i]
                    })
                };
                (turn(matrix.column(1)), turn(matrix.column(2)))
            }
            Kind::Label | Kind::ScaledLabel => {
                let mut label = Self::tracked(origin, view, settings);
                if kind == Kind::Label {
                    label.resize(view, settings);
                } else {
                    let size = 2.0 * entity_scale * label.depth(view) * settings.label_scale;
                    label.left = scale(label.left, size * view.slope[0] / view.units[0] as f32);
                    label.up = scale(label.up, size * view.slope[1] / view.units[1] as f32);
                }
                return label;
            }
            Kind::Overhead => return Self::overhead(origin, entity_scale, view, settings),
        };
        Self {
            origin,
            left,
            up,
            hint: None,
        }
    }

    /// How far it is in front of the viewer.
    fn depth(&self, view: &View) -> f32 {
        dot(view.forward, self.origin) - dot(view.forward, view.origin)
    }

    /// A label before it has its size. If it is out of view, this moves it to the edge of
    /// the screen.
    fn tracked(origin: Vec3, view: &View, settings: &Settings) -> Self {
        let mut label = Self {
            origin,
            left: view.left,
            up: view.up,
            hint: None,
        };
        let is_outside = |side: &Plane| {
            let distance = match usize::try_from(side.axis) {
                Ok(axis @ 0..3) => origin[axis],
                _ => dot(origin, side.normal),
            };
            distance - side.dist < -EPSILON
        };
        if !settings.track || !view.sides.iter().any(is_outside) {
            return label;
        }

        let offset = sub(origin, view.origin);
        let distance = dot(offset, offset).sqrt();
        let seen = view.inverse.point(origin);
        let [width, height] = view.slope;
        let (x, y) = (seen[1] * height, seen[2] * width);
        let (largest, edge) = if x.abs() < y.abs() {
            (y.abs(), if y < 0.0 { Edge::Bottom } else { Edge::Top })
        } else {
            (x.abs(), if x < 0.0 { Edge::Right } else { Edge::Left })
        };
        // Now the larger one is 1 or -1.
        let largest = if largest < MIN_EPSILON {
            MIN_EPSILON
        } else {
            largest
        };
        let (x, y) = (x / largest, y / largest);

        // Keep the distance: with `d` along the view, it is the root of
        // `d² * (1 + (width * x)² + (height * y)²)`.
        let a = (1.0 / length(dot(label.left, label.left))) as f32;
        let b = (1.0 / length(dot(label.up, label.up))) as f32;
        let across = width * width * x * x * a * a;
        let upwards = height * height * y * y * b * b;
        let distance = (f64::from(distance * distance)
            / (1.0 + f64::from(across) + f64::from(upwards)))
        .sqrt() as f32;
        label.origin = add_scaled(view.origin, distance, view.forward);
        label.origin = add_scaled(label.origin, distance * width * x * a, label.left);
        label.origin = add_scaled(label.origin, distance * height * y * b, label.up);

        let angle = if settings.any_angle {
            degrees(-y / x, x < 0.0)
        } else {
            0.0
        };
        label.hint = Some(Hint { edge, angle });
        label.left = scale(label.left, settings.tracked_scale[0]);
        label.up = scale(label.up, settings.tracked_scale[1]);
        label
    }

    /// Gives a [`Kind::Label`] its size. Its picture has the size of its pixels, or half of
    /// that, if this is about the size that the setting asks for.
    fn resize(&mut self, view: &View, settings: &Settings) {
        let size = 2.0 * self.depth(view);
        let [width, height] = view.slope;
        let [pixels, units] = [view.pixels, view.units].map(|size| size.map(|x| x as f32));
        let divisor = if settings.round_labels {
            divisor(pixels, units, settings.label_scale)
        } else {
            None
        };
        let Some(divisor) = divisor else {
            let label_scale = settings.label_scale;
            self.left = scale(self.left, size * width / units[0] * label_scale);
            self.up = scale(self.up, size * height / units[1] * label_scale);
            return;
        };
        self.left = scale(self.left, size * width / (pixels[0] * divisor));
        self.up = scale(self.up, size * height / (pixels[1] * divisor));
        if divisor == 1.0 {
            // Move it to a whole pixel.
            let center = add_scaled(view.origin, size, view.forward);
            let part = |direction: Vec3, pixels: i32| {
                let offset = (dot(self.origin, direction) - dot(center, direction))
                    / dot(direction, direction);
                let place = f64::from(pixels) * 0.5 + f64::from(offset) + 0.5;
                (0.5 - place % 1.0) as f32
            };
            let x = part(self.left, view.pixels[0]);
            let y = part(self.up, view.pixels[1]);
            self.origin = add_scaled(add_scaled(self.origin, x, self.left), y, self.up);
        }
    }

    fn overhead(origin: Vec3, entity_scale: f32, view: &View, settings: &Settings) -> Self {
        let [width, height] = settings.overhead_scale.map(|x| entity_scale * x);
        let to_sprite = normalize_once(sub(origin, view.origin));
        let turn = 1.0 - f64::from(dot(to_sprite, view.forward)).abs();
        let lean = (f64::from(settings.perspective) * turn) as f32;
        let mut up = scale(view.up, height);
        up[2] += lean;
        up = scale(normalize_once(up), height);
        // Some more perspective, and a bit against the rotation of the viewer.
        up[2] = (f64::from(up[2]) + f64::from(lean) * 0.3) as f32;
        Self {
            origin: std::array::from_fn(|i| origin[i] - to_sprite[i] * settings.pushback),
            left: scale(view.left, width),
            up: add_scaled_wide(up, 0.07, view.forward),
            hint: None,
        }
    }

    /// Turns a label that is out of view, so that its picture points to where it is.
    /// Otherwise this does nothing.
    pub fn point(&mut self, extent: &Extent, settings: &Settings) {
        let Some(hint) = self.hint.take() else {
            return;
        };
        if !settings.rotate {
            if hint.edge == Edge::Top {
                // Otherwise it would be above the screen.
                let height = f64::from(extent.up).abs() + f64::from(extent.down).abs();
                self.origin = add_scaled_wide(self.origin, -height, self.up);
            }
            return;
        }
        // The direction from the place of the sprite to the middle of the picture. If that
        // is about the same, there is nothing to turn.
        let x = extent.right + extent.left;
        let y = extent.down + extent.up;
        if x < MIN_EPSILON && y < MIN_EPSILON {
            return;
        }
        let angle = degrees(y / x, x < 0.0);
        let wanted = match hint.edge {
            _ if settings.any_angle => hint.angle,
            Edge::Top => -90.0,
            Edge::Left => 0.0,
            Edge::Bottom => 90.0,
            Edge::Right => 180.0,
        };
        let axis = cross(self.up, self.left).map(f64::from);
        let rotation = Matrix::rotation(f64::from(wanted - angle), axis);
        self.up = rotation.point(self.up);
        self.left = rotation.point(self.left);
    }
}

/// How many pixels of a label are on one of the screen, if there is a good number close to
/// what the setting asks for.
fn divisor(pixels: [f32; 2], units: [f32; 2], label_scale: f32) -> Option<f32> {
    let [x, y] = [units[0] / pixels[0], units[1] / pixels[1]];
    let largest = if x > y { x } else { y };
    let label_scale = f64::from(label_scale);
    let label_scale = if 0.125 > label_scale {
        0.125
    } else {
        label_scale
    };
    let wanted = f64::from((f64::from(largest) / label_scale) as f32);
    if wanted <= 0.6 {
        None
    } else if wanted <= 1.41 {
        Some(1.0)
    } else if wanted <= 3.33 {
        Some(2.0)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SETTINGS: Settings = Settings {
        label_scale: 1.0,
        round_labels: true,
        track: true,
        rotate: true,
        any_angle: false,
        tracked_scale: [1.0; 2],
        perspective: 5.0,
        pushback: 15.0,
        overhead_scale: [1.0; 2],
    };

    /// Looks along the first axis from the origin, 45 degrees to each side.
    fn place(kind: Kind, origin: Vec3) -> Placement {
        let side = |normal| Plane {
            normal,
            axis: 3,
            ..Plane::default()
        };
        let view = View {
            origin: [0.0; 3],
            forward: [1.0, 0.0, 0.0],
            left: [0.0, 1.0, 0.0],
            up: [0.0, 0.0, 1.0],
            inverse: &Matrix::IDENTITY,
            sides: &[
                side([1.0, 1.0, 0.0]),
                side([1.0, -1.0, 0.0]),
                side([1.0, 0.0, 1.0]),
                side([1.0, 0.0, -1.0]),
            ],
            slope: [1.0; 2],
            pixels: [600; 2],
            units: [600; 2],
        };
        let mut matrix = Matrix::IDENTITY;
        matrix.set_origin(origin.map(f64::from));
        Placement::new(kind, &matrix, 2.0, &view, &SETTINGS)
    }

    #[test]
    fn sprites_face_the_viewer() {
        let sprite = place(Kind::FacingUpright, [1.0, 10.0, 3.0]);
        assert_eq!(sprite.left, [2.0, 0.0, 0.0]);
        assert_eq!(sprite.up, [0.0, 0.0, 2.0]);
        let sprite = place(Kind::ParallelUpright, [1.0, 10.0, 3.0]);
        assert_eq!(sprite.left, [0.0, 2.0, 0.0]);
    }

    #[test]
    fn a_label_is_a_pixel_wide_for_each_of_its_own() {
        let label = place(Kind::Label, [301.0, 0.0, 0.0]);
        assert_eq!(label.left, [0.0, 1.0, 0.0]);
        assert!(label.hint.is_none());
        let label = place(Kind::ScaledLabel, [301.0, 0.0, 0.0]);
        assert_eq!(label.left, [0.0, 2.0, 0.0]);
    }

    #[test]
    fn a_label_out_of_view_points_to_where_it_is() {
        let mut label = place(Kind::ScaledLabel, [1.0, 0.0, -50.0]);
        assert_eq!(label.origin[0], -label.origin[2]);
        // The picture is to the right of the label.
        let extent = Extent {
            up: 1.0,
            down: -1.0,
            left: 0.0,
            right: 2.0,
        };
        let up = label.up;
        label.point(&extent, &SETTINGS);
        // Now it is above.
        assert!(label.hint.is_none());
        assert!(dot(label.left, up).abs() > 0.99 * dot(up, up));
    }
}
