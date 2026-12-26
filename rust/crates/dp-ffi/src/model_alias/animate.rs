//! Moves vertices, and finds the transforms of bones and tags.

use core::cell::UnsafeCell;
use core::ffi::{CStr, c_char, c_int, c_uint, c_void};
use core::ptr;
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicUsize, Ordering::Relaxed};

use dp_math::matrix::Matrix;
use dp_math::vector::{Transform, Vec3, concat};
use dp_model::skeletal::REST;

use super::{FILE, mod_alias_supporttagscale};
use crate::engine::{self, OwnSetting, Setting, zonemempool};
use crate::model::{Model, Tag};
use crate::poses::{FrameBlend, Locals, MAX_FRAMEBLENDS, Skeleton};
use crate::raw::{length, slice};

/// The number of normals in Quake models.
const NORMALS: usize = 162;

/// More than one turn, so that a cosine is 64 places further.
const TABLE: usize = 320;

/// A table that is filled at the start.
#[repr(transparent)]
#[derive(Debug)]
pub struct Table(UnsafeCell<[f32; TABLE]>);

// SAFETY: it only changes at the start, when there are no other threads.
unsafe impl Sync for Table {}

/// The sine of angles, of which 256 are a full turn.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub static mod_md3_sin: Table = Table(UnsafeCell::new([0.0; TABLE]));

/// Fills [`mod_md3_sin`].
pub(super) fn prepare_table() {
    let table: [f32; TABLE] = core::array::from_fn(|i| {
        let angle = i as f64 * core::f64::consts::PI * 2.0 / 256.0;
        angle.sin() as f32
    });
    // SAFETY: the engine is starting, so nothing else uses it.
    unsafe { mod_md3_sin.0.get().write(table) };
}

unsafe extern "C" {
    static m_bytenormals: [Vec3; NORMALS];

    fn Mod_Skeletal_AnimateVertices_Generic(
        model: *const Model,
        frameblend: *const FrameBlend,
        skeleton: *const Skeleton,
        vertex3f: *mut Vec3,
        normal3f: *mut Vec3,
        svector3f: *mut Vec3,
        tvector3f: *mut Vec3,
    );
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
unsafe extern "C" {
    fn Mod_Skeletal_AnimateVertices_SSE(
        model: *const Model,
        frameblend: *const FrameBlend,
        skeleton: *const Skeleton,
        vertex3f: *mut Vec3,
        normal3f: *mut Vec3,
        svector3f: *mut Vec3,
        tvector3f: *mut Vec3,
    );
    fn Sys_HaveSSE() -> bool;
}

/// Whether the processor has SSE instructions, so that `r_skeletal_use_sse` exists.
static HAS_SSE: AtomicBool = AtomicBool::new(false);

/// See its description.
#[unsafe(no_mangle)]
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub static r_skeletal_use_sse: OwnSetting = OwnSetting::new(
    Setting::CLIENT,
    c"r_skeletal_use_sse",
    c"1",
    c"use SSE for skeletal model animation",
);

/// Finds out whether there are SSE instructions, and registers the setting for them.
pub(super) fn register_sse() -> bool {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    // SAFETY: this only looks at the processor and the arguments of the program.
    if unsafe { Sys_HaveSSE() } {
        HAS_SSE.store(true, Relaxed);
        r_skeletal_use_sse.register();
    }
    HAS_SSE.load(Relaxed)
}

/// Memory for the transforms of bones, which is used again for the next model.
static WORK: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
static WORK_SIZE: AtomicUsize = AtomicUsize::new(0);

/// Frees the memory from [`Mod_Skeletal_AnimateVertices_AllocBuffers`].
///
/// # Safety
///
/// Nothing may use it any more. Only the main thread may call this.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_Skeletal_FreeBuffers() {
    WORK_SIZE.store(0, Relaxed);
    let work = WORK.swap(ptr::null_mut(), Relaxed);
    if !work.is_null() {
        // SAFETY: it is from this engine, and the caller guarantees the rest.
        unsafe { engine::free(work, FILE, line!()) };
    }
}

/// Memory for the transforms of a model's bones. The next call can free it.
///
/// # Safety
///
/// Nothing may use the memory from the last call any more. Only the main thread may call this.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn Mod_Skeletal_AnimateVertices_AllocBuffers(size: usize) -> *mut c_void {
    if WORK_SIZE.load(Relaxed) < size {
        // SAFETY: the caller guarantees this, and the pool exists as long as the engine runs.
        unsafe {
            Mod_Skeletal_FreeBuffers();
            WORK.store(engine::allocate(zonemempool, size, FILE, line!()), Relaxed);
        }
        WORK_SIZE.store(size, Relaxed);
    }
    WORK.load(Relaxed)
}

