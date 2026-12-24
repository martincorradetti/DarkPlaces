//! Replaces `r_sprites.c`; declared in `render.h`.
//!
//! Adds sprites to the queue of the renderer and draws them when it is their turn.
//!
//! The functions of the engine that are called here may leave the frame with `longjmp`. So
//! while they run, nothing here may have a destructor.

use core::ffi::{c_int, c_void};
use core::ptr;

use dp_math::matrix::Matrix;
use dp_math::plane::Plane;
use dp_math::vector::Vec3;
use dp_render::sprite::{Extent, Kind, Placement, Settings, View};

use crate::engine::{self, Setting};
use crate::model::{Model, Texture};

type Draw = unsafe extern "C" fn(*const c_void, *const c_void, c_int, *mut c_int);

/// `RENDER_`: how entities are drawn.
mod render_flag {
    use core::ffi::c_int;

    /// Part of the sky or the map.
    pub const WORLD_OBJECT: c_int = 0x40;
    pub const NO_DEPTH_TEST: c_int = 0x10_0000;
}

/// `dptransparentsortcategory_t`: when to draw something transparent.
mod order {
    use core::ffi::c_int;

    pub const SKY: c_int = 0;
    pub const DISTANCE: c_int = 1;
    pub const HUD: c_int = 2;
}

/// `MATERIALFLAG_`: how a surface is drawn.
mod material {
    use core::ffi::c_int;

    pub const NO_DEPTH_TEST: c_int = 0x8;
    pub const FULLBRIGHT: c_int = 0x20;
    /// As if it was very close.
    pub const SHORT_DEPTH_RANGE: c_int = 0x2_0000;
}

/// `MAX_FRAMEBLENDS`: how many pictures can be mixed.
pub const MAX_BLENDS: usize = 8;

/// `frameblend_t`: a picture, and how much of it is visible.
#[repr(C)]
#[derive(Clone, Copy)]
struct Blend {
    number: c_int,
    part: f32,
}

/// `spriteview_t` in `rust/bridge_common.c`: from where the scene is seen.
#[repr(C)]
struct SceneView {
    inverse: *const Matrix,
    sides: *const [Plane; 4],
    origin: Vec3,
    forward: Vec3,
    left: Vec3,
    up: Vec3,
    slope: [f32; 2],
    pixels: [c_int; 2],
    /// Whether this is for a reflection, and not for the screen.
    reflection: bool,
}

/// `spriteentity_t` in `rust/bridge_common.c`
#[repr(C)]
struct Entity {
    matrix: *const Matrix,
    blends: *const [Blend; MAX_BLENDS],
    model: *const Model,
    color: *const Vec3,
    scale: f32,
    alpha: f32,
    flags: c_int,
}

