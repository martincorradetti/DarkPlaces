//! Replaces `r_explosion.c`; declared in `render.h`.
//!
//! Draws a glowing shell for each explosion, which grows and flattens against walls.
//!
//! The functions of the engine that are called here may leave the frame with `longjmp`. So
//! while they run, nothing here may have a destructor or borrow the explosions.

use core::cell::UnsafeCell;
use core::ffi::{c_char, c_int, c_void};
use core::ptr;
use std::sync::OnceLock;

use dp_math::vector::Vec3;
use dp_render::explosion::{self, CORNERS, GRID, SIZE, Shape, Shell, Style, TRIANGLES};

use crate::engine::{self, OwnSetting, Setting};

/// Whether walls stop the shells.
#[unsafe(no_mangle)]
pub static r_explosionclip: OwnSetting = OwnSetting::new(
    Setting::CLIENT | Setting::ARCHIVE,
    c"r_explosionclip",
    c"1",
    c"enables collision detection for explosion shell (so that it flattens against walls and floors)",
);
/// Whether to draw them. The rest of the engine doesn't need this one.
static DRAW: OwnSetting = OwnSetting::new(
    Setting::CLIENT,
    c"r_drawexplosions",
    c"1",
    c"enables rendering of explosion shells (see also cl_particles_explosions_shell)",
);

/// `MAX_EXPLOSIONS`: the most explosions at the same time.
pub const MAX_EXPLOSIONS: usize = 64;

/// `trace_t`
type Trace = dp_collision::trace::Trace<*const c_void, *mut c_void>;
type Callback = extern "C" fn();
type Draw = unsafe extern "C" fn(*const c_void, *const c_void, c_int, *mut c_int);

/// `MOVE_NOMONSTERS`
const WITHOUT_MONSTERS: c_int = 1;
/// `SUPERCONTENTS_SOLID`
const SOLID: c_int = 0x1;
/// `TRANSPARENTSORT_DISTANCE`
const BY_DISTANCE: c_int = 1;
/// `TEXTYPE_BGRA`
const BGRA: c_int = 3;
/// `TEXF_ALPHA`, `TEXF_MIPMAP` and `TEXF_FORCELINEAR`
const TEXTURE_FLAGS: c_int = 0x1 | 0x2 | 0x80;
const GL_SRC_ALPHA: c_int = 0x302;
const GL_ONE: c_int = 1;

/// `explosionview_t` in `rust/bridge_common.c`: the time of the client, and how the
/// renderer draws now.
#[repr(C)]
struct View {
    time: f64,
    polygon_factor: f32,
    polygon_offset: f32,
    /// How bright everything is.
    color_scale: f32,
    /// Which side of a triangle is its back.
    back: c_int,
}

unsafe extern "C" {
    static mut cl_explosions_alpha_start: Setting;
    static mut cl_explosions_alpha_end: Setting;
    static mut cl_explosions_size_start: Setting;
    static mut cl_explosions_size_end: Setting;
    static mut cl_explosions_lifetime: Setting;
    /// `matrix4x4_t`
    static identitymatrix: c_void;

    /// Fills a square image with noise.
    fn fractalnoise(noise: *mut u8, size: c_int, startgrid: c_int);
    fn fractalnoisequick(noise: *mut u8, size: c_int, startgrid: c_int);
    fn R_AllocTexturePool() -> *mut c_void;
    /// Also sets the pointer to null.
    fn R_FreeTexturePool(pool: *mut *mut c_void);
    fn R_LoadTexture2D(
        pool: *mut c_void,
        identifier: *const c_char,
        width: c_int,
        height: c_int,
        data: *const u8,
        textype: c_int,
        flags: c_int,
        miplevel: c_int,
        palette: *const c_void,
    ) -> *mut c_void;
    fn R_RegisterModule(
        name: *const c_char,
        start: Callback,
        shutdown: Callback,
        newmap: Callback,
        devicelost: Option<Callback>,
        devicerestored: Option<Callback>,
    );
    /// The last five: whether parts of the map and players that the server sent count, where
    /// to put the number of what was hit, whether the entities of the client's program
    /// count, and whether to trace against what is visible.
    fn CL_TraceLine(
        start: *const Vec3,
        end: *const Vec3,
        kind: c_int,
        ignored: *mut c_void,
        solid: c_int,
        skipped: c_int,
        skipped_materials: c_int,
        extend: f32,
        sent_models: bool,
        sent_players: bool,
        sent_entity: *mut c_int,
        own: bool,
        surfaces: bool,
    ) -> Trace;
    /// Draws something later, together with everything transparent.
    fn R_MeshQueue_AddTransparent(
        category: c_int,
        center: *const Vec3,
        callback: Draw,
        ent: *const c_void,
        surfacenumber: c_int,
        rtlight: *const c_void,
    );
    fn GL_BlendFunc(source: c_int, destination: c_int);
    fn GL_DepthMask(state: c_int);
    fn GL_DepthRange(near: f32, far: f32);
    fn GL_PolygonOffset(plane: f32, depth: f32);
    fn GL_DepthTest(state: c_int);
    fn GL_CullFace(state: c_int);
    fn GL_Color(red: f32, green: f32, blue: f32, alpha: f32);
    fn R_EntityMatrix(matrix: *const c_void);
    fn R_SetupShader_Generic(
        texture: *mut c_void,
        usegamma: bool,
        notrippy: bool,
        suppresstexalpha: bool,
    );
    fn R_Mesh_PrepareVertices_Generic_Arrays(
        count: c_int,
        vertices: *const Vec3,
        colors: *const [f32; 4],
        texture: *const [f32; 2],
    );
    /// The triangles are lists of `int` or of `unsigned short`, each with a buffer of the
    /// graphics card and a place there.
    fn R_Mesh_Draw(
        first_vertex: c_int,
        vertices: c_int,
        first_triangle: c_int,
        triangles: c_int,
        list: *const [c_int; 3],
        buffer: *const c_void,
        offset: c_int,
        short_list: *const [u16; 3],
        short_buffer: *const c_void,
        short_offset: c_int,
    );

    // This is in `rust/bridge_common.c`.
    fn Bridge_Explosions() -> View;
}

