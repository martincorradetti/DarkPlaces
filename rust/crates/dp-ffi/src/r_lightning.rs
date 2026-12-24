//! Replaces `r_lightning.c`; declared in `client.h` and `render.h`.
//!
//! Adds beams of lightning to the scene as polygons. The renderer draws them later.

use core::cell::UnsafeCell;
use core::ffi::{c_char, c_int, c_void};
use core::mem::MaybeUninit;

use dp_geometry::polygon::Vec3;
use dp_image::palette::Bgra;
use dp_render::lightning::{self, HEIGHT, Style, WIDTH};

use crate::engine::{self, OwnSetting, Setting};
use crate::model::{Model, SkinFrame, Surface, Texture};

const SAVED: u32 = Setting::CLIENT | Setting::ARCHIVE;

/// Half of the width of the polygons.
#[unsafe(no_mangle)]
pub static r_lightningbeam_thickness: OwnSetting = OwnSetting::new(
    SAVED,
    c"r_lightningbeam_thickness",
    c"8",
    c"thickness of the lightning beam effect",
);
/// How often the texture moves along the beam in a second.
#[unsafe(no_mangle)]
pub static r_lightningbeam_scroll: OwnSetting = OwnSetting::new(
    SAVED,
    c"r_lightningbeam_scroll",
    c"5",
    c"speed of texture scrolling on the lightning beam effect",
);
/// How long the texture is on the beam.
#[unsafe(no_mangle)]
pub static r_lightningbeam_repeatdistance: OwnSetting = OwnSetting::new(
    SAVED,
    c"r_lightningbeam_repeatdistance",
    c"128",
    c"how far to stretch the texture along the lightning beam effect",
);
/// The color of beams.
#[unsafe(no_mangle)]
pub static r_lightningbeam_color_red: OwnSetting = OwnSetting::new(
    SAVED,
    c"r_lightningbeam_color_red",
    c"1",
    c"color of the lightning beam effect",
);
/// See [`r_lightningbeam_color_red`].
#[unsafe(no_mangle)]
pub static r_lightningbeam_color_green: OwnSetting = OwnSetting::new(
    SAVED,
    c"r_lightningbeam_color_green",
    c"1",
    c"color of the lightning beam effect",
);
/// See [`r_lightningbeam_color_red`].
#[unsafe(no_mangle)]
pub static r_lightningbeam_color_blue: OwnSetting = OwnSetting::new(
    SAVED,
    c"r_lightningbeam_color_blue",
    c"1",
    c"color of the lightning beam effect",
);
/// Whether to use the texture of a file.
#[unsafe(no_mangle)]
pub static r_lightningbeam_qmbtexture: OwnSetting = OwnSetting::new(
    SAVED,
    c"r_lightningbeam_qmbtexture",
    c"0",
    c"load the qmb textures/particles/lightning.pcx texture instead of generating one, can look better",
);

/// `TEXF_`: what a texture is for.
mod texture_flag {
    use core::ffi::c_int;

    pub const ALPHA: c_int = 0x1;
    pub const FORCE_LINEAR: c_int = 0x80;
}

/// `MATERIALFLAG_`: how the beams are drawn. In this order: added to what is behind them,
/// as a normal surface, blended, without a shadow, from both sides, and with the
/// transparency and the color of each vertex.
const MATERIAL: c_int = 0x4 | 0x40 | 0x1000 | 0x4000 | 0x1_0000 | 0x800_0000 | 0x2000_0000;

/// `lightningview_t` in `rust/bridge_common.c`: what the renderer knows about the scene.
#[repr(C)]
struct View {
    /// Where to add polygons.
    mesh: *mut Model,
    time: f64,
    /// Where the scene is seen from.
    viewer: Vec3<f32>,
}