unsafe extern "C" {
    static mut r_labelsprites_scale: Setting;
    static mut r_labelsprites_roundtopixels: Setting;
    static mut r_track_sprites: Setting;
    static mut r_track_sprites_flags: Setting;
    static mut r_track_sprites_scalew: Setting;
    static mut r_track_sprites_scaleh: Setting;
    static mut r_overheadsprites_perspective: Setting;
    static mut r_overheadsprites_pushback: Setting;
    static mut r_overheadsprites_scalex: Setting;
    static mut r_overheadsprites_scaley: Setting;
    static mut r_showspriteedges: Setting;
    static mut vid_conwidth: Setting;
    static mut vid_conheight: Setting;
    static identitymatrix: Matrix;
    /// The triangles of a polygon, as numbers of its corners.
    static polygonelement3i: [[c_int; 3]; 2];
    static polygonelement3s: [[u16; 3]; 2];

    /// Draws something later, together with everything transparent.
    fn R_MeshQueue_AddTransparent(
        category: c_int,
        center: *const Vec3,
        callback: Draw,
        ent: *const c_void,
        surfacenumber: c_int,
        rtlight: *const c_void,
    );
    /// Prepares drawing something that isn't a model. The normals, the directions of the
    /// texture and the colors of the vertices can be null.
    fn RSurf_ActiveCustomEntity(
        matrix: *const Matrix,
        inversematrix: *const Matrix,
        entflags: c_int,
        shadertime: f64,
        r: f32,
        g: f32,
        b: f32,
        a: f32,
        numvertices: c_int,
        vertices: *const Vec3,
        texture: *const [f32; 2],
        normals: *const Vec3,
        svectors: *const Vec3,
        tvectors: *const Vec3,
        colors: *const [f32; 4],
        numtriangles: c_int,
        triangles: *const [c_int; 3],
        short_triangles: *const [u16; 3],
        wantnormals: bool,
        wanttangents: bool,
    );
    /// Prepares a material for what is drawn now. Returns it, or the one that is shown
    /// instead, because it is animated.
    fn R_GetCurrentTexture(texture: *const Texture) -> *mut Texture;
    /// Calculates the corners of a flat picture. The last four are how far it goes to both
    /// sides, and downwards and upwards.
    fn R_CalcSprite_Vertex3f(
        vertices: *mut Vec3,
        origin: *const Vec3,
        left: *const Vec3,
        up: *const Vec3,
        scalex1: f32,
        scalex2: f32,
        scaley1: f32,
        scaley2: f32,
    );
    /// Draws a line for tests.
    fn R_DebugLine(start: *const Vec3, end: *const Vec3);
    fn R_DrawCustomSurface_Texture(
        texture: *mut Texture,
        texmatrix: *const Matrix,
        materialflags: c_int,
        firstvertex: c_int,
        numvertices: c_int,
        firsttriangle: c_int,
        numtriangles: c_int,
        writedepth: bool,
        prepass: bool,
        ui: bool,
    );

    // These are in `rust/bridge_common.c`. The first pointer is an `entity_render_t`.
    fn Bridge_SpriteEntity(ent: *const c_void) -> Entity;
    fn Bridge_SpriteView() -> SceneView;
    fn Bridge_CurrentLight() -> *const c_void;
    fn Bridge_ForgetEntity();
}

/// The places of the corners in the texture.
static TEXTURE_PLACES: [[f32; 2]; 4] = [[0.0, 1.0], [0.0, 0.0], [1.0, 0.0], [1.0, 1.0]];

/// The current settings.
fn settings() -> Settings {
    // SAFETY: the engine only changes settings while nothing else uses them.
    unsafe {
        Settings {
            label_scale: r_labelsprites_scale.value,
            round_labels: r_labelsprites_roundtopixels.integer != 0,
            track: r_track_sprites.integer != 0,
            rotate: r_track_sprites_flags.integer & 1 != 0,
            any_angle: r_track_sprites_flags.integer & 2 != 0,
            tracked_scale: [r_track_sprites_scalew.value, r_track_sprites_scaleh.value],
            perspective: r_overheadsprites_perspective.value,
            pushback: r_overheadsprites_pushback.value,
            overhead_scale: [
                r_overheadsprites_scalex.value,
                r_overheadsprites_scaley.value,
            ],
        }
    }
}

/// Gives a sprite the light at its place, which has no direction there.
///
/// # Safety
///
/// Only the main thread may call this, with a material that is prepared for drawing.
unsafe fn light(texture: *mut Texture) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let texture = &mut *texture;
        for (all, directed) in texture.ambient_light.iter_mut().zip(texture.diffuse_light) {
            *all += 0.25 * directed;
        }
        texture.diffuse_light = [0.0; 3];
        texture.specular_light = [0.0; 3];
    }
}

