//! Random models with bones.

use core::ffi::c_int;

use dp_ffi::mod_skeletal_animatevertices_generic::FrameBlend;
use dp_ffi::model::{Bone, Model};
use dp_math::matrix::Matrix;
use dp_model::skeletal::Weights;

use crate::Rng;
use crate::portals::oracle_model_size;

/// How many frames a pose can be a mixture of.
pub const MAX_BLENDS: usize = 8;

/// A model whose vertices follow bones.
pub struct Rig {
    /// The parents are what matters about them.
    pub bones: Vec<Bone>,
    /// How many vertices there are.
    pub vertices: usize,
    /// How many frames there are.
    pub frames: usize,
    inverses: Vec<[[f32; 4]; 3]>,
    poses: Vec<[i16; 7]>,
    weights: Vec<Weights>,
    which: Vec<u16>,
    /// Positions, normals, and the axes of the texture.
    attributes: [Vec<[f32; 3]>; 4],
    /// Large enough for a `model_t`.
    memory: Vec<u64>,
}

fn numbers<const N: usize>(rng: &mut Rng, scale: f64) -> [f32; N] {
    std::array::from_fn(|_| (rng.signed() * scale) as f32)
}

impl Rig {
    /// Makes a model with at least one bone.
    pub fn new(rng: &mut Rng, bones: usize, vertices: usize, combinations: usize) -> Self {
        let frames = 5;
        let mut rig = Self {
            bones: Vec::new(),
            vertices,
            frames,
            inverses: Vec::new(),
            poses: Vec::new(),
            weights: Vec::new(),
            which: Vec::new(),
            attributes: [(); 4].map(|()| (0..vertices).map(|_| numbers(rng, 50.0)).collect()),
            // SAFETY: only returns a number.
            memory: vec![0; unsafe { oracle_model_size() }.div_ceil(8)],
        };
        for i in 0..bones {
            // SAFETY: a structure of numbers.
            let mut bone: Bone = unsafe { core::mem::zeroed() };
            // Mostly chains, and some with no parent.
            bone.parent = match rng.below(8) {
                0 => -1,
                1 => rng.below(i + 1) as c_int - 1,
                _ => i as c_int - 1,
            };
            rig.bones.push(bone);
            let Matrix([x, y, z, _]) = transform(rng);
            rig.inverses.push([x, y, z]);
        }
        for _ in 0..frames * bones {
            let [x, y, z]: [f32; 3] = numbers(rng, 32767.0);
            let q: [f32; 4] = numbers(rng, 1.0);
            let length = q.iter().map(|x| x * x).sum::<f32>().sqrt();
            let [a, b, c, d] = q.map(|x| x / length * 32767.0);
            rig.poses.push([x, y, z, a, b, c, d].map(|x| x as i16));
        }
        for _ in 0..combinations {
            let mut influences = [0; 4];
            let count = 1 + rng.below(4);
            for influence in &mut influences[..count] {
                *influence = rng.bits() as u8;
            }
            // Not in use after a zero.
            influences[3] = rng.bits() as u8;
            rig.weights.push(Weights {
                bones: std::array::from_fn(|_| rng.below(bones) as u8),
                influences,
            });
        }
        rig.which = (0..vertices)
            .map(|_| rng.below(bones + combinations) as u16)
            .collect();

        // SAFETY: there is room for a model, for which all zeros are valid.
        let model = unsafe { &mut *rig.memory.as_mut_ptr().cast::<Model>() };
        model.bone_count = bones as c_int;
        model.bones = rig.bones.as_ptr();
        model.pose_scale = 0.01;
        model.pose_count = frames as c_int;
        model.poses = rig.poses.as_ptr();
        model.base_pose_inverse = rig.inverses.as_ptr();
        let [positions, normals, s, t] = &rig.attributes;
        model.mesh.vertex_count = vertices as c_int;
        model.mesh.vertices = positions.as_ptr().cast();
        model.mesh.normals = normals.as_ptr().cast();
        model.mesh.tangents = [s.as_ptr().cast(), t.as_ptr().cast()];
        model.mesh.blend_weights = rig.weights.as_ptr().cast();
        model.mesh.blend_count = combinations as c_int;
        model.mesh.blends = rig.which.as_ptr();
        rig
    }

    /// The model as the engine passes it.
    pub fn model(&self) -> *const Model {
        self.memory.as_ptr().cast()
    }

    /// A mixture of up to `count` frames.
    pub fn mixture(&self, rng: &mut Rng, count: usize) -> [FrameBlend; MAX_BLENDS] {
        std::array::from_fn(|i| FrameBlend {
            frame: rng.below(self.frames) as c_int,
            share: if i < count {
                rng.signed().abs() as f32 + 0.001
            } else {
                0.0
            },
        })
    }

    /// A transform for each bone.
    pub fn skeleton(&self, rng: &mut Rng) -> Vec<Matrix> {
        self.bones.iter().map(|_| transform(rng)).collect()
    }
}

/// Not only turns, but also changes the size.
fn transform(rng: &mut Rng) -> Matrix {
    Matrix::from_rows(std::array::from_fn(|_| {
        let [x, y, z] = numbers(rng, 1.0);
        let [w] = numbers(rng, 30.0);
        [x, y, z, w]
    }))
}
