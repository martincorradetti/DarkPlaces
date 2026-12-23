//! What the two C files for models with bones have in common. They did the same in
//! different ways, one of them with SSE instructions.

use core::ffi::{c_int, c_void};
use core::iter;
use core::mem::MaybeUninit;
use core::ptr;

use dp_math::matrix::Matrix;
use dp_math::vector::Vec3;
use dp_model::skeletal::{
    Columns, REST, Weights, blend, move_points, transforms, turn_vectors, work_size,
};

use crate::engine::{
    Mod_Skeletal_AnimateVertices_AllocBuffers, r_skeletal_debugbone, r_skeletal_debugbonecomponent,
    r_skeletal_debugbonevalue, r_skeletal_debugtranslatex, r_skeletal_debugtranslatey,
    r_skeletal_debugtranslatez,
};
use crate::model::Model;
use crate::raw::{length, slice, slice_mut};

/// The number of `frameblend_t` that belong together.
const MAX_FRAMEBLENDS: usize = 8;

/// `frameblend_t`: a frame, and its share in the pose. The first one without any
/// ends the list.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FrameBlend {
    /// The number of the frame.
    pub frame: c_int,
    /// Its share.
    pub share: f32,
}

/// `skeleton_t`: a pose made by a game.
#[repr(C)]
#[derive(Debug)]
pub struct Skeleton {
    /// The model it was made for.
    pub model: *const c_void,
    /// The transform of each bone in relation to its parent, or null.
    pub transforms: *const Matrix,
}

/// Changes to a transform for tests, which the user asks for.
struct Debug {
    bone: c_int,
    component: usize,
    value: f32,
    scale: Vec3,
}

impl Debug {
    fn new() -> Self {
        // SAFETY: the engine only changes settings while nothing else uses them.
        unsafe {
            Self {
                bone: r_skeletal_debugbone.integer,
                component: r_skeletal_debugbonecomponent.integer.rem_euclid(12) as usize,
                value: r_skeletal_debugbonevalue.value,
                scale: [
                    r_skeletal_debugtranslatex.value,
                    r_skeletal_debugtranslatey.value,
                    r_skeletal_debugtranslatez.value,
                ],
            }
        }
    }

    fn apply(&self, bone: usize, transform: &mut [[f32; 4]; 3]) {
        if usize::try_from(self.bone) == Ok(bone) {
            transform.as_flattened_mut()[self.component] += self.value;
        }
        for (row, scale) in transform.iter_mut().zip(self.scale) {
            row[3] *= scale;
        }
    }
}

/// Writes up to `count` values.
///
/// # Safety
///
/// There must be room for them, which nothing else uses. It doesn't need to be
/// initialized.
unsafe fn write(to: *mut Vec3, count: usize, values: impl Iterator<Item = Vec3>) {
    // SAFETY: the caller guarantees this.
    let to: &mut [MaybeUninit<Vec3>] = unsafe { slice_mut(to.cast(), count) };
    for (to, value) in iter::zip(to, values) {
        to.write(value);
    }
}

/// Moves the vertices of a model, and turns their normals and the directions of
/// the texture's axes, as a skeleton or a mixture of frames says. What isn't
/// needed is null.
///
/// # Safety
///
/// `model` must be completely loaded and have bones. `frames` must be
/// [`MAX_FRAMEBLENDS`] long. `skeleton` must be null or have a transform for each
/// bone. The rest must be null or have room for all vertices, and not overlap
/// anything else.
pub unsafe fn animate(
    model: *const Model,
    frames: *const FrameBlend,
    skeleton: *const Skeleton,
    positions: *mut Vec3,
    normals: *mut Vec3,
    [s_axes, t_axes]: [*mut Vec3; 2],
) {
    // SAFETY: the caller guarantees that these belong together. The memory for the
    // transforms is large enough and has been cleared once, and nothing else uses it
    // meanwhile.
    unsafe {
        let model = &*model;
        let mesh = &model.mesh;
        let bone_count = length(model.bone_count);
        let bones = slice(model.bones, bone_count);
        let inverses = slice(model.base_pose_inverse, bone_count);
        let combinations: &[Weights] = slice(mesh.blend_weights.cast(), length(mesh.blend_count));
        let size = work_size(bone_count, combinations.len());
        let work = Mod_Skeletal_AnimateVertices_AllocBuffers(size * size_of::<Columns>());
        let work = slice_mut(work.cast(), size);

        let parents = bones.iter().map(|bone| usize::try_from(bone.parent).ok());
        let skeleton = skeleton.as_ref().map_or(ptr::null(), |s| s.transforms);
        let transforms = if skeleton.is_null() {
            let poses = slice(model.poses, length(model.pose_count) * bone_count);
            let [first, others @ ..] = &*frames.cast::<[FrameBlend; MAX_FRAMEBLENDS]>();
            let count = others.iter().take_while(|frame| frame.share > 0.0).count();
            let others = &others[..count];
            let debug = Debug::new();
            let bones = parents.enumerate().map(|(bone, parent)| {
                // Files can name frames that don't exist.
                let pose = |frame: &FrameBlend| {
                    let pose = poses.get(length(frame.frame) * bone_count + bone);
                    (pose.unwrap_or(&REST), frame.share)
                };
                let mut local = blend(pose(first), others.iter().map(pose), model.pose_scale);
                debug.apply(bone, &mut local);
                (parent, local)
            });
            transforms(bones, inverses, combinations, work)
        } else {
            let locals = slice(skeleton, bone_count).iter();
            let locals = locals.map(|&Matrix([x, y, z, _])| [x, y, z]);
            transforms(iter::zip(parents, locals), inverses, combinations, work)
        };

        let count = length(mesh.vertex_count);
        let which = slice(mesh.blends, count);
        if !positions.is_null() {
            let from = slice(mesh.vertices.cast(), count);
            write(positions, count, move_points(transforms, which, from));
        }
        let [s_from, t_from] = mesh.tangents;
        for (from, to) in [(mesh.normals, normals), (s_from, s_axes), (t_from, t_axes)] {
            if !to.is_null() {
                let from = slice(from.cast(), count);
                write(to, count, turn_vectors(transforms, which, from));
            }
        }
    }
}