/// Draws a sprite: an `entity_render_t` with such a model.
unsafe extern "C" fn draw(
    ent: *const c_void,
    _light: *const c_void,
    _count: c_int,
    _surfaces: *mut c_int,
) {
    let settings = settings();
    // SAFETY: the renderer calls this for an entity in its queue. Entity and model stay as
    // they are until it returns.
    unsafe {
        let entity = Bridge_SpriteEntity(ent);
        let model = entity.model;
        let number = (*model).sprite_type;
        let kind = Kind::new(number).unwrap_or_else(|| {
            engine::Con_Printf(c"R_SpriteSetup: unknown sprite type %i\n".as_ptr(), number);
            Kind::Parallel
        });
        let scene = Bridge_SpriteView();
        if kind.is_label() && scene.reflection {
            return;
        }
        let view = View {
            origin: scene.origin,
            forward: scene.forward,
            left: scene.left,
            up: scene.up,
            inverse: &*scene.inverse,
            sides: &*scene.sides,
            slope: scene.slope,
            pixels: scene.pixels,
            units: [vid_conwidth.integer, vid_conheight.integer],
        };
        let mut placement = Placement::new(kind, &*entity.matrix, entity.scale, &view, &settings);

        let mut vertices: [Vec3; 4] = [[0.0; 3]; 4];
        // The renderer keeps this pointer while the corners change.
        let vertices = (&raw mut vertices).cast::<Vec3>();
        let mut next = 0;
        while next < MAX_BLENDS {
            let Blend { number, part } = (*entity.blends)[next];
            next += 1;
            // The engine only chooses pictures that the sprite has.
            if !(part >= 0.01 && (0..(*model).texture_count).contains(&number)) {
                continue;
            }
            let [red, green, blue] = *entity.color;
            RSurf_ActiveCustomEntity(
                &raw const identitymatrix,
                &raw const identitymatrix,
                entity.flags,
                0.0,
                red,
                green,
                blue,
                entity.alpha * part,
                4,
                vertices,
                TEXTURE_PLACES.as_ptr(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                2,
                (&raw const polygonelement3i).cast(),
                (&raw const polygonelement3s).cast(),
                false,
                false,
            );
            let texture = R_GetCurrentTexture((*model).texture_list.add(number as usize));
            if (*texture).material & material::FULLBRIGHT == 0 {
                light(texture);
            }
            if kind.is_label() && (*texture).material & material::SHORT_DEPTH_RANGE != 0 {
                (*texture).material &= !material::SHORT_DEPTH_RANGE;
                (*texture).material |= material::NO_DEPTH_TEST;
            }

            let frame = *(*model).sprite_frames.add(number as usize);
            let extent = Extent {
                up: frame.up,
                down: frame.down,
                left: frame.left,
                right: frame.right,
            };
            // Only the first picture decides about this.
            placement.point(&extent, &settings);
            R_CalcSprite_Vertex3f(
                vertices,
                &raw const placement.origin,
                &raw const placement.left,
                &raw const placement.up,
                extent.left,
                extent.right,
                extent.down,
                extent.up,
            );
            if r_showspriteedges.integer != 0 {
                for corner in 0..4 {
                    R_DebugLine(vertices.add(corner), vertices.add((corner + 1) % 4));
                }
                // As in C, the first pictures after one with lines are left out.
                next = next.max(5);
            }
            R_DrawCustomSurface_Texture(
                texture,
                &raw const identitymatrix,
                (*texture).material,
                0,
                4,
                0,
                2,
                false,
                false,
                false,
            );
        }
        Bridge_ForgetEntity();
    }
}

/// Adds a sprite to what the renderer draws later.
///
/// # Safety
///
/// Only the main thread may call this, while the renderer draws a scene. `ent` must be an
/// `entity_render_t` with a sprite that stays as it is until the scene is drawn.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn R_Model_Sprite_Draw(ent: *mut c_void) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let entity = Bridge_SpriteEntity(ent);
        if (*entity.blends)[0].number < 0 {
            return;
        }
        let origin = (*entity.matrix).column(3);
        let category = if entity.flags & render_flag::WORLD_OBJECT != 0 {
            order::SKY
        } else if entity.flags & render_flag::NO_DEPTH_TEST != 0 {
            order::HUD
        } else {
            order::DISTANCE
        };
        R_MeshQueue_AddTransparent(
            category,
            &raw const origin,
            draw,
            ent,
            0,
            Bridge_CurrentLight(),
        );
    }
}