/// Finds where the bones of a model are, and how each moves vertices away from where they are in the
/// base pose. If `bones` is null, only the second is stored.
///
/// # Safety
///
/// `model` must be completely loaded. `frames` must have 8 elements. `skeleton` must be null, or its
/// transforms must be null or as many as its model has bones. The rest must have room for all bones.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn Mod_Skeletal_BuildTransforms(
    model: *const Model,
    frames: *const FrameBlend,
    skeleton: *const Skeleton,
    bones: *mut Transform,
    relative: *mut Transform,
) {
    // SAFETY: the caller guarantees this. Parents come before their children, so their place in
    // `bones` is already filled.
    unsafe {
        let model = &*model;
        let count = length(model.bone_count);
        let bones = if bones.is_null() {
            Mod_Skeletal_AnimateVertices_AllocBuffers(count * size_of::<Transform>()).cast()
        } else {
            bones
        };
        let locals = Locals::new(model, frames, skeleton);
        let inverses = slice(model.base_pose_inverse, count);
        for (i, bone) in slice(model.bones, count).iter().enumerate() {
            let mut whole = locals.get(i);
            if let Some(parent) = usize::try_from(bone.parent).ok().filter(|&x| x < i) {
                whole = concat(&bones.add(parent).read(), &whole);
            }
            bones.add(i).write(whole);
            relative.add(i).write(concat(&whole, &inverses[i]));
        }
    }
}

/// Moves the vertices of a model with its bones.
///
/// # Safety
///
/// `model` must be completely loaded. The rest is as for [`move_morphed`].
pub(super) unsafe extern "C" fn move_skeletal(
    model: *const Model,
    frames: *const FrameBlend,
    skeleton: *const Skeleton,
    positions: *mut Vec3,
    normals: *mut Vec3,
    tangents: *mut Vec3,
    bitangents: *mut Vec3,
) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let mesh = &(*model).mesh;
        let count = length(mesh.vertex_count);
        if count == 0 {
            return;
        }
        // Without a list of the bones that they follow, vertices stay where they are.
        if (*model).bone_count == 0 || mesh.blends.is_null() {
            let [s_axes, t_axes] = mesh.tangents;
            for (from, to) in [
                (mesh.vertices, positions),
                (mesh.normals, normals),
                (s_axes, tangents),
                (t_axes, bitangents),
            ] {
                if !to.is_null() {
                    ptr::copy_nonoverlapping(from.cast(), to, count);
                }
            }
            return;
        }
        let mut animate: super::Move = Mod_Skeletal_AnimateVertices_Generic;
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        if HAS_SSE.load(Relaxed) && r_skeletal_use_sse.integer() != 0 {
            animate = Mod_Skeletal_AnimateVertices_SSE;
        }
        animate(
            model, frames, skeleton, positions, normals, tangents, bitangents,
        );
    }
}

/// The frames that are mixed, up to the last that counts. C code also adds those without a share
/// between them.
fn used(frames: &[FrameBlend; MAX_FRAMEBLENDS]) -> &[FrameBlend] {
    let count = frames.iter().rposition(|frame| frame.share > 0.0);
    &frames[..count.map_or(0, |last| last + 1)]
}

/// The part of a list for a frame. Files and games can name frames that don't exist, which count as
/// the first one.
fn frame_of<T>(all: &[T], count: usize, frame: c_int) -> &[T] {
    let start = usize::try_from(frame)
        .ok()
        .and_then(|frame| frame.checked_mul(count));
    let found = start.and_then(|start| all.get(start..start.checked_add(count)?));
    found.or_else(|| all.get(..count)).unwrap_or(&[])
}

/// Stores the values for a frame, or adds them if it isn't the first one.
///
/// # Safety
///
/// There must be room for all values. If this isn't the first frame, there must be values already.
#[inline(always)]
unsafe fn mix(out: *mut Vec3, is_first: bool, values: impl Iterator<Item = Vec3>) {
    // SAFETY: the caller guarantees this.
    unsafe {
        if is_first {
            for (i, value) in values.enumerate() {
                out.add(i).write(value);
            }
        } else {
            for (i, value) in values.enumerate() {
                let old = out.add(i).read();
                out.add(i)
                    .write(core::array::from_fn(|axis| old[axis] + value[axis]));
            }
        }
    }
}