unsafe extern "C" {
    static mut r_main_mempool: *mut c_void;

    /// Loads a material. Returns whether there is one, but sets the texture in any case.
    fn Mod_LoadTextureFromQ3Shader(
        mempool: *mut c_void,
        modelname: *const c_char,
        texture: *mut Texture,
        name: *const c_char,
        warnmissing: bool,
        fallback: bool,
        defaulttexflags: c_int,
        defaultmaterialflags: c_int,
    ) -> bool;
    /// Makes a material that only shows an image.
    fn Mod_LoadCustomMaterial(
        mempool: *mut c_void,
        texture: *mut Texture,
        name: *const c_char,
        supercontents: c_int,
        materialflags: c_int,
        skinframe: *const SkinFrame,
    );
    /// Makes a texture out of an image, unless there is one with this name.
    fn R_SkinFrame_LoadInternalBGRA(
        name: *const c_char,
        textureflags: c_int,
        skindata: *const Bgra,
        width: c_int,
        height: c_int,
        comparewidth: c_int,
        compareheight: c_int,
        comparecrc: c_int,
        srgb: bool,
    ) -> *const SkinFrame;
    /// Keeps an image when there is a new map.
    fn R_SkinFrame_MarkUsed(skinframe: *const SkinFrame);
    fn R_RegisterModule(
        name: *const c_char,
        start: extern "C" fn(),
        shutdown: extern "C" fn(),
        newmap: extern "C" fn(),
        devicelost: Option<extern "C" fn()>,
        devicerestored: Option<extern "C" fn()>,
    );
    /// Where a beam (`beam_t`) starts and ends now.
    fn CL_Beam_CalculatePositions(beam: *const c_void, start: *mut Vec3<f32>, end: *mut Vec3<f32>);
    /// Adds a surface to a model. The last says whether the previous one will do.
    fn Mod_Mesh_AddSurface(model: *mut Model, texture: *mut Texture, batch: bool) -> *mut Surface;
    /// The number of a vertex with these properties: position, normal, places in the texture
    /// and the lightmap, and the color. Adds it if there is none.
    fn Mod_Mesh_IndexForVertex(
        model: *mut Model,
        surface: *mut Surface,
        x: f32,
        y: f32,
        z: f32,
        nx: f32,
        ny: f32,
        nz: f32,
        s: f32,
        t: f32,
        u: f32,
        v: f32,
        r: f32,
        g: f32,
        b: f32,
        a: f32,
    ) -> c_int;
    fn Mod_Mesh_AddTriangle(
        model: *mut Model,
        surface: *mut Surface,
        e0: c_int,
        e1: c_int,
        e2: c_int,
    );

    // This is in `rust/bridge_common.c`.
    fn Bridge_Lightning() -> View;
}

/// A material for beams. Without an image until something needs it.
struct Material(UnsafeCell<MaybeUninit<Texture>>);

// SAFETY: only the main thread uses it.
unsafe impl Sync for Material {}

/// From a file.
static EXTERNAL: Material = Material::new();
/// Generated.
static BUILT_IN: Material = Material::new();

impl Material {
    const fn new() -> Self {
        Self(UnsafeCell::new(MaybeUninit::zeroed()))
    }

    fn get(&self) -> *mut Texture {
        self.0.get().cast()
    }

    /// The image, or null.
    fn skin(&self) -> *const SkinFrame {
        // SAFETY: always initialized, because zeros are valid too.
        unsafe { (*self.get()).skin }
    }

    fn clear(&self) {
        // SAFETY: only the main thread uses it, and zeros are valid.
        unsafe { self.get().write_bytes(0, 1) };
    }
}

/// Forgets both materials when the renderer starts or stops, because their images are gone.
extern "C" fn forget_materials() {
    EXTERNAL.clear();
    BUILT_IN.clear();
}

/// Keeps the images of both materials when there is a new map.
extern "C" fn keep_materials() {
    for skin in [EXTERNAL.skin(), BUILT_IN.skin()] {
        if !skin.is_null() {
            // SAFETY: the renderer has it, because it runs.
            unsafe { R_SkinFrame_MarkUsed(skin) };
        }
    }
}

/// Loads the material from a file. If that works, the setting goes back to 0, as in C.
///
/// # Safety
///
/// Only the main thread may call this, while the renderer runs.
unsafe fn load_external() {
    // SAFETY: the caller guarantees this.
    unsafe {
        let found = Mod_LoadTextureFromQ3Shader(
            r_main_mempool,
            c"r_lightning.c".as_ptr(),
            EXTERNAL.get(),
            c"textures/particles/lightning".as_ptr(),
            false,
            false,
            texture_flag::ALPHA | texture_flag::FORCE_LINEAR,
            MATERIAL,
        );
        if found {
            r_lightningbeam_qmbtexture.change(0.0);
        }
    }
}