/// The explosions, and the texture for all of them.
struct State {
    /// There are none behind these many.
    count: usize,
    shells: [Shell; MAX_EXPLOSIONS],
    texture: *mut c_void,
    texture_pool: *mut c_void,
}

struct Explosions(UnsafeCell<State>);

// SAFETY: only the main thread uses it.
unsafe impl Sync for Explosions {}

static EXPLOSIONS: Explosions = Explosions(UnsafeCell::new(State {
    count: 0,
    shells: [Shell::NONE; MAX_EXPLOSIONS],
    texture: ptr::null_mut(),
    texture_pool: ptr::null_mut(),
}));

fn shape() -> &'static Shape {
    static SHAPE: OnceLock<Shape> = OnceLock::new();
    SHAPE.get_or_init(Shape::new)
}

/// Makes the texture. The explosions that were there go on.
extern "C" fn start() {
    let state = EXPLOSIONS.0.get();
    let mut noise = [[[0; SIZE]; SIZE]; 3];
    // SAFETY: only the main thread calls this, when the renderer starts. All images have
    // the size that is given for them.
    unsafe {
        (*state).texture_pool = R_AllocTexturePool();
        (*state).texture = ptr::null_mut();
        for (image, grid) in noise.iter_mut().zip([32, 4, 4]) {
            fractalnoise(image.as_mut_ptr().cast(), SIZE as c_int, grid);
        }
        let pixels = explosion::texture(&noise);
        (*state).texture = R_LoadTexture2D(
            (*state).texture_pool,
            c"explosiontexture".as_ptr(),
            SIZE as c_int,
            SIZE as c_int,
            pixels.as_ptr().cast(),
            BGRA,
            TEXTURE_FLAGS,
            -1,
            ptr::null(),
        );
    }
}

/// Frees the texture.
extern "C" fn shutdown() {
    // SAFETY: only the main thread calls this, after `start`.
    unsafe { R_FreeTexturePool(&raw mut (*EXPLOSIONS.0.get()).texture_pool) };
}

/// Removes all explosions, because there is a new map.
extern "C" fn new_map() {
    let state = EXPLOSIONS.0.get();
    // SAFETY: only the main thread calls this, and nothing else uses the explosions.
    unsafe {
        (*state).count = 0;
        (*state).shells = [Shell::NONE; MAX_EXPLOSIONS];
    }
}

/// Registers the settings and the functions for the start and end of the renderer.
///
/// # Safety
///
/// Only the main thread may call this, once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn R_Explosion_Init() {
    r_explosionclip.register();
    DRAW.register();
    // SAFETY: the functions can be called whenever the renderer starts, stops or has a map.
    unsafe {
        R_RegisterModule(
            c"R_Explosions".as_ptr(),
            start,
            shutdown,
            new_map,
            None,
            None,
        );
    }
}

/// Traces from one place to another, until there is a wall.
///
/// # Safety
///
/// Only the main thread may call this, while there is a map.
unsafe fn trace(start: Vec3, end: Vec3) -> Trace {
    // SAFETY: the caller guarantees this.
    unsafe {
        CL_TraceLine(
            &raw const start,
            &raw const end,
            WITHOUT_MONSTERS,
            ptr::null_mut(),
            SOLID,
            0,
            0,
            engine::collision_extendmovelength.value,
            true,
            false,
            ptr::null_mut(),
            false,
            false,
        )
    }
}

