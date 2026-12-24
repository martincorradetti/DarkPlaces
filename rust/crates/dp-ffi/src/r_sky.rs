//! Replaces `r_sky.c`; declared in `render.h`.
//!
//! Loads the images of a sky and draws it, where the renderer has seen surfaces that show
//! the sky.

use core::cell::UnsafeCell;
use core::ffi::{CStr, c_char, c_int, c_uint, c_void};
use core::ptr;
use std::sync::OnceLock;

use dp_math::matrix::Matrix;
use dp_math::vector::Vec3;
use dp_render::sky::{
    self, BOX_CORNERS, BOX_ELEMENTS, BOX_TEXTURE, MAX_NAME, NAMINGS, PLACES, SIDES, Side, Sphere,
    Triangles,
};

use crate::engine::{self, Con_Print, Con_Printf, OwnSetting, Setting, dp__strlcpy};
use crate::raw;

const FILE: &CStr = c"r_sky.rs";

/// Whether there is a sky. It is black otherwise.
#[unsafe(no_mangle)]
pub static r_sky: OwnSetting = OwnSetting::new(
    Setting::CLIENT | Setting::ARCHIVE,
    c"r_sky",
    c"1",
    c"enables sky rendering (black otherwise)",
);
/// How fast the upper clouds move.
#[unsafe(no_mangle)]
pub static r_skyscroll1: OwnSetting = OwnSetting::new(
    Setting::CLIENT | Setting::ARCHIVE,
    c"r_skyscroll1",
    c"1",
    c"speed at which upper clouds layer scrolls in quake sky",
);
/// How fast the lower clouds move.
#[unsafe(no_mangle)]
pub static r_skyscroll2: OwnSetting = OwnSetting::new(
    Setting::CLIENT | Setting::ARCHIVE,
    c"r_skyscroll2",
    c"2",
    c"speed at which lower clouds layer scrolls in quake sky",
);
/// Whether to draw the sky only where it can be seen.
#[unsafe(no_mangle)]
pub static r_sky_scissor: OwnSetting = OwnSetting::new(
    Setting::CLIENT,
    c"r_sky_scissor",
    c"1",
    c"limit rendering of sky to approximately the area of the sky surfaces",
);

/// A variable of the main thread, which C code can also use.
#[repr(transparent)]
pub struct Variable<T>(UnsafeCell<T>);

// SAFETY: only the main thread uses these.
unsafe impl<T> Sync for Variable<T> {}

impl<T: Copy> Variable<T> {
    const fn new(value: T) -> Self {
        Self(UnsafeCell::new(value))
    }

    /// Changes the value.
    pub fn set(&self, value: T) {
        // SAFETY: always valid, and see above.
        unsafe { *self.0.get() = value };
    }

    /// The value.
    pub fn get(&self) -> T {
        // SAFETY: as above.
        unsafe { *self.0.get() }
    }
}

/// Whether the renderer has seen a surface that shows the sky. It sets this itself.
#[unsafe(no_mangle)]
pub static skyrenderlater: Variable<c_int> = Variable::new(0);
/// Whether there is a sky in this frame.
#[unsafe(no_mangle)]
pub static skyrendermasked: Variable<c_int> = Variable::new(0);
/// The part of the picture where the sky can be seen: left, bottom, width and height. The
/// renderer makes it larger for each surface.
#[unsafe(no_mangle)]
pub static skyscissor: Variable<[c_int; 4]> = Variable::new([0; 4]);

/// What to draw in this frame.
#[derive(Clone, Copy)]
enum Kind {
    Nothing,
    /// The images of a map of Quake.
    Sphere,
    Box,
}

static KIND: Variable<Kind> = Variable::new(Kind::Nothing);
/// The name of the box, or empty. As in C, it is there even if there are no images.
static NAME: Variable<[c_char; MAX_NAME + 1]> = Variable::new([0; MAX_NAME + 1]);
/// The images of the box (`skinframe_t`), or null.
static IMAGES: Variable<[*mut c_void; SIDES]> = Variable::new([ptr::null_mut(); SIDES]);
/// Nothing uses it, but it is there while the renderer runs.
static TEXTURE_POOL: Variable<*mut c_void> = Variable::new(ptr::null_mut());