/// A random number between 0 and 1, from the sequence that the whole engine shares.
fn random() -> f64 {
    // SAFETY: has no requirements.
    let number = unsafe { engine::rand() };
    (f64::from(number) + 0.5) / (f64::from(engine::RAND_MAX) + 1.0)
}

/// Generates the other material.
///
/// # Safety
///
/// Only the main thread may call this, while the renderer runs.
unsafe fn generate_built_in() {
    let pixels = lightning::texture(random);
    // SAFETY: the caller guarantees this. The image has this size.
    unsafe {
        let skin = R_SkinFrame_LoadInternalBGRA(
            c"lightningbeam".as_ptr(),
            texture_flag::FORCE_LINEAR,
            pixels.as_ptr().cast(),
            WIDTH as c_int,
            HEIGHT as c_int,
            0,
            0,
            0,
            false,
        );
        Mod_LoadCustomMaterial(
            r_main_mempool,
            BUILT_IN.get(),
            c"cl_beams_builtintexture".as_ptr(),
            0,
            MATERIAL,
            skin,
        );
    }
}

/// Registers the settings and the functions for the start and end of the renderer.
///
/// # Safety
///
/// Only the main thread may call this, once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn R_LightningBeams_Init() {
    r_lightningbeam_thickness.register();
    r_lightningbeam_scroll.register();
    r_lightningbeam_repeatdistance.register();
    r_lightningbeam_color_red.register();
    r_lightningbeam_color_green.register();
    r_lightningbeam_color_blue.register();
    r_lightningbeam_qmbtexture.register();
    // SAFETY: the functions can be called whenever the renderer starts, stops or has a map.
    unsafe {
        R_RegisterModule(
            c"R_LightningBeams".as_ptr(),
            forget_materials,
            forget_materials,
            keep_materials,
            None,
            None,
        );
    }
}

/// Adds a beam (`beam_t`) to the scene.
///
/// # Safety
///
/// Only the main thread may call this, while the client prepares a scene. `b` must be
/// readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CL_Beam_AddPolygons(b: *const c_void) {
    let is_external = || r_lightningbeam_qmbtexture.integer() != 0;
    // SAFETY: the caller guarantees this.
    let (view, start, end) = unsafe {
        if is_external() && EXTERNAL.skin().is_null() {
            load_external();
        }
        // Loading may have changed the setting.
        if !is_external() && BUILT_IN.skin().is_null() {
            generate_built_in();
        }
        let (mut start, mut end) = ([0.0; 3], [0.0; 3]);
        CL_Beam_CalculatePositions(b, &raw mut start, &raw mut end);
        (Bridge_Lightning(), start, end)
    };
    let style = Style {
        thickness: r_lightningbeam_thickness.value(),
        scroll: r_lightningbeam_scroll.value(),
        repeat: r_lightningbeam_repeatdistance.value(),
    };
    let stripes = lightning::stripes(start, end, view.viewer, view.time, style);

    let material = if is_external() { &EXTERNAL } else { &BUILT_IN };
    let red = r_lightningbeam_color_red.value();
    let green = r_lightningbeam_color_green.value();
    let blue = r_lightningbeam_color_blue.value();
    // SAFETY: the client always has this model, and the surface stays where it is until
    // there is another one.
    unsafe {
        let surface = Mod_Mesh_AddSurface(view.mesh, material.get(), false);
        for stripe in stripes {
            let [a, b, c, d] = stripe.map(|corner| {
                let [x, y, z] = corner.position;
                let [nx, ny, nz] = corner.normal;
                let [s, t] = corner.texture;
                Mod_Mesh_IndexForVertex(
                    view.mesh, surface, x, y, z, nx, ny, nz, s, t, 0.0, 0.0, red, green, blue, 1.0,
                )
            });
            Mod_Mesh_AddTriangle(view.mesh, surface, a, b, c);
            Mod_Mesh_AddTriangle(view.mesh, surface, a, c, d);
        }
    }
}
