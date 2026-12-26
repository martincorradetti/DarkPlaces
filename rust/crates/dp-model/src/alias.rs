//! Files of models that consist of triangles, and either move with bones or have all vertices for
//! each frame.
//!
//! Opening a file checks everything, so that reading the contents can't fail afterwards. The large
//! arrays go straight to memory of the caller.

mod dpm;
mod iqm;
mod md2;
mod md3;
mod mdl;
mod psk;
pub(crate) mod read;
#[cfg(test)]
mod tests;
mod zym;

pub use dpm::Dpm;
pub use iqm::Iqm;
pub use md2::Md2;
pub use md3::{Md3, Md3Mesh, Md3Vertex, Tag};
pub use mdl::{ByteVertex, Mdl, Skin as MdlSkin};
pub use psk::Psk;
pub use zym::Zym;

use std::borrow::Cow;

use dp_math::matrix::{BonePose, Matrix, Vec4, pack};
use dp_math::vector::{self, Transform, Vec3, concat, dot, normalize_once};

use crate::skeletal::Weights;
use crate::triangles::Triangle;

/// Which name comes in the middle of a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Subject {
    /// None. All is in the text after it.
    Nothing,
    /// The name of the model.
    Model,
    /// The name of the file with its animations.
    Animations,
}

/// Why a model can't be loaded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// What to print before the name.
    pub before: &'static str,
    /// Whose name.
    pub subject: Subject,
    /// What to print after it.
    pub after: String,
    /// Whether this only leaves the model empty, instead of ending the game.
    pub harmless: bool,
}

impl Problem {
    pub(crate) fn new(subject: Subject, after: impl Into<String>) -> Self {
        Self {
            before: "",
            subject,
            after: after.into(),
            harmless: false,
        }
    }

    /// A message without a name.
    pub fn plain(text: impl Into<String>) -> Self {
        Self::new(Subject::Nothing, text)
    }

    /// A message that starts with the name of the model.
    fn model(after: impl Into<String>) -> Self {
        Self::new(Subject::Model, after)
    }

    /// The same, but the game goes on.
    fn harmless(after: impl Into<String>) -> Self {
        Self {
            harmless: true,
            ..Self::model(after)
        }
    }

    /// Something that the file mentions isn't in it.
    pub fn damaged() -> Self {
        Self::model(" is damaged")
    }
}

/// Prints a warning, which starts with a name.
pub type Warn<'a> = &'a mut dyn FnMut(Subject, &str);

/// A number in the manner of `%f`.
pub fn fixed(x: f32) -> String {
    let sign = if x.is_sign_negative() { "-" } else { "" };
    if x.is_nan() {
        format!("{sign}nan")
    } else if x.is_infinite() {
        format!("{sign}inf")
    } else {
        format!("{x:.6}")
    }
}

/// A bone.
#[derive(Clone, Copy, Debug)]
pub struct Bone<'a> {
    /// Its name.
    pub name: &'a [u8],
    /// What the file says about it.
    pub flags: i32,
    /// The number of the bone it is attached to, which is lower than its own. Negative if there is
    /// none.
    pub parent: i32,
}

impl Bone<'_> {
    fn parent(&self) -> Option<usize> {
        usize::try_from(self.parent).ok()
    }
}

/// Checks that the parents of bones come before them.
fn check_bones(bones: &[Bone]) -> Result<(), Problem> {
    let wrong = |(i, bone): (usize, &Bone)| bone.parent().is_some_and(|parent| parent >= i);
    match bones.iter().enumerate().position(wrong) {
        Some(i) => Err(Problem::model(format!(" bone[{i}].parent >= {i}"))),
        None => Ok(()),
    }
}

/// An animation.
#[derive(Clone, Debug)]
pub struct Scene<'a> {
    /// Its name.
    pub name: Cow<'a, [u8]>,
    /// The first frame.
    pub first_frame: i32,
    /// The number of frames.
    pub frame_count: i32,
    /// Whether it starts again at its end.
    pub loops: bool,
    /// Frames per second.
    pub frame_rate: f32,
}

impl<'a> Scene<'a> {
    /// A frame that is an animation of its own.
    fn frame(name: impl Into<Cow<'a, [u8]>>, frame: usize) -> Self {
        Self {
            name: name.into(),
            first_frame: frame as i32,
            frame_count: 1,
            loops: true,
            frame_rate: 10.0,
        }
    }
}

/// A part of a model with one material.
#[derive(Clone, Copy, Debug)]
pub struct Surface<'a> {
    /// Its name.
    pub name: &'a [u8],
    /// The name of its material.
    pub material: &'a [u8],
    /// The first vertex, and how many there are.
    pub vertices: [i32; 2],
    /// The same for triangles.
    pub triangles: [i32; 2],
}