/// `TEXF_CLAMP`: the texture has edges, and doesn't repeat.
const CLAMP: c_int = 0x20;
/// `TEXF_COMPRESS`
const COMPRESS: c_int = 0x200;
/// `MATERIALFLAG_SKY`, `MATERIALFLAG_FULLBRIGHT`, `MATERIALFLAG_NOCULLFACE` and
/// `MATERIALFLAG_NODEPTHTEST`
const MATERIAL: c_int = 0x80 | 0x20 | 0x1_0000 | 0x8;
/// `MATERIALFLAG_ALPHA` and `MATERIALFLAG_BLENDED`
const TRANSPARENT: c_int = 0x2 | 0x1000;

/// `skyview_t` in `rust/bridge_common.c`: what the renderer knows about the sky.
#[repr(C)]
struct View {
    time: f64,
    /// The clouds of a map of Quake: the upper and the lower ones, or null.
    clouds: [*mut c_void; 2],
    viewer: Vec3,
    /// The furthest that can be seen.
    far: f32,
    /// The part of the picture that the renderer draws to, as [`skyscissor`].
    viewport: [c_int; 4],
    /// Whether images are converted to linear brightness.
    srgb: bool,
}

type Callback = extern "C" fn();

unsafe extern "C" {
    static gl_texturecompression_sky: Setting;
    static developer_loading: Setting;
    /// The memory pool for what is only needed for a short time.
    static mut tempmempool: *mut c_void;
    /// The size of the image that was loaded last.
    static mut image_width: c_int;
    static mut image_height: c_int;

    /// Loads an image of any type, 4 bytes for each pixel, or returns null. The others are
    /// whether to print a message then, whether black can be transparent, whether to convert
    /// the brightness, and where to put which smaller size it is.
    fn loadimagepixelsbgra(
        filename: *const c_char,
        complain: bool,
        allow_fix_transparency: bool,
        convert_srgb: bool,
        miplevel: *mut c_int,
    ) -> *mut c_void;
    /// Copies an image, turns it, and arranges the parts of each pixel. The last three are how
    /// many there are after and before that, and which ones to take.
    fn Image_CopyMux(
        out: *mut c_void,
        input: *const c_void,
        width: c_int,
        height: c_int,
        flip_x: bool,
        flip_y: bool,
        flip_diagonal: bool,
        out_components: c_int,
        in_components: c_int,
        indices: *mut c_int,
    );
    /// Makes a texture out of an image, unless there is one with this name.
    #[allow(clashing_extern_declarations, reason = "the image is only bytes here")]
    fn R_SkinFrame_LoadInternalBGRA(
        name: *const c_char,
        textureflags: c_int,
        skindata: *const c_void,
        width: c_int,
        height: c_int,
        comparewidth: c_int,
        compareheight: c_int,
        comparecrc: c_int,
        srgb: bool,
    ) -> *mut c_void;
    /// Frees a texture.
    fn R_SkinFrame_PurgeSkinFrame(skinframe: *mut c_void);
    fn R_AllocTexturePool() -> *mut c_void;
    /// Also sets the pointer to null.
    fn R_FreeTexturePool(pool: *mut *mut c_void);
    fn R_RegisterModule(
        name: *const c_char,
        start: Callback,
        shutdown: Callback,
        newmap: Callback,
        devicelost: Option<Callback>,
        devicerestored: Option<Callback>,
    );
    /// Adds a command for the console.
    fn Cmd_AddCommand(
        flags: c_uint,
        name: *const c_char,
        function: unsafe extern "C" fn(*mut c_void),
        description: *const c_char,
    );
    /// Prepares to draw a model that isn't a part of the scene. The renderer doesn't copy the
    /// lists of corners and triangles.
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
        elements: *const [c_int; 3],
        short_elements: *const [u16; 3],
        wantnormals: bool,
        wanttangents: bool,
    );
    /// Draws a part of it.
    fn R_DrawCustomSurface(
        skinframe: *mut c_void,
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
    /// Limits drawing to a part of the picture.
    fn GL_Scissor(x: c_int, y: c_int, width: c_int, height: c_int);
    fn GL_ScissorTest(state: c_int);

    // These are in `rust/bridge_common.c`.
    fn Bridge_Sky() -> View;
    /// How many words a command (`cmd_state_t`) has.
    fn Bridge_ArgumentCount(command: *mut c_void) -> c_int;
    /// One of them.
    fn Bridge_Argument(command: *mut c_void, number: c_int) -> *const c_char;
}

