//! Mixtures of frames, and skeletons that games make, as transforms of a model's bones.

use core::ffi::c_int;

use dp_math::matrix::{BonePose, Matrix};
use dp_math::vector::{Transform, Vec3};
use dp_model::skeletal::{REST, blend};

use crate::engine::{
    r_skeletal_debugbone, r_skeletal_debugbonecomponent, r_skeletal_debugbonevalue,
    r_skeletal_debugtranslatex, r_skeletal_debugtranslatey, r_skeletal_debugtranslatez,
};
use crate::model::Model;
use crate::raw::{length, slice};

/// The number of `frameblend_t` that belong together.
pub(crate) const MAX_FRAMEBLENDS: usize = 8;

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
pub(crate) struct Debug {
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

/// The transform of each bone in relation to its parent.
pub(crate) enum Locals<'a> {
    /// From a mixture of frames.
    Frames {
        poses: &'a [BonePose],
        bone_count: usize,
        first: FrameBlend,
        others: &'a [FrameBlend],
        scale: f32,
        debug: Debug,
    },
    /// From a game.
    Skeleton(&'a [Matrix]),
}

impl<'a> Locals<'a> {
    /// # Safety
    ///
    /// The model must be completely loaded. `frames` must be [`MAX_FRAMEBLENDS`] long. `skeleton`
    /// must be null or have a transform for each bone of the model that it was made for. Nothing may
    /// change them while this is in use.
    pub(crate) unsafe fn new(
        model: &'a Model,
        frames: *const FrameBlend,
        skeleton: *const Skeleton,
    ) -> Self {
        // SAFETY: the caller guarantees this.
        unsafe {
            if let Some(skeleton) = skeleton.as_ref().filter(|x| !x.transforms.is_null()) {
                let known = skeleton.model.as_ref();
                let known = known.map_or(0, |model| length(model.bone_count));
                return Self::Skeleton(slice(skeleton.transforms, known));
            }
            let bone_count = length(model.bone_count);
            let [first, others @ ..] = &*frames.cast::<[FrameBlend; MAX_FRAMEBLENDS]>();
            let count = others.iter().take_while(|frame| frame.share > 0.0).count();
            Self::Frames {
                poses: slice(model.poses, length(model.pose_count) * bone_count),
                bone_count,
                first: *first,
                others: &others[..count],
                scale: model.pose_scale,
                debug: Debug::new(),
            }
        }
    }

    /// The transform of a bone.
    pub(crate) fn get(&self, bone: usize) -> Transform {
        match self {
            Self::Frames {
                poses,
                bone_count,
                first,
                others,
                scale,
                debug,
            } => {
                // Files can name frames that don't exist.
                let pose = |frame: &FrameBlend| {
                    let pose = poses.get(length(frame.frame) * bone_count + bone);
                    (pose.unwrap_or(&REST), frame.share)
                };
                let mut local = blend(pose(first), others.iter().map(pose), *scale);
                debug.apply(bone, &mut local);
                local
            }
            // Bones that the skeleton doesn't have stay where they are.
            Self::Skeleton(transforms) => {
                let Matrix([x, y, z, _]) = transforms.get(bone).unwrap_or(&Matrix::IDENTITY);
                [*x, *y, *z]
            }
        }
    }
}