/// Adds an explosion, unless there are too many.
///
/// # Safety
///
/// Only the main thread may call this, while there is a map. `org` must be readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn R_NewExplosion(org: *const Vec3) {
    let state = EXPLOSIONS.0.get();
    let mut noise = [0; GRID * GRID];
    // SAFETY: the caller guarantees this. The noise has this size. Nothing borrows the
    // explosions during a trace.
    unsafe {
        fractalnoisequick(noise.as_mut_ptr(), GRID as c_int, 4);
        let shells = &raw mut (*state).shells;
        let Some(number) = (*shells).iter().position(|shell| shell.alpha == 0.0) else {
            return;
        };
        (*state).count = (*state).count.max(number + 1);
        let style = Style {
            lifetime: cl_explosions_lifetime.value,
            alpha: [
                cl_explosions_alpha_start.value,
                cl_explosions_alpha_end.value,
            ],
            size: [cl_explosions_size_start.value, cl_explosions_size_end.value],
        };
        let origin = *org;
        let clip = r_explosionclip.integer() != 0;
        let shell = &raw mut (*shells)[number];
        (*shell).start(origin, Bridge_Explosions().time, &style, clip);
        for corner in 0..CORNERS {
            let (place, velocity) = style.corner(shape(), &noise, origin, corner);
            (*shell).corners[corner] = place;
            (*shell).velocities[corner] = velocity;
            if clip {
                let end = trace(origin, place).end;
                // This is the wrong corner, see number 6 in KNOWN_BUGS.md.
                (*shell).corners[number] = end.map(|x| x as f32);
            }
        }
    }
}

/// Draws some explosions, whose numbers are in the list.
unsafe extern "C" fn draw(
    _entity: *const c_void,
    _light: *const c_void,
    count: c_int,
    list: *mut c_int,
) {
    let state = EXPLOSIONS.0.get();
    let shape = shape();
    // SAFETY: the renderer calls this for the explosions that are in its queue. They stay
    // where they are, and all arrays have the size that is given for them.
    unsafe {
        let view = Bridge_Explosions();
        GL_BlendFunc(GL_SRC_ALPHA, GL_ONE);
        GL_DepthMask(0);
        GL_DepthRange(0.0, 1.0);
        GL_PolygonOffset(view.polygon_factor, view.polygon_offset);
        GL_DepthTest(1);
        GL_CullFace(view.back);
        R_EntityMatrix(&raw const identitymatrix);
        R_SetupShader_Generic((*state).texture, false, false, false);
        for i in 0..crate::raw::length(count) {
            let shell = &raw const (*state).shells[*list.add(i) as usize];
            let brightness = (*shell).alpha * view.color_scale;
            GL_Color(brightness, brightness, brightness, 1.0);
            R_Mesh_PrepareVertices_Generic_Arrays(
                CORNERS as c_int,
                (&raw const (*shell).corners).cast(),
                ptr::null(),
                shape.texture.as_ptr(),
            );
            R_Mesh_Draw(
                0,
                CORNERS as c_int,
                0,
                TRIANGLES as c_int,
                ptr::null(),
                ptr::null(),
                0,
                shape.triangles.as_ptr(),
                ptr::null(),
                0,
            );
        }
    }
}

/// Makes an explosion darker and moves its corners, until they hit a wall.
///
/// # Safety
///
/// Only the main thread may call this, while there is a map. `shell` must be one of the
/// explosions, and nothing may borrow it.
unsafe fn advance(shell: *mut Shell, time: f64) {
    // SAFETY: the caller guarantees this. Nothing borrows the explosion during a trace.
    unsafe {
        let Some(passed) = (*shell).fade(time) else {
            return;
        };
        for corner in 0..CORNERS {
            let Some(mut place) = (*shell).target(corner, passed) else {
                continue;
            };
            if (*shell).clip {
                let trace = trace((*shell).corners[corner], place);
                if trace.fraction < 1.0 {
                    (*shell).slide(corner, trace.plane.normal);
                }
                place = trace.end.map(|x| x as f32);
            }
            (*shell).corners[corner] = place;
        }
    }
}

/// Moves all explosions, and adds them to what the renderer draws later.
///
/// # Safety
///
/// Only the main thread may call this, while the renderer draws a scene.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn R_DrawExplosions() {
    if DRAW.integer() == 0 {
        return;
    }
    let state = EXPLOSIONS.0.get();
    // SAFETY: the caller guarantees this. The explosions are only borrowed between the
    // calls of functions of the engine.
    unsafe {
        let time = Bridge_Explosions().time;
        let count = (*state).count;
        for number in 0..count {
            let shell = &raw mut (*state).shells[number];
            if (*shell).alpha != 0.0 {
                advance(shell, time);
            }
            if (*shell).alpha != 0.0 {
                R_MeshQueue_AddTransparent(
                    BY_DISTANCE,
                    &raw const (*shell).origin,
                    draw,
                    ptr::null(),
                    number as c_int,
                    ptr::null(),
                );
            }
        }
        // When the last one is over, C also forgets the others until there is a new one.
        if count > 0 && (*state).shells[count - 1].alpha <= 0.0 {
            (*state).count = 0;
        }
    }
}