/// The name of the box, as a C string that stays where it is.
fn name() -> *const c_char {
    NAME.0.get().cast()
}

fn has_name() -> bool {
    NAME.get()[0] != 0
}

/// Decides what the sky is in this frame. So far, no surface has shown it.
#[unsafe(no_mangle)]
pub extern "C" fn R_SkyStartFrame() {
    skyrenderlater.set(0);
    skyscissor.set([0; 4]);
    let enabled = r_sky.integer() != 0;
    skyrendermasked.set(enabled.into());
    let has_box = || IMAGES.get().iter().any(|image| !image.is_null());
    // SAFETY: only reads variables.
    let has_clouds = || unsafe { !Bridge_Sky().clouds[0].is_null() };
    KIND.set(match enabled {
        true if has_box() => Kind::Box,
        true if has_clouds() => Kind::Sphere,
        _ => Kind::Nothing,
    });
}

fn unload_box() {
    let mut images = IMAGES.get();
    let count = images.iter().filter(|image| !image.is_null()).count();
    for image in &mut images {
        if !image.is_null() {
            // SAFETY: the renderer has it, because it runs.
            unsafe { R_SkinFrame_PurgeSkinFrame(*image) };
        }
        *image = ptr::null_mut();
    }
    IMAGES.set(images);
    // SAFETY: the setting is always valid, and this is a C string.
    unsafe {
        if count > 0 && developer_loading.integer != 0 {
            Con_Print(c"unloading skybox\n".as_ptr());
        }
    }
}

/// Makes a texture out of the image that was loaded last, and frees it.
///
/// # Safety
///
/// `image` must be that image.
unsafe fn load_texture(image: *mut c_void, number: usize, side: &Side) -> *mut c_void {
    const NAMES: [&CStr; SIDES] = [
        c"skyboxside0",
        c"skyboxside1",
        c"skyboxside2",
        c"skyboxside3",
        c"skyboxside4",
        c"skyboxside5",
    ];
    // SAFETY: the caller guarantees this. There is as much memory as the image needs.
    unsafe {
        let (width, height) = (image_width, image_height);
        let Some(size) = sky::image_size(width, height) else {
            engine::free(image, FILE, line!());
            return ptr::null_mut();
        };
        let mut flags = CLAMP;
        if gl_texturecompression_sky.integer != 0 {
            flags |= COMPRESS;
        }
        let turned = engine::allocate(tempmempool, size, FILE, line!());
        Image_CopyMux(
            turned,
            image,
            width,
            height,
            side.flip_x,
            side.flip_y,
            side.flip_diagonal,
            4,
            4,
            [0, 1, 2, 3].as_mut_ptr(),
        );
        // If rows and columns are swapped, this is wrong unless it is a square, as in C.
        let texture = R_SkinFrame_LoadInternalBGRA(
            NAMES[number].as_ptr(),
            flags,
            turned,
            width,
            height,
            0,
            0,
            0,
            Bridge_Sky().srgb,
        );
        engine::free(image, FILE, line!());
        engine::free(turned, FILE, line!());
        texture
    }
}