/// Checks that surfaces only use triangles and vertices that exist. If one has triangles without
/// vertices, they use its first one.
fn check_surfaces(surfaces: &[Surface], sizes: &Sizes) -> bool {
    let within = |[first, count]: [i32; 2], all: usize| {
        let range = usize::try_from(first).ok().zip(usize::try_from(count).ok());
        range.is_some_and(|(first, count)| count <= all && first <= all - count)
    };
    surfaces.iter().all(|surface| {
        within(surface.triangles, sizes.triangles)
            && within(surface.vertices, sizes.vertices)
            && (surface.triangles[1] == 0 || (surface.vertices[0] as usize) < sizes.vertices)
    })
}

/// Whether the numbers of all vertices and corners of triangles are possible in C.
fn fits(vertices: usize, triangles: usize) -> bool {
    vertices.max(triangles.saturating_mul(3)) <= i32::MAX as usize
}

/// Whether a list with something of `size` bytes for each of `count` parts of each frame isn't larger
/// than a model can be.
fn is_possible(count: usize, frames: usize, size: usize) -> bool {
    let all = count.checked_mul(frames).and_then(|x| x.checked_mul(size));
    all.is_some_and(|bytes| bytes <= i32::MAX as usize)
}

/// How large the lists of [`Parts`] are.
#[derive(Clone, Copy, Debug, Default)]
pub struct Sizes {
    /// The number of vertices.
    pub vertices: usize,
    /// The number of triangles.
    pub triangles: usize,
    /// The number of bones.
    pub bones: usize,
    /// The number of poses, each of which is for all bones.
    pub poses: usize,
    /// Whether vertices have colors.
    pub colors: bool,
    /// Whether vertices follow bones.
    pub weights: bool,
}

/// A model that moves with its bones.
#[derive(Clone, Debug)]
pub struct Skeletal<'a> {
    /// How much memory it needs.
    pub sizes: Sizes,
    /// All bones.
    pub bones: Vec<Bone<'a>>,
    /// All animations.
    pub scenes: Vec<Scene<'a>>,
    /// All parts.
    pub surfaces: Vec<Surface<'a>>,
    /// Positions in poses are multiples of this.
    pub pose_scale: f32,
    /// Whether the file has normals, and also the directions of the texture's axes.
    pub normals: bool,
    /// See `normals`.
    pub tangents: bool,
    /// How much space all frames need, if the file says so.
    pub bounds: Option<FrameBounds>,
}

impl Skeletal<'_> {
    /// The inverse of [`pose_scale`](Self::pose_scale).
    pub fn inverse_scale(&self) -> f32 {
        1.0 / self.pose_scale
    }
}

/// How much space the frames of a model need.
#[derive(Clone, Copy, Debug, Default)]
pub struct FrameBounds {
    /// The lowest corner of the box around it.
    pub mins: Vec3,
    /// The highest corner.
    pub maxs: Vec3,
    /// The distance from the vertical axis.
    pub yaw_radius: f32,
    /// The distance from the center.
    pub radius: f32,
}