/// Mixes the frames of a model that has all vertices for each. `position` and `normal` make them from
/// a vertex, the number of the frame and its share.
///
/// # Safety
///
/// `frames` must have 8 elements. `out` must be null or have room for all vertices: for positions,
/// normals, and the directions of the texture's axes.
#[inline(always)]
unsafe fn move_morphed<T>(
    model: &Model,
    vertices: *const T,
    frames: *const FrameBlend,
    [positions, normals, tangents, bitangents]: [*mut Vec3; 4],
    position: impl Fn(&FrameBlend) -> [Vec3; 2],
    read: impl Fn(&T) -> Vec3,
    normal: impl Fn(&T) -> Vec3,
) {
    let mesh = &model.mesh;
    let count = length(mesh.vertex_count);
    let total = count.saturating_mul(length(mesh.morph_frames));
    // SAFETY: the caller guarantees this, and the model has this many vertices.
    unsafe {
        let vertices = slice(vertices, total);
        let axes = slice(mesh.morph_tangents, total);
        let frames = used(&*frames.cast::<[FrameBlend; MAX_FRAMEBLENDS]>());
        if frames.is_empty() || vertices.is_empty() {
            // Without a pose, all are at the center.
            for out in [positions, normals, tangents, bitangents] {
                if !out.is_null() {
                    out.write_bytes(0, count);
                }
            }
            return;
        }
        for (i, frame) in frames.iter().enumerate() {
            let is_first = i == 0;
            let vertices = frame_of(vertices, count, frame.frame).iter();
            if !positions.is_null() {
                let [scale, offset] = position(frame);
                let vertices = vertices.clone().map(&read);
                if is_first {
                    let place =
                        |v: Vec3| core::array::from_fn(|axis| offset[axis] + v[axis] * scale[axis]);
                    mix(positions, true, vertices.map(place));
                } else {
                    let place = |v: Vec3| core::array::from_fn(|axis| v[axis] * scale[axis]);
                    mix(positions, false, vertices.map(place));
                }
            }
            if !normals.is_null() {
                let turn = |v: &T| normal(v).map(|x| x * frame.share);
                mix(normals, is_first, vertices.map(turn));
            }
            if !tangents.is_null() && !bitangents.is_null() {
                let share = frame.share * (1.0 / 127.0);
                for (axis, out) in [tangents, bitangents].into_iter().enumerate() {
                    let axes = frame_of(axes, count, frame.frame).iter();
                    let turn = |both: &[[i8; 3]; 2]| both[axis].map(|x| f32::from(x) * share);
                    mix(out, is_first, axes.map(turn));
                }
            }
        }
    }
}

/// Moves the vertices of a Quake 3 model.
///
/// # Safety
///
/// `model` must have vertices in this format, `frames` must have 8 elements, and the rest must be
/// null or have room for all vertices.
pub(super) unsafe extern "C" fn move_md3(
    model: *const Model,
    frames: *const FrameBlend,
    _skeleton: *const Skeleton,
    positions: *mut Vec3,
    normals: *mut Vec3,
    tangents: *mut Vec3,
    bitangents: *mut Vec3,
) {
    // SAFETY: the caller guarantees this. The table only changes at the start.
    unsafe {
        let model = &*model;
        let sine: &[f32; TABLE] = &*mod_md3_sin.0.get();
        move_morphed(
            model,
            model.mesh.md3_vertices,
            frames,
            [positions, normals, tangents, bitangents],
            // Adding -0 changes no number, and keeps the sign of 0.
            |frame| [[frame.share * (1.0 / 64.0); 3], [-0.0; 3]],
            |vertex| vertex.position.map(f32::from),
            |vertex| {
                let (yaw, pitch) = (usize::from(vertex.yaw), usize::from(vertex.pitch));
                [
                    sine[yaw + 64] * sine[pitch],
                    sine[yaw] * sine[pitch],
                    sine[pitch + 64],
                ]
            },
        );
    }
}

