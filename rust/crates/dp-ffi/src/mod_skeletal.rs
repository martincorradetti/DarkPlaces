//! What the two C files for models with bones have in common. They did the same in
//! different ways, one of them with SSE instructions.

use core::ffi::c_int;
use core::iter;
use core::ptr;

use dp_math::matrix::Matrix;
use dp_math::vector::Vec3;
use dp_model::skeletal::{Columns, REST, Weights, blend, transforms, work_size};

use crate::engine::{
    Mod_Skeletal_AnimateVertices_AllocBuffers, r_skeletal_debugbone, r_skeletal_debugbonecomponent,
    r_skeletal_debugbonevalue, r_skeletal_debugtranslatex, r_skeletal_debugtranslatey,
    r_skeletal_debugtranslatez,
};
use crate::lanes::Lanes;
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
    pub model: *const Model,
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

/// Something about each vertex, before and after the animation.
type Attribute = (*const Vec3, *mut Vec3);

/// Transforms the attributes of vertex `i`: a position, if there is one, and `N`
/// directions. To do several at once is faster than one after the other.
///
/// This reads and stores a fourth number too, and the next vertex goes over it. The
/// last one has no room for that and needs `LAST`.
///
/// # Safety
///
/// Each attribute must have this vertex, and room for it, which nothing else uses
/// and which doesn't need to be initialized. Unless it is `LAST`, another vertex
/// must follow.
#[inline(always)]
unsafe fn transform<const N: usize, const LAST: bool>(
    transform: &Columns,
    i: usize,
    point: Option<Attribute>,
    vectors: [Attribute; N],
) {
    // SAFETY: the caller guarantees that there are three numbers for the last vertex,
    // and four for the others.
    unsafe {
        let [x_axis, y_axis, z_axis, origin] = &transform.0;
        let turn = |from: *const Vec3| {
            let mut from = from.add(i).cast::<f32>();
            let buffer;
            if LAST {
                let [x, y, z] = from.cast::<Vec3>().read();
                buffer = [x, y, z, 0.0];
                from = buffer.as_ptr();
            }
            let [x, y, z] = Lanes::load(from).spread();
            x * Lanes::load(x_axis.as_ptr())
                + y * Lanes::load(y_axis.as_ptr())
                + z * Lanes::load(z_axis.as_ptr())
        };
        let store = |to: *mut Vec3, v: Lanes| {
            let to = to.add(i);
            if LAST {
                let mut buffer = [0.0; 4];
                v.store(buffer.as_mut_ptr());
                let [x, y, z, _] = buffer;
                to.write([x, y, z]);
            } else {
                v.store(to.cast());
            }
        };
        if let Some((from, to)) = point {
            store(to, turn(from) + Lanes::load(origin.as_ptr()));
        }
        for (from, to) in vectors {
            store(to, turn(from));
        }
    }
}

/// Does this for all vertices, each with the one of the transforms that `which`
/// names.
///
/// # Safety
///
/// Each attribute must have as many vertices as `which`, and room for as many, which
/// nothing else uses and which doesn't need to be initialized.
unsafe fn transform_all<const N: usize>(
    transforms: &[Columns],
    which: &[u16],
    points: Option<Attribute>,
    vectors: [Attribute; N],
) {
    let Some((&last, others)) = which.split_last() else {
        return;
    };
    for (i, &which) in others.iter().enumerate() {
        // SAFETY: the caller guarantees all vertices, and another one follows.
        unsafe { transform::<N, false>(&transforms[usize::from(which)], i, points, vectors) };
    }
    let last = &transforms[usize::from(last)];
    // SAFETY: as above, and this is the last one.
    unsafe { transform::<N, true>(last, others.len(), points, vectors) };
}

/// Moves the vertices of a model, and turns their normals and the directions of
/// the texture's axes, as a skeleton or a mixture of frames says. What isn't
/// needed is null.
///
/// # Safety
///
/// `model` must be completely loaded and have bones. `frames` must be
/// [`MAX_FRAMEBLENDS`] long. `skeleton` must be null or have a transform for each
/// bone of the model that it was made for. The rest must be null or have room for all vertices, and not overlap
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
        let skeleton = skeleton.as_ref();
        let made_for = skeleton.and_then(|skeleton| skeleton.model.as_ref());
        let skeleton = skeleton.map_or(ptr::null(), |skeleton| skeleton.transforms);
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
            // A server can send a skeleton for another model. C reads behind its end then
            // (see `KNOWN_BUGS.md`).
            let known = made_for.map_or(0, |model| length(model.bone_count));
            let locals = slice(skeleton, known).iter();
            let locals = locals.chain(iter::repeat(&Matrix::IDENTITY));
            let locals = locals.map(|&Matrix([x, y, z, _])| [x, y, z]);
            transforms(iter::zip(parents, locals), inverses, combinations, work)
        };

        let count = length(mesh.vertex_count);
        let which = slice(mesh.blends, count);
        let points = (mesh.vertices.cast(), positions);
        let normals = (mesh.normals.cast(), normals);
        let [s_from, t_from] = mesh.tangents;
        let axes = [(s_from.cast(), s_axes), (t_from.cast(), t_axes)];
        let wanted = |attribute: &Attribute| !attribute.1.is_null();

        // The common combinations at once, and the rest one by one.
        if wanted(&points) && wanted(&normals) && axes.iter().all(wanted) {
            transform_all(transforms, which, Some(points), [normals, axes[0], axes[1]]);
            return;
        }
        if wanted(&points) && wanted(&normals) {
            transform_all(transforms, which, Some(points), [normals]);
        } else if wanted(&points) {
            transform_all(transforms, which, Some(points), []);
        } else if wanted(&normals) {
            transform_all(transforms, which, None, [normals]);
        }
        for axis in axes.into_iter().filter(wanted) {
            transform_all(transforms, which, None, [axis]);
        }
    }
}
