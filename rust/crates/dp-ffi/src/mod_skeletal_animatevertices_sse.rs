//! Replaces `mod_skeletal_animatevertices_sse.c`; declared in
//! `mod_skeletal_animatevertices_sse.h`.

use dp_math::vector::Vec3;

use crate::mod_skeletal::{FrameBlend, Skeleton};
use crate::model::Model;

/// The same as `Mod_Skeletal_AnimateVertices_Generic`. The compiler uses SSE
/// instructions for both; on processors without them, the engine never calls this.
///
/// Moves the vertices of a model with its bones, as `skeleton` or the mixture of
/// frames in `frameblend` says. Positions, normals and the directions of the
/// texture's axes are only written where the pointer isn't null.
///
/// # Safety
///
/// `model` must be completely loaded and have bones. `frameblend` must have
/// `MAX_FRAMEBLENDS` elements. `skeleton` must be null, or its transforms must be
/// null or as many as the model has bones. The rest must be null or have room for
/// all vertices, and not overlap anything else.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_Skeletal_AnimateVertices_SSE(
    model: *const Model,
    frameblend: *const FrameBlend,
    skeleton: *const Skeleton,
    vertex3f: *mut Vec3,
    normal3f: *mut Vec3,
    svector3f: *mut Vec3,
    tvector3f: *mut Vec3,
) {
    // SAFETY: the caller guarantees the same.
    unsafe {
        crate::mod_skeletal::animate(
            model,
            frameblend,
            skeleton,
            vertex3f,
            normal3f,
            [svector3f, tvector3f],
        );
    }
}