/// The memory for a model that moves with its bones, as large as [`Sizes`] says and all zero.
#[derive(Debug)]
pub struct Parts<'a> {
    /// For each vertex: where it is.
    pub positions: &'a mut [Vec3],
    /// Its normal.
    pub normals: &'a mut [Vec3],
    /// The directions of the texture's axes there.
    pub tangents: [&'a mut [Vec3]; 2],
    /// Where it is on the texture.
    pub texcoords: &'a mut [[f32; 2]],
    /// Its color.
    pub colors: &'a mut [[f32; 4]],
    /// The bone that it follows, or, counted from the number of bones, the combination of them.
    pub blends: &'a mut [u16],
    /// Four bones, and how much it follows each.
    pub influences: [&'a mut [[u8; 4]]; 2],
    /// For each bone, the opposite of its transform in the base pose.
    pub inverses: &'a mut [Transform],
    /// All triangles.
    pub elements: &'a mut [Triangle],
    /// For each frame the poses of all bones.
    pub poses: &'a mut [BonePose],
}

/// A file with a model that moves with its bones.
pub trait SkeletalFile {
    /// What is in it, except for the large lists.
    fn contents(&self) -> &Skeletal<'_>;

    /// Reads the large lists. Returns the combinations of bones.
    fn read(&self, parts: &mut Parts) -> Vec<Weights>;
}

/// Finds the same combination of bones again.
#[derive(Debug)]
struct Combinations {
    bones: usize,
    list: Vec<Weights>,
}

impl Combinations {
    fn new(bones: usize) -> Self {
        Self {
            bones,
            list: Vec::new(),
        }
    }

    /// What a vertex follows, as for [`Parts::blends`].
    fn add(&mut self, weights: Weights) -> u16 {
        if weights.influences[1] == 0 {
            return u16::from(weights.bones[0]);
        }
        let same = |known: &Weights| {
            (known.bones, known.influences) == (weights.bones, weights.influences)
        };
        let place = self.list.iter().position(same).unwrap_or_else(|| {
            self.list.push(weights);
            self.list.len() - 1
        });
        // Only as many as this has bits can be told apart.
        (self.bones + place) as u16
    }

    /// The same for bones whose influences don't have to add up to 1. The first ones have the
    /// largest.
    fn add_floats(&mut self, bones: [usize; 4], influences: [f32; 4]) -> u16 {
        if influences[1] == 0.0 {
            return bones[0] as u16;
        }
        let scale = 255.0 / influences.iter().fold(0.0, |sum, x| sum + x);
        let mut weights = Weights {
            bones: bones.map(|bone| bone as u8),
            influences: influences.map(|x| to_byte(x * scale)),
        };
        let mut total: i32 = weights.influences.iter().map(|&x| i32::from(x)).sum();
        // Rounding changed the sum. Spread the difference.
        while total != 255 {
            for influence in &mut weights.influences {
                if total > 255 && *influence > 0 {
                    *influence -= 1;
                    total -= 1;
                } else if total < 255 && *influence < 255 {
                    *influence += 1;
                    total += 1;
                }
            }
        }
        self.add(weights)
    }
}

/// The four bones that a vertex follows most.
#[derive(Clone, Copy, Debug, Default)]
struct Strongest {
    bones: [usize; 4],
    influences: [f32; 4],
}

impl Strongest {
    /// Puts a bone before the ones that have less influence.
    fn add(&mut self, bone: usize, influence: f32) {
        if let Some(place) = self.influences.iter().position(|&x| x < influence) {
            self.influences[place..].rotate_right(1);
            self.bones[place..].rotate_right(1);
            (self.influences[place], self.bones[place]) = (influence, bone);
        }
    }

    /// Stores it for a vertex.
    fn store(self, vertex: usize, combinations: &mut Combinations, parts: &mut Parts) {
        parts.blends[vertex] = combinations.add_floats(self.bones, self.influences);
        let [bones, influences] = &mut parts.influences;
        bones[vertex] = self.bones.map(|bone| bone as u8);
        influences[vertex] = self.influences.map(|x| to_byte(x * 255.0));
    }
}

/// Conversion to 8 bits as on x86, see [`pack`].
fn to_byte(x: f32) -> u8 {
    match x as i32 {
        i32::MAX => 0,
        x => x as u8,
    }
}

/// The larger one, or the second if one isn't a number, as in the macro `max`.
fn larger(a: f32, b: f32) -> f32 {
    if a > b { a } else { b }
}

/// The scale with which positions fit in 16 bits, from the largest number in them.
fn scale_for(largest: f32) -> f32 {
    largest / 32767.0
}

/// A pose from a position, already divided by the scale, and a rotation.
fn pose([x, y, z]: Vec3, rotation: Vec4) -> BonePose {
    let [a, b, c, d] = rotation.map(|x| 32767.0 * x);
    [x, y, z, a, b, c, d].map(pack)
}

/// The fourth part of a rotation of which only the others are known.
fn with_fourth([x, y, z]: Vec3) -> Vec4 {
    let square = 1.0 - (x * x + y * y + z * z);
    [x, y, z, if square > 0.0 { -square.sqrt() } else { 0.0 }]
}

/// A rotation with length 1 whose fourth part isn't positive.
fn normalize_rotation(mut rotation: Vec4) -> Vec4 {
    if rotation[3] > 0.0 {
        rotation = rotation.map(|x| -x);
    }
    let [x, y, z, w] = rotation;
    let mut scale = x * x + y * y + z * z + w * w;
    if scale != 0.0 {
        scale = (1.0 / f64::from(scale).sqrt()) as f32;
    }
    rotation.map(|x| x * scale)
}

fn rows(Matrix([x, y, z, _]): Matrix) -> Transform {
    [x, y, z]
}

/// The opposites of the bones' transforms, from the transform of each in relation to its parent.
fn invert_all(bones: &[Bone], locals: impl Iterator<Item = Matrix>, inverses: &mut [Transform]) {
    let mut all: Vec<Matrix> = Vec::with_capacity(bones.len());
    for ((bone, local), inverse) in bones.iter().zip(locals).zip(inverses) {
        let whole = match bone.parent() {
            Some(parent) => all[parent].concat(&local),
            None => local,
        };
        *inverse = rows(whole.simple_inverse());
        all.push(whole);
    }
}

/// The poses of a file that has transforms for them.
struct TransformPoses<'a, const BIG: bool> {
    /// For each frame.
    frames: Vec<read::Table<'a, 48, BIG>>,
    /// Positions of bones with a parent are multiplied by this.
    scale: f32,
    /// See [`Skeletal::pose_scale`].
    pose_scale: f32,
}