/// Moves the vertices of a Quake or Quake 2 model.
///
/// # Safety
///
/// As for [`move_md3`].
pub(super) unsafe extern "C" fn move_mdl(
    model: *const Model,
    frames: *const FrameBlend,
    _skeleton: *const Skeleton,
    positions: *mut Vec3,
    normals: *mut Vec3,
    tangents: *mut Vec3,
    bitangents: *mut Vec3,
) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let model = &*model;
        let mesh = &model.mesh;
        let all: &[FrameBlend; MAX_FRAMEBLENDS] = &*frames.cast();
        let scales = slice(mesh.morph_scales, length(mesh.morph_frames));
        let scale_of = |frame: &FrameBlend| {
            let own = frame_of(scales, 1, frame.frame).first();
            own.copied().unwrap_or(mesh.morph_scale)
        };
        // All together, for all vertices.
        let mut offset = [0.0; 3];
        for frame in all {
            let [_, part] = scale_of(frame);
            offset = core::array::from_fn(|axis| offset[axis] + frame.share * part[axis]);
        }
        move_morphed(
            model,
            mesh.byte_vertices,
            frames,
            [positions, normals, tangents, bitangents],
            |frame| [scale_of(frame)[0].map(|x| x * frame.share), offset],
            |vertex| vertex.position.map(f32::from),
            |vertex| {
                let normal = m_bytenormals.get(usize::from(vertex.normal));
                normal.copied().unwrap_or_default()
            },
        );
    }
}

/// The frames up to the first without a share.
///
/// # Safety
///
/// There must be 8.
unsafe fn leading<'a>(frames: *const FrameBlend) -> impl Iterator<Item = &'a FrameBlend> {
    // SAFETY: the caller guarantees this.
    let all = unsafe { slice(frames, MAX_FRAMEBLENDS) };
    all.iter().take_while(|frame| frame.share > 0.0)
}

/// The transform of a tag in a mixture of frames.
fn mix_tag<'a>(model: &Model, frames: impl Iterator<Item = &'a FrameBlend>, tag: usize) -> Matrix {
    let count = length(model.tag_count);
    // SAFETY: the model has this many.
    let tags = unsafe { slice(model.tags, length(model.tag_frames) * count) };
    let mut out = [[0.0; 3]; 4];
    for frame in frames {
        if let Some(tag) = frame_of(tags, count, frame.frame).get(tag) {
            for (out, x) in out.iter_mut().flatten().zip(tag.transform.as_flattened()) {
                *out += x * frame.share;
            }
        }
    }
    let [x, y, z, origin] = out;
    Matrix::from_axes([x, y, z], origin)
}

/// The transform of a bone in a frame, in relation to its parent.
fn bone_in_frame(model: &Model, frame: c_int, bone: usize) -> Matrix {
    let count = length(model.bone_count);
    // SAFETY: the model has this many.
    let poses = unsafe { slice(model.poses, length(model.pose_count) * count) };
    let pose = usize::try_from(frame)
        .ok()
        .and_then(|frame| poses.get(frame * count + bone));
    Matrix::from_bone_pose(*pose.unwrap_or(&REST), model.pose_scale)
}

/// Mixes the transforms for some frames.
fn mix_matrices<'a>(
    frames: impl Iterator<Item = &'a FrameBlend>,
    transform: impl Fn(c_int) -> Matrix,
) -> Matrix {
    frames.fold(Matrix([[0.0; 4]; 4]), |all, frame| {
        all.add_weighted(&transform(frame.frame), frame.share.into())
    })
}

/// A model from a game, and the transforms of its bones, if there are any.
///
/// # Safety
///
/// `skeleton` must be null, or its transforms must be null or as many as its model has bones.
unsafe fn skeleton_parts<'a>(skeleton: *const Skeleton) -> Option<(&'a Model, &'a [Matrix])> {
    // SAFETY: the caller guarantees this.
    unsafe {
        let skeleton = skeleton.as_ref().filter(|x| !x.transforms.is_null())?;
        let model = skeleton.model.as_ref()?;
        Some((model, slice(skeleton.transforms, length(model.bone_count))))
    }
}

/// The numbers of a bone's parent, that one's parent, and so on.
fn parents(model: &Model, bone: usize) -> impl Iterator<Item = usize> {
    // SAFETY: the model has this many.
    let bones = unsafe { slice(model.bones, length(model.bone_count)) };
    // Each has a lower number, so this ends.
    let parent = move |bone: usize| {
        let parent = usize::try_from(bones.get(bone)?.parent).ok()?;
        (parent < bone).then_some(parent)
    };
    core::iter::successors(parent(bone), move |&bone| parent(bone))
}

