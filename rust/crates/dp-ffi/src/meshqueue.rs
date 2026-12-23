//! Replaces `meshqueue.c`; declared in `meshqueue.h`.
//!
//! The renderer adds everything transparent to a queue while it goes through the scene,
//! and draws it at the end, from the farthest to the nearest.
//!
//! The functions that draw may leave the frame with `longjmp`. So while they run,
//! nothing here may have a destructor or borrow the queue.

use core::cell::UnsafeCell;
use core::ffi::{c_int, c_void};
use core::ptr;

use dp_math::vector::{Vec3, dot};
use dp_render::transparent::{Depth, Layers, Queue};

use crate::engine::Setting;

/// The most surfaces that are drawn at once. The functions that draw rely on it.
pub const BATCH: usize = 256;

/// Draws some surfaces of an entity, lit by a light. What entity and light are depends
/// on the function.
pub type Draw = unsafe extern "C" fn(
    entity: *const c_void,
    light: *const c_void,
    count: c_int,
    surfaces: *mut c_int,
);

/// The start of `r_refdef_t`, up to the place and direction of the viewer.
#[repr(C)]
#[derive(Debug)]
pub struct RenderState {
    frustum_scale: [f32; 2],
    matrices: [[[f32; 4]; 4]; 2],
    /// Where the viewer is.
    pub origin: Vec3,
    /// In which direction the viewer looks.
    pub forward: Vec3,
}

unsafe extern "C" {
    static mut r_refdef: RenderState;
    /// Whether the distance is measured along the view, and not to the viewer.
    static mut r_transparent_useplanardistance: Setting;
    /// The number of layers.
    static mut r_transparent_sortarraysize: Setting;
    /// The distances between which the layers are.
    static mut r_transparent_sortmindist: Setting;
    static mut r_transparent_sortmaxdist: Setting;
    /// Changes a setting.
    fn Cvar_SetValueQuick(setting: *mut Setting, value: f32);
}

/// What can be drawn together.
#[derive(Clone, Copy)]
struct Batch {
    draw: Draw,
    entity: *const c_void,
    light: *const c_void,
}

impl PartialEq for Batch {
    fn eq(&self, other: &Self) -> bool {
        ptr::eq(self.entity, other.entity)
            && ptr::eq(self.light, other.light)
            && ptr::fn_addr_eq(self.draw, other.draw)
    }
}

/// Something in the queue: a surface, or whatever the number means to the function.
type Item = (Batch, c_int);

/// The queue of the current scene.
struct Scene {
    queue: Queue<Item>,
    /// How far the viewer is from the origin, along the view.
    view_distance: f32,
}

struct State(UnsafeCell<Scene>);

// SAFETY: only the main thread draws.
unsafe impl Sync for State {}

static STATE: State = State(UnsafeCell::new(Scene {
    queue: Queue::new(),
    view_distance: 0.0,
}));

/// Starts with an empty queue. The place of the viewer must be set.
///
/// # Safety
///
/// Only the main thread may call this.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn R_MeshQueue_BeginScene() {
    // SAFETY: the caller guarantees this.
    unsafe {
        let scene = &mut *STATE.0.get();
        scene.queue.clear();
        scene.view_distance = dot(r_refdef.origin, r_refdef.forward);
    }
}

/// Adds something that is drawn later, at the place `center`. `category` is a
/// `dptransparentsortcategory_t`.
///
/// # Safety
///
/// Only the main thread may call this. `center` must be readable. It must be possible
/// to call `callback` with the other arguments until the scene is drawn.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn R_MeshQueue_AddTransparent(
    category: c_int,
    center: *const Vec3,
    callback: Draw,
    ent: *const c_void,
    surfacenumber: c_int,
    rtlight: *const c_void,
) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let scene = &mut *STATE.0.get();
        let center = *center;
        let distance = if r_transparent_useplanardistance.integer != 0 {
            dot(center, r_refdef.forward) - scene.view_distance
        } else {
            let origin = r_refdef.origin;
            let [x, y, z] = [0, 1, 2].map(|i| center[i] - origin[i]);
            (x * x + y * y + z * z).sqrt()
        };
        let depth = match category {
            0 => Depth::Sky,
            1 => Depth::Distance(distance),
            _ => Depth::Front,
        };
        let batch = Batch {
            draw: callback,
            entity: ent,
            light: rtlight,
        };
        scene.queue.push((batch, surfacenumber), depth, distance);
    }
}

/// Corrects the settings that make no sense, and returns them.
///
/// # Safety
///
/// Only the main thread may call this.
unsafe fn layers() -> Layers {
    // SAFETY: the caller guarantees this.
    unsafe {
        let count = r_transparent_sortarraysize.integer;
        if !(1..=32_768).contains(&count) {
            let count = count.clamp(1, 32_768);
            Cvar_SetValueQuick(&raw mut r_transparent_sortarraysize, count as f32);
        }
        let nearest = r_transparent_sortmindist.integer;
        if nearest < 0 || nearest >= r_transparent_sortmaxdist.integer {
            Cvar_SetValueQuick(&raw mut r_transparent_sortmindist, 0.0);
        }
        let nearest = r_transparent_sortmindist.integer;
        let farthest = r_transparent_sortmaxdist.integer;
        if farthest < nearest || farthest > 32_768 {
            // Not the same as `clamp` if `nearest` is larger than the limit.
            let farthest = if farthest < nearest { nearest } else { 32_768 };
            Cvar_SetValueQuick(&raw mut r_transparent_sortmaxdist, farthest as f32);
        }
        Layers {
            count: r_transparent_sortarraysize.integer.clamp(1, 32_768) as u16,
            nearest,
            farthest: r_transparent_sortmaxdist.integer,
        }
    }
}

/// Draws everything in the queue, and empties it. Surfaces that follow each other and
/// belong together are drawn at once.
///
/// # Safety
///
/// Only the main thread may call this. Everything that was added must still exist. This
/// may leave with `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn R_MeshQueue_RenderTransparent() {
    let state = STATE.0.get();
    // SAFETY: the caller guarantees this. The queue is only borrowed between the calls
    // of functions that draw.
    unsafe {
        if (*state).queue.is_empty() {
            return;
        }
        let layers = layers();
        (*state).queue.sort(layers);

        let mut surfaces = [0; BATCH];
        let mut count = 0;
        let mut current: Option<Batch> = None;
        let mut position = 0;
        loop {
            let next: Option<Item> = (*state).queue.get(position);
            position += 1;
            if let Some(batch) = current {
                if count == BATCH || next.is_none_or(|(next, _)| next != batch) {
                    let Batch {
                        draw,
                        entity,
                        light,
                    } = batch;
                    draw(entity, light, count as c_int, surfaces.as_mut_ptr());
                    count = 0;
                }
            }
            let Some((batch, surface)) = next else {
                break;
            };
            current = Some(batch);
            surfaces[count] = surface;
            count += 1;
        }
        (*state).queue.clear();
    }
}