/// Loads the images of the box. Returns whether there are any, or it has no name.
///
/// # Safety
///
/// Only the main thread may call this.
unsafe fn load_box() -> bool {
    unload_box();
    if !has_name() {
        return true;
    }
    for naming in &NAMINGS {
        let mut found = false;
        let mut file = [0; size_of::<sky::FileName>()];
        for (number, side) in naming.iter().enumerate() {
            let load = |place| {
                // SAFETY: nothing writes to the name meanwhile. Both are C strings.
                unsafe {
                    file = sky::file_name(place, raw::text(name()), side);
                    let file = file.as_ptr().cast();
                    loadimagepixelsbgra(file, false, false, false, ptr::null_mut())
                }
            };
            let image = PLACES.into_iter().map(load).find(|image| !image.is_null());
            if let Some(image) = image {
                found = true;
                let mut images = IMAGES.get();
                // SAFETY: this image was loaded last.
                images[number] = unsafe { load_texture(image, number, side) };
                IMAGES.set(images);
            }
        }
        if found {
            // SAFETY: the format fits the argument, which is a C string.
            unsafe {
                if developer_loading.integer != 0 {
                    // The file that was tried last, even if there is none.
                    Con_Printf(c"loading skybox \"%s\"\n".as_ptr(), file.as_ptr());
                }
            }
            return true;
        }
    }
    false
}

/// Changes the sky to a box with this name, or to none if it is empty. Returns whether that
/// worked. The new name stays even if there are no images for it.
///
/// # Safety
///
/// Only the main thread may call this. `sky` must be a C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn R_SetSkyBox(sky: *const c_char) -> c_int {
    // SAFETY: the caller guarantees this, and nothing writes to the strings meanwhile. The
    // size is the one of the name.
    unsafe {
        let new = raw::text(sky);
        if new == raw::text(name()) {
            return 1;
        }
        if new.len() > 1000 {
            Con_Printf(
                c"sky name too long (%i, max is 1000)\n".as_ptr(),
                new.len() as c_int,
            );
            return 0;
        }
        let (to, size) = (NAME.0.get().cast(), MAX_NAME + 1);
        dp__strlcpy(to, sky, size, c"R_SetSkyBox".as_ptr(), line!());
        load_box().into()
    }
}

/// The command `loadsky`.
unsafe extern "C" fn load_sky(command: *mut c_void) {
    // SAFETY: the engine calls this with a command. The formats fit the arguments.
    unsafe {
        match Bridge_ArgumentCount(command) {
            1 if has_name() => Con_Printf(c"current sky: %s\n".as_ptr(), name()),
            1 => Con_Print(c"no skybox has been set\n".as_ptr()),
            2 => {
                if R_SetSkyBox(Bridge_Argument(command, 1)) == 0 {
                    Con_Printf(
                        c"^1failed to load skybox %s\n".as_ptr(),
                        Bridge_Argument(command, 1),
                    );
                } else if has_name() {
                    Con_Printf(c"skybox set to %s\n".as_ptr(), name());
                } else {
                    Con_Print(c"skybox disabled\n".as_ptr());
                }
            }
            _ => Con_Print(c"usage: loadsky skyname\n".as_ptr()),
        }
    }
}