/// Finds the transform of a bone or tag of a model. Returns 0, or 4 if there is none with this number.
///
/// # Safety
///
/// As for [`Mod_Skeletal_BuildTransforms`]. `out` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_Alias_GetTagMatrix(
    model: *const Model,
    frames: *const FrameBlend,
    skeleton: *const Skeleton,
    index: c_int,
    out: *mut Matrix,
) -> c_int {
    /// There is no such bone or tag.
    const UNKNOWN: c_int = 4;
    let within = |count: usize| usize::try_from(index).ok().filter(|&index| index < count);
    // SAFETY: the caller guarantees this.
    unsafe {
        out.write(Matrix::IDENTITY);
        let model = &*model;
        let mut matrix = Matrix::IDENTITY;
        if let Some((_, transforms)) = skeleton_parts(skeleton) {
            let Some(bone) = within(transforms.len()) else {
                return UNKNOWN;
            };
            matrix = transforms[bone];
            // The model can have more bones than the skeleton, or fewer.
            for parent in parents(model, bone) {
                let parent = transforms.get(parent).unwrap_or(&Matrix::IDENTITY);
                matrix = parent.concat(&matrix);
            }
        } else if model.bone_count != 0 {
            let Some(bone) = within(length(model.bone_count)) else {
                return UNKNOWN;
            };
            matrix = mix_matrices(leading(frames), |frame| {
                parents(model, bone).fold(bone_in_frame(model, frame, bone), |matrix, parent| {
                    bone_in_frame(model, frame, parent).concat(&matrix)
                })
            });
        } else if model.tag_count != 0 {
            let Some(tag) = within(length(model.tag_count)) else {
                return UNKNOWN;
            };
            matrix = mix_tag(model, leading(frames), tag);
        }
        if mod_alias_supporttagscale.integer() == 0 {
            matrix = matrix.normalized_axes();
        }
        out.write(matrix);
    }
    0
}

/// Finds the name of a bone or tag, the number of its parent, and its transform in relation to that.
/// Returns 0, or 1 if there is none with this number, or 2 if the model has none at all.
///
/// # Safety
///
/// As for [`Mod_Alias_GetTagMatrix`]. The last three must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_Alias_GetExtendedTagInfoForIndex(
    model: *const Model,
    _skin: c_uint,
    frames: *const FrameBlend,
    skeleton: *const Skeleton,
    index: c_int,
    parent: *mut c_int,
    name: *mut *const c_char,
    local: *mut Matrix,
) -> c_int {
    let within = |count: usize| usize::try_from(index).ok().filter(|&index| index < count);
    // SAFETY: the caller guarantees this.
    unsafe {
        let model = &*model;
        let made_for = skeleton_parts(skeleton);
        let bones = made_for.map_or(model, |(model, _)| model);
        if made_for.is_some() || bones.bone_count != 0 {
            let bones = slice(bones.bones, length(bones.bone_count));
            let Some(bone) = within(bones.len()) else {
                return 1;
            };
            parent.write(bones[bone].parent);
            name.write(bones[bone].name.as_ptr());
            local.write(match made_for {
                Some((_, transforms)) => transforms[bone],
                None => mix_matrices(leading(frames), |frame| bone_in_frame(model, frame, bone)),
            });
            0
        } else if model.tag_count != 0 {
            let Some(tag) = within(length(model.tag_count)) else {
                return 1;
            };
            parent.write(-1);
            let tags: &[Tag] = slice(model.tags, length(model.tag_count));
            name.write(tags[tag].name.as_ptr());
            local.write(mix_tag(model, leading(frames), tag));
            0
        } else {
            2
        }
    }
}

/// The number of the bone or tag with this name, counted from 1, or 0 if there is none.
///
/// # Safety
///
/// `model` must be completely loaded, and `name` must be a C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_Alias_GetTagIndexForName(
    model: *const Model,
    _skin: c_uint,
    name: *const c_char,
) -> c_int {
    // SAFETY: the caller guarantees this. All names end with a zero.
    unsafe {
        let model = &*model;
        let name = CStr::from_ptr(name).to_bytes();
        let is_same = |other: &[c_char; 64]| {
            let other = CStr::from_ptr(other.as_ptr()).to_bytes();
            other.eq_ignore_ascii_case(name)
        };
        let mut bones = slice(model.bones, length(model.bone_count)).iter();
        let mut tags = slice(model.tags, length(model.tag_count)).iter();
        let place = bones.position(|bone| is_same(&bone.name));
        let place = place.or_else(|| tags.position(|tag| is_same(&tag.name)));
        place.map_or(0, |place| place as c_int + 1)
    }
}