fn transform<const BIG: bool>(record: read::Record<48, BIG>) -> Transform {
    std::array::from_fn(|row| record.floats(row * 16))
}

impl<'a, const BIG: bool> TransformPoses<'a, BIG> {
    /// There must be a frame with a bone.
    fn new(frames: Vec<read::Table<'a, 48, BIG>>) -> Option<Self> {
        let [x, y, z, _] = transform(frames.first()?.get(0)?)[0];
        // C code took the largest of all numbers instead of only the positions.
        let all = frames.iter().flat_map(|frame| frame.iter());
        let all = all.flat_map(|record| record.floats::<12>(0));
        let largest = all.fold(0.0, |largest, x| larger(largest, x.abs()));
        Some(Self {
            frames,
            // For files from old programs.
            scale: f64::from(dot([x, y, z], [x, y, z])).sqrt() as f32,
            pose_scale: scale_for(largest),
        })
    }

    /// Converts all poses.
    fn read(&self, bones: &[Bone], poses: &mut [BonePose]) {
        let inverse_scale = 1.0 / self.pose_scale;
        let records = self
            .frames
            .iter()
            .flat_map(|frame| bones.iter().zip(frame.iter()));
        for ((bone, record), out) in records.zip(poses) {
            let rows = transform(record).map(|[x, y, z, mut origin]| {
                if bone.parent().is_some() {
                    origin *= self.scale;
                }
                let [x, y, z] = normalize_once([x, y, z]);
                [x, y, z, origin]
            });
            *out = Matrix::from_rows(rows).to_bone_pose(inverse_scale);
        }
    }

    /// The transforms of all bones in the first frame.
    fn first(&self, bones: &[Bone]) -> Vec<Transform> {
        let mut all: Vec<Transform> = Vec::with_capacity(bones.len());
        let records = self.frames.iter().take(1).flat_map(|frame| frame.iter());
        for (bone, record) in bones.iter().zip(records) {
            let local = transform(record);
            all.push(match bone.parent() {
                Some(parent) => concat(&all[parent], &local),
                None => local,
            });
        }
        all
    }
}

/// The opposites of the transforms in the first pose.
fn invert_first_pose(bones: &[Bone], scale: f32, poses: &[BonePose], inverses: &mut [Transform]) {
    let locals = poses
        .iter()
        .map(|&pose| Matrix::from_bone_pose(pose, scale));
    invert_all(bones, locals, inverses);
}

/// Finds how much space vertices need, in several steps.
#[derive(Clone, Copy, Debug, Default)]
pub struct Extent {
    corners: Option<(Vec3, Vec3)>,
    /// Squares of the distances from the vertical axis and the center.
    squares: [f32; 2],
}

impl Extent {
    /// Adds the vertices of a frame.
    pub fn add(&mut self, vertices: &[Vec3]) {
        let Some(&first) = vertices.first() else {
            return;
        };
        let (mut mins, mut maxs) = self.corners.unwrap_or((first, first));
        let [mut yaw, mut all] = self.squares;
        for v in vertices {
            for axis in 0..3 {
                let x = v[axis];
                mins[axis] = if mins[axis] > x { x } else { mins[axis] };
                maxs[axis] = if maxs[axis] < x { x } else { maxs[axis] };
            }
            let flat = v[0] * v[0] + v[1] * v[1];
            let square = flat + v[2] * v[2];
            yaw = if yaw < flat { flat } else { yaw };
            all = if all < square { square } else { all };
        }
        self.corners = Some((mins, maxs));
        self.squares = [yaw, all];
    }

    /// The result.
    pub fn finish(self) -> FrameBounds {
        let (mins, maxs) = self.corners.unwrap_or_default();
        let [yaw_radius, radius] = self.squares.map(f32::sqrt);
        FrameBounds {
            mins,
            maxs,
            yaw_radius,
            radius,
        }
    }
}

/// The third direction for a normal and the first axis of the texture.
fn bitangent(normal: Vec3, tangent: Vec3, mirrored: bool) -> Vec3 {
    if mirrored {
        vector::cross(tangent, normal)
    } else {
        vector::cross(normal, tangent)
    }
}