/// Prepares to draw a model around the viewer.
///
/// # Safety
///
/// Only the main thread may call this, while the renderer draws a scene.
unsafe fn prepare<const N: usize>(
    view: &View,
    corners: &'static [Vec3],
    texture: &'static [[f32; 2]],
    elements: &'static Triangles<N>,
) {
    let (matrix, inverse) = sky::placement(view.viewer, view.far);
    // SAFETY: the caller guarantees this. The lists have the lengths that are given for them
    // and stay where they are, and the renderer copies the transforms.
    unsafe {
        RSurf_ActiveCustomEntity(
            &raw const matrix,
            &raw const inverse,
            0,
            0.0,
            1.0,
            1.0,
            1.0,
            1.0,
            corners.len() as c_int,
            corners.as_ptr(),
            texture.as_ptr(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            N as c_int,
            elements.long.as_ptr(),
            elements.short.as_ptr(),
            false,
            false,
        );
    }
}

/// Draws a part of what was prepared. The ranges are the first corner or triangle and how
/// many there are.
///
/// # Safety
///
/// As for [`prepare`], and there must be so many.
unsafe fn draw(
    image: *mut c_void,
    scroll: &Matrix,
    flags: c_int,
    [first_corner, corners]: [usize; 2],
    [first_triangle, triangles]: [usize; 2],
) {
    // SAFETY: the caller guarantees this.
    unsafe {
        R_DrawCustomSurface(
            image,
            scroll,
            flags,
            first_corner as c_int,
            corners as c_int,
            first_triangle as c_int,
            triangles as c_int,
            false,
            false,
            false,
        );
    }
}

/// # Safety
///
/// As for [`prepare`].
unsafe fn draw_box(view: &View) {
    // SAFETY: the caller guarantees this. Each side has 4 corners and 2 triangles.
    unsafe {
        let (corners, texture) = (BOX_CORNERS.as_flattened(), BOX_TEXTURE.as_flattened());
        prepare(view, corners, texture, &BOX_ELEMENTS);
        for (side, image) in IMAGES.get().into_iter().enumerate() {
            if !image.is_null() {
                let (corners, triangles) = ([side * 4, 4], [side * 2, 2]);
                draw(image, &Matrix::IDENTITY, MATERIAL, corners, triangles);
            }
        }
    }
}

/// # Safety
///
/// As for [`prepare`].
unsafe fn draw_sphere(view: &View) {
    static SPHERE: OnceLock<Sphere> = OnceLock::new();
    let sphere = SPHERE.get_or_init(Sphere::new);
    let corners = [0, sphere.corners.len()];
    let triangles = [0, sphere.elements.short.len()];
    let [upper, lower] = view.clouds;
    // SAFETY: the caller guarantees this.
    unsafe {
        prepare(view, &sphere.corners, &sphere.texture, &sphere.elements);
        let scroll = sky::scroll(view.time, r_skyscroll1.value());
        draw(upper, &scroll, MATERIAL, corners, triangles);
        let scroll = sky::scroll(view.time, r_skyscroll2.value());
        draw(lower, &scroll, MATERIAL | TRANSPARENT, corners, triangles);
    }
}

/// Draws the sky.
///
/// # Safety
///
/// Only the main thread may call this, while the renderer draws a scene, after
/// [`R_SkyStartFrame`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn R_Sky() {
    // SAFETY: the caller guarantees this.
    unsafe {
        let view = Bridge_Sky();
        if r_sky_scissor.integer() != 0 {
            let [x, y, width, height] = skyscissor.get();
            if width == 0 || height == 0 {
                return;
            }
            GL_Scissor(x, y, width, height);
            GL_ScissorTest(1);
        }
        match KIND.get() {
            Kind::Nothing => {}
            Kind::Sphere => draw_sphere(&view),
            Kind::Box => draw_box(&view),
        }
        let [x, y, width, height] = view.viewport;
        GL_Scissor(x, y, width, height);
    }
}

/// Forgets the box, because there is a new map.
#[unsafe(no_mangle)]
pub extern "C" fn R_ResetSkyBox() {
    unload_box();
    NAME.set([0; MAX_NAME + 1]);
}

extern "C" fn start() {
    // SAFETY: only the main thread calls this, when the renderer starts.
    unsafe {
        TEXTURE_POOL.set(R_AllocTexturePool());
        load_box();
    }
}

extern "C" fn shutdown() {
    unload_box();
    // SAFETY: only the main thread calls this, after `start`.
    unsafe { R_FreeTexturePool(TEXTURE_POOL.0.get()) };
}

extern "C" fn new_map() {}

/// Registers the command, the settings, and the functions for the start and end of the
/// renderer.
///
/// # Safety
///
/// Only the main thread may call this, once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn R_Sky_Init() {
    // SAFETY: C strings, and a function that can always be called for a command.
    unsafe {
        Cmd_AddCommand(
            Setting::CLIENT,
            c"loadsky".as_ptr(),
            load_sky,
            c"load a skybox by basename (for example loadsky mtnsun_ loads mtnsun_ft.tga and so on)"
                .as_ptr(),
        );
    }
    r_sky.register();
    r_skyscroll1.register();
    r_skyscroll2.register();
    r_sky_scissor.register();
    IMAGES.set([ptr::null_mut(); SIDES]);
    NAME.set([0; MAX_NAME + 1]);
    // SAFETY: the functions can be called whenever the renderer starts, stops or has a map.
    unsafe {
        R_RegisterModule(c"R_Sky".as_ptr(), start, shutdown, new_map, None, None);
    }
}
