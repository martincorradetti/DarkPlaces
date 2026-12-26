//! Loads models.
//!
//! What is wrong with a file is reported with `Host_Error`, which leaves these functions with
//! `longjmp`. So this happens after everything that owns memory is gone.

use core::ffi::{CStr, c_char, c_int, c_uint, c_void};
use core::mem::size_of_val;
use core::ptr;
use std::ffi::CString;

use dp_geometry::portals::Bounds;
use dp_math::vector::Vec3;
use dp_model::alias::{
    ByteVertex, Dpm, Extent, FrameBounds, Iqm, Md2, Md3, Md3Vertex, Mdl, Parts, Problem, Psk,
    Scene, SkeletalFile, Subject, Surface, Zym,
};
use dp_model::triangles::Triangle;

use super::animate::{move_md3, move_mdl, move_skeletal};
use super::trace::{TRACE_BOX, TRACE_LINE};
use super::{FILE, Move, forced_animation, move_vertices};
use crate::engine::{
    self, Con_DPrintf, Con_Printf, Host_Error, Setting, developer_extra, dp__strlcpy, dpsnprintf,
};
use crate::file::Contents;
use crate::model::{
    self, Bih, Bone, Draw, Model, SkinFrame, Tag, Texture, TraceBox, TraceBrush, TraceLine,
    TracePoint,
};
use crate::pool::{Plain, Pool, PoolArray};
use crate::poses::{FrameBlend, MAX_FRAMEBLENDS};
use crate::raw::{length, slice};
use crate::skins::Skin;

/// The name of the function for models of the Unreal Engine.
const PSK: &CStr = c"Mod_PSKMODEL_Load";
/// `mod_alias`
const ALIAS: c_int = 3;
/// `ST_RAND`: animations of several of these start at different times.
const RANDOM: c_int = 1;
/// `SUPERCONTENTS_SOLID`
const SOLID: c_int = 1;
/// `MATERIALFLAG_`: how something is drawn.
const WALL: c_int = 0x40;
const NODRAW: c_int = 0x200;
const NOSHADOW: c_int = 0x4000;
/// `TEXF_`: what a texture is for.
const ALPHA: c_int = 0x1;
const MIPMAP: c_int = 0x2;
const PICMIP: c_int = 0x100;
const COMPRESS: c_int = 0x200;

unsafe extern "C" {
    /// The model that is loaded now.
    static loadmodel: *mut Model;
    /// Whether textures get smaller versions for the distance.
    static mut r_mipskins: Setting;
    /// Whether colors of Quake that are as bright in the dark get a texture of their own.
    static mut r_fullbrights: Setting;
    /// Whether large triangles count more for normals.
    static mut r_smoothnormals_areaweighting: Setting;
    /// The names of models whose frames aren't mixed.
    static mut r_nolerp_list: Setting;

    // The first parameter of these is the entity.
    fn R_Mod_Draw(entity: *mut c_void);
    fn R_Mod_DrawDepth(entity: *mut c_void);
    fn R_Mod_DrawDebug(entity: *mut c_void);
    fn R_Mod_DrawPrepass(entity: *mut c_void);
    // Only their addresses are used here.
    fn R_Mod_CompileShadowMap();
    fn R_Mod_DrawShadowMap();
    fn R_Mod_DrawLight();
    fn Mod_CollisionBIH_PointSuperContents_Mesh();

    /// The image with a name, or null.
    fn R_SkinFrame_LoadExternal(
        name: *const c_char,
        flags: c_int,
        complain: bool,
        fallback: bool,
    ) -> *const SkinFrame;
    /// Makes a texture from an image with the colors of Quake.
    fn R_SkinFrame_LoadInternalQuake(
        name: *const c_char,
        flags: c_int,
        clothes: c_int,
        glow: c_int,
        pixels: *const u8,
        width: c_int,
        height: c_int,
    ) -> *const SkinFrame;
    fn R_SkinFrame_LoadMissing() -> *const SkinFrame;

    fn Mod_LoadTextureFromQ3Shader(
        pool: *mut c_void,
        model_name: *const c_char,
        texture: *mut Texture,
        name: *const c_char,
        warns: bool,
        fallback: bool,
        texture_flags: c_int,
        material_flags: c_int,
    ) -> bool;
    fn Mod_LoadCustomMaterial(
        pool: *mut c_void,
        texture: *mut Texture,
        name: *const c_char,
        contents: c_int,
        material_flags: c_int,
        skin: *const SkinFrame,
    );
    fn Mod_LoadSkinFiles() -> *mut Skin;
    fn Mod_FreeSkinFiles(skins: *mut Skin);
    fn Image_StripImageExtension(name: *const c_char, out: *mut c_char, size: usize);
    fn FS_StripExtension(name: *const c_char, out: *mut c_char, size: usize);

    fn Mod_ValidateElements(
        elements: *mut Triangle,
        short_elements: *mut [u16; 3],
        triangle_count: c_int,
        first: c_int,
        vertex_count: c_int,
        file: *const c_char,
        line: c_int,
    ) -> bool;
    fn Mod_BuildNormals(
        first: c_int,
        vertex_count: c_int,
        triangle_count: c_int,
        vertices: *const Vec3,
        elements: *const Triangle,
        normals: *mut Vec3,
        by_area: bool,
    );
    fn Mod_BuildTextureVectorsFromNormals(
        first: c_int,
        vertex_count: c_int,
        triangle_count: c_int,
        vertices: *const Vec3,
        texcoords: *const [f32; 2],
        normals: *const Vec3,
        elements: *const Triangle,
        tangents: *mut Vec3,
        bitangents: *mut Vec3,
        by_area: bool,
    );
    fn Mod_MakeSortedSurfaces(model: *mut Model);
    fn Mod_MakeCollisionBIH(model: *mut Model, render: bool, out: *mut Bih) -> *mut Bih;

    fn Mod_CollisionBIH_TraceLine(
        model: *mut Model,
        frames: *const c_void,
        skeleton: *const c_void,
        trace: *mut c_void,
        start: *const Vec3,
        end: *const Vec3,
        solid: c_int,
        skipped: c_int,
        skipped_materials: c_int,
    );
    fn Mod_CollisionBIH_TraceBox(
        model: *mut Model,
        frames: *const c_void,
        skeleton: *const c_void,
        trace: *mut c_void,
        start: *const Vec3,
        mins: *const Vec3,
        maxs: *const Vec3,
        end: *const Vec3,
        solid: c_int,
        skipped: c_int,
        skipped_materials: c_int,
    );
    fn Mod_CollisionBIH_TraceBrush(
        model: *mut Model,
        frames: *const c_void,
        skeleton: *const c_void,
        trace: *mut c_void,
        start: *mut c_void,
        end: *mut c_void,
        solid: c_int,
        skipped: c_int,
        skipped_materials: c_int,
    );
    fn Mod_CollisionBIH_TracePoint_Mesh(
        model: *mut Model,
        frames: *const c_void,
        skeleton: *const c_void,
        trace: *mut c_void,
        point: *const Vec3,
        solid: c_int,
        skipped: c_int,
        skipped_materials: c_int,
    );
}

/// The materials that files give to the meshes of the model that is loaded.
struct Skins(*mut Skin);

impl Skins {
    /// Also sets how many looks the model has, if there are any.
    ///
    /// # Safety
    ///
    /// A model must be loaded now.
    unsafe fn load() -> Self {
        // SAFETY: the caller guarantees this.
        Self(unsafe { Mod_LoadSkinFiles() })
    }

    fn exist(&self) -> bool {
        !self.0.is_null()
    }
}

impl Drop for Skins {
    fn drop(&mut self) {
        // SAFETY: it is from `Mod_LoadSkinFiles`, and not used again.
        unsafe { Mod_FreeSkinFiles(self.0) };
    }
}

/// A text for C, up to the first zero.
fn to_c(text: &[u8]) -> CString {
    let end = text
        .iter()
        .position(|&byte| byte == 0)
        .unwrap_or(text.len());
    // It has no zero, so nothing is left out.
    CString::new(&text[..end]).unwrap_or_default()
}

/// The flags for the textures of models.
fn texture_flags(flags: c_int) -> c_int {
    // SAFETY: the engine only changes settings while nothing else uses them.
    let is_small = unsafe { r_mipskins.integer != 0 };
    flags | PICMIP | if is_small { MIPMAP } else { 0 }
}

/// Loads the materials for a mesh, one for each look. `skins` are the ones from files. If there are
/// none, the mesh has the material that its own file names.
///
/// # Safety
///
/// A model must be loaded now, whose lists of textures have one for the mesh for each look, starting
/// with `texture`. The names must be C strings, and `skins` must be from `Mod_LoadSkinFiles` or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_BuildAliasSkinsFromSkinFiles(
    texture: *mut Texture,
    skins: *const Skin,
    mesh: *const c_char,
    material: *const c_char,
) {
    // SAFETY: the caller guarantees this, and the formats fit what follows them.
    unsafe {
        let model = loadmodel;
        let (pool, model_name) = ((*model).pool, (&raw const (*model).name).cast());
        let verbose = developer_extra.integer != 0;
        let load = |texture: *mut Texture, name: *const c_char, from_file: bool| {
            let mut plain = [0; 128];
            Image_StripImageExtension(name, plain.as_mut_ptr(), plain.len());
            if verbose && from_file {
                Con_DPrintf(c"--> got %s from skin file\n".as_ptr(), plain.as_ptr());
            }
            let flags = texture_flags(ALPHA | COMPRESS);
            Mod_LoadTextureFromQ3Shader(
                pool,
                model_name,
                texture,
                plain.as_ptr(),
                true,
                true,
                flags,
                WALL,
            );
        };
        if verbose {
            Con_DPrintf(
                c"Looking up texture for %s (default: %s)\n".as_ptr(),
                mesh,
                material,
            );
        }
        let Some(skins) = skins.as_ref() else {
            if verbose {
                Con_DPrintf(c"--> using default\n".as_ptr());
            }
            load(texture, material, false);
            return;
        };
        let name = CStr::from_ptr(mesh);
        // All meshes of the first look come first, then those of the next.
        let step = length((*model).surface_count);
        for (i, skin) in skins.all().enumerate() {
            let texture = texture.add(i * step);
            texture.write_bytes(0, 1);
            let is_this =
                |mesh: &[u8; 128]| CStr::from_bytes_until_nul(mesh).is_ok_and(|mesh| mesh == name);
            if let Some(found) = skin.replacements().find(|other| is_this(&other.mesh)) {
                load(texture, found.material.as_ptr().cast(), true);
                continue;
            }
            // Meshes that the file doesn't mention are invisible.
            Mod_LoadCustomMaterial(pool, texture, mesh, SOLID, WALL, R_SkinFrame_LoadMissing());
            if verbose {
                Con_DPrintf(c"--> skipping\n".as_ptr());
            }
            (*texture).base_material = NOSHADOW | NODRAW;
            (*texture).material = NOSHADOW | NODRAW;
        }
    }
}

/// The bytes of a file.
///
/// # Safety
///
/// `end` must be the end of the memory that starts with `start`, and nothing may change it.
unsafe fn bytes<'a>(start: *const c_void, end: *const c_void) -> &'a [u8] {
    // SAFETY: the caller guarantees this.
    unsafe {
        let size = end.cast::<u8>().offset_from(start.cast());
        slice(start.cast(), usize::try_from(size).unwrap_or(0))
    }
}

/// Reports why a model can't be loaded. Doesn't return if that ends the game.
///
/// # Safety
///
/// A model must be loaded now. Nothing that has a destructor may be in use, because this leaves with
/// `longjmp`.
unsafe fn report(result: Result<(), Problem>, animations: Option<&[c_char; 128]>) {
    let mut text = [0; 1024];
    // SAFETY: the caller guarantees this. The format fits the texts.
    let harmless = unsafe {
        let Err(problem) = result else {
            return;
        };
        let name: *const c_char = match problem.subject {
            Subject::Nothing => c"".as_ptr(),
            Subject::Model => (&raw const (*loadmodel).name).cast(),
            Subject::Animations => animations.map_or(c"".as_ptr(), |name| name.as_ptr()),
        };
        let (before, after) = (
            to_c(problem.before.as_bytes()),
            to_c(problem.after.as_bytes()),
        );
        dpsnprintf(
            text.as_mut_ptr(),
            size_of_val(&text),
            c"%s%s%s".as_ptr(),
            before.as_ptr(),
            name,
            after.as_ptr(),
        );
        problem.harmless
    };
    // SAFETY: as above.
    unsafe {
        if !harmless {
            Host_Error(c"%s".as_ptr(), text.as_ptr());
        }
        Con_Printf(c"%s".as_ptr(), text.as_ptr());
    }
}

/// Prints a warning.
///
/// # Safety
///
/// A model must be loaded now.
unsafe fn warn(subject: Subject, animations: &[c_char; 128], text: &str) {
    // SAFETY: the caller guarantees this, and the format fits the texts.
    unsafe {
        let name = if subject == Subject::Animations {
            animations.as_ptr()
        } else {
            (&raw const (*loadmodel).name).cast()
        };
        Con_Printf(c"%s%s".as_ptr(), name, to_c(text.as_bytes()).as_ptr());
    }
}

/// The model that is loaded now.
#[derive(Clone, Copy)]
struct Loading {
    model: *mut Model,
    pool: Pool,
    /// The name of the function that loads it.
    function: &'static CStr,
}

/// Copies a name, with a warning from a function if it is too long.
///
/// # Safety
///
/// `out` must be writable.
unsafe fn copy_name<const N: usize>(out: *mut [c_char; N], name: &[u8], function: &CStr) {
    let name = to_c(name);
    // SAFETY: the caller guarantees this.
    unsafe { dp__strlcpy(out.cast(), name.as_ptr(), N, function.as_ptr(), line!()) };
}

/// The first of the frames that are mixed is this one, and there are no others.
fn only(frame: c_int) -> [FrameBlend; MAX_FRAMEBLENDS] {
    let mut frames = [FrameBlend {
        frame: 0,
        share: 0.0,
    }; MAX_FRAMEBLENDS];
    frames[0] = FrameBlend { frame, share: 1.0 };
    frames
}

/// Conversion to 8 bits as on x86, where numbers out of range become 0.
fn to_signed_byte(x: f32) -> i8 {
    if x.abs() < 2_147_483_648.0 {
        // SAFETY: it is a number, and fits in 32 bits. The test in `as` would take longer than the
        // rest, and this is for all vertices of all frames.
        unsafe { x.to_int_unchecked::<i32>() as i8 }
    } else {
        0
    }
}

/// A list that stays with the model, with all values from an iterator.
fn collect<T: Plain>(pool: Pool, count: usize, values: impl Iterator<Item = T>) -> *mut T {
    let mut list = PoolArray::new(pool, count);
    // SAFETY: it has this many.
    for (out, value) in unsafe { list.get_mut(count) }.iter_mut().zip(values) {
        *out = value;
    }
    list.leak()
}

/// The same triangles with 16 bits, if that is enough for all vertices.
fn short_elements(pool: Pool, elements: &[Triangle], vertices: usize) -> *mut [u16; 3] {
    if vertices > 1 << 16 {
        return ptr::null_mut();
    }
    let short = elements.iter().map(|triangle| triangle.map(|x| x as u16));
    collect(pool, elements.len(), short)
}

impl Loading {
    /// Starts with a model, of which only the name and the pool are set.
    ///
    /// # Safety
    ///
    /// A model must be loaded now, and stay so while this is in use.
    unsafe fn new(function: &'static CStr) -> Self {
        // SAFETY: the caller guarantees this.
        unsafe {
            Self {
                model: loadmodel,
                pool: Pool::new((*loadmodel).pool, FILE),
                function,
            }
        }
    }

    /// Sets what is the same for all models of a format.
    fn set_format(self, format: &'static CStr) {
        // SAFETY: `new` got a model.
        unsafe {
            (*self.model).data_type = format.as_ptr();
            (*self.model).kind = ALIAS;
            (*self.model).sync = RANDOM;
        }
    }

    /// Sets the functions. The ones for traces work for any pose.
    fn set_functions(self, animate: Move) {
        let draw = |function: Draw| Some(function);
        // SAFETY: `new` got a model. The types of the functions only differ in what pointers are to.
        unsafe {
            let model = self.model;
            (*model).draw = draw(R_Mod_Draw);
            (*model).draw_depth = draw(R_Mod_DrawDepth);
            (*model).draw_debug = draw(R_Mod_DrawDebug);
            (*model).draw_prepass = draw(R_Mod_DrawPrepass);
            (*model).shadow_functions = [
                R_Mod_CompileShadowMap as *const c_void,
                R_Mod_DrawShadowMap as *const c_void,
            ];
            (*model).draw_light = R_Mod_DrawLight as *const c_void;
            (*model).trace_box = Some(TRACE_BOX);
            (*model).trace_line = Some(TRACE_LINE);
            (*model).point_contents = ptr::null();
            (*model).animate = Some(core::mem::transmute::<Move, model::Animate>(animate));
        }
    }

    /// Allocates the animations. `function` is for warnings about names that are too long.
    fn set_scenes(self, scenes: &[Scene], function: &CStr) {
        let list = self.pool.list::<model::Scene>(scenes.len());
        // SAFETY: there is room for all, and `new` got a model.
        unsafe {
            for (i, scene) in scenes.iter().enumerate() {
                let out = list.add(i);
                if function == PSK {
                    // C code makes these names, instead of copying them.
                    let (name, text) = ((&raw mut (*out).name).cast(), to_c(&scene.name));
                    dpsnprintf(
                        name,
                        size_of_val(&(*out).name),
                        c"%s".as_ptr(),
                        text.as_ptr(),
                    );
                } else {
                    copy_name(&raw mut (*out).name, &scene.name, function);
                }
                (*out).first_frame = scene.first_frame;
                (*out).frame_count = scene.frame_count;
                (*out).loops = scene.loops.into();
                (*out).frame_rate = scene.frame_rate;
            }
            (*self.model).scenes = list;
            (*self.model).frame_count = scenes.len() as c_int;
        }
    }

    /// Allocates the looks, each of which is one image.
    fn set_still_skins(self) {
        // SAFETY: there is room for all, and `new` got a model.
        unsafe {
            let count = length((*self.model).skin_count);
            let list = self.pool.list::<model::Scene>(count);
            for i in 0..count {
                (*list.add(i)).first_frame = i as c_int;
                (*list.add(i)).frame_count = 1;
                (*list.add(i)).loops = 1;
                (*list.add(i)).frame_rate = 10.0;
            }
            (*self.model).skin_scenes = list;
        }
    }

    /// Allocates textures, `count` for each surface.
    fn allocate_textures(self, count: usize) -> *mut Texture {
        // SAFETY: `new` got a model.
        unsafe {
            let surfaces = length((*self.model).surface_count);
            let count = surfaces.saturating_mul(count);
            let list = self.pool.list(count);
            (*self.model).texture_list = list;
            (*self.model).texture_count = count as c_int;
            (*self.model).textures_per_skin = surfaces as c_int;
            list
        }
    }

    /// Allocates the surfaces and the order in which they are drawn.
    fn set_surfaces(self, surfaces: impl ExactSizeIterator<Item = [[c_int; 2]; 2]>) {
        let count = surfaces.len();
        let list = self.pool.list::<model::Surface>(count);
        let sorted = collect(self.pool, count, 0..count as c_int);
        // SAFETY: there is room for all, and `new` got a model.
        unsafe {
            for (i, [vertices, triangles]) in surfaces.enumerate() {
                let out = list.add(i);
                [(*out).first_vertex, (*out).vertex_count] = vertices;
                [(*out).first_triangle, (*out).triangle_count] = triangles;
            }
            (*self.model).surfaces = list;
            (*self.model).surface_count = count as c_int;
            (*self.model).submodel_surfaces = [0, count as c_int];
            (*self.model).sorted_surfaces = sorted;
        }
    }

    /// Gives each surface its texture for the first look.
    fn link_textures(self) {
        // SAFETY: the model has these lists.
        unsafe {
            let (surfaces, textures) = ((*self.model).surfaces, (*self.model).texture_list);
            for i in 0..length((*self.model).surface_count) {
                (*surfaces.cast_mut().add(i)).texture = textures.add(i);
            }
        }
    }

    /// Sets surfaces with names, loads their materials for all looks, and sorts them.
    fn set_named_surfaces(self, surfaces: &[Surface], skins: Skins) {
        // SAFETY: `new` got a model, for which all lists exist when they are used.
        unsafe {
            if (*self.model).skin_count < 1 {
                (*self.model).skin_count = 1;
            }
            self.set_still_skins();
            self.set_surfaces(
                surfaces
                    .iter()
                    .map(|surface| [surface.vertices, surface.triangles]),
            );
            let textures = self.allocate_textures(length((*self.model).skin_count));
            self.link_textures();
            for (i, surface) in surfaces.iter().enumerate() {
                let (name, material) = (to_c(surface.name), to_c(surface.material));
                Mod_BuildAliasSkinsFromSkinFiles(
                    textures.add(i),
                    skins.0,
                    name.as_ptr(),
                    material.as_ptr(),
                );
            }
            drop(skins);
            Mod_MakeSortedSurfaces(self.model);
        }
    }

    /// Checks the triangles from `first` on, for some vertices.
    fn check_elements(self, [first_vertex, vertices]: [c_int; 2], [first, count]: [c_int; 2]) {
        // SAFETY: the mesh has these triangles.
        unsafe {
            let mesh = &(*self.model).mesh;
            let short = mesh.short_elements.cast_mut();
            Mod_ValidateElements(
                mesh.elements.cast_mut().add(length(first)),
                if short.is_null() {
                    short
                } else {
                    short.add(length(first))
                },
                count,
                first_vertex,
                vertices,
                FILE.as_ptr(),
                line!() as c_int,
            );
        }
    }

    /// Calculates normals.
    fn build_normals(self) {
        // SAFETY: the mesh has all of these lists.
        unsafe {
            let mesh = &(*self.model).mesh;
            Mod_BuildNormals(
                0,
                mesh.vertex_count,
                mesh.triangle_count,
                mesh.vertices,
                mesh.elements,
                mesh.normals.cast_mut(),
                r_smoothnormals_areaweighting.integer != 0,
            );
        }
    }

    /// Calculates the directions of the texture's axes.
    fn build_tangents(self) {
        // SAFETY: the mesh has all of these lists.
        unsafe {
            let mesh = &(*self.model).mesh;
            let [tangents, bitangents] = mesh.tangents;
            Mod_BuildTextureVectorsFromNormals(
                0,
                mesh.vertex_count,
                mesh.triangle_count,
                mesh.vertices,
                mesh.texcoords,
                mesh.normals,
                mesh.elements,
                tangents.cast_mut(),
                bitangents.cast_mut(),
                r_smoothnormals_areaweighting.integer != 0,
            );
        }
    }

    /// Sets how much space the model needs.
    fn set_bounds(self, bounds: FrameBounds) {
        let FrameBounds {
            mins,
            maxs,
            yaw_radius,
            radius,
        } = bounds;
        // SAFETY: `new` got a model.
        unsafe {
            (*self.model).bounds = [
                Bounds { mins, maxs },
                Bounds {
                    mins: [-yaw_radius, -yaw_radius, mins[2]],
                    maxs: [yaw_radius, yaw_radius, maxs[2]],
                },
                Bounds {
                    mins: [-radius; 3],
                    maxs: [radius; 3],
                },
            ];
            (*self.model).radius = radius;
            (*self.model).radius_squared = radius * radius;
        }
    }

    /// Finds out how much space all frames together need. Returns whether they differ.
    fn find_bounds(self) -> bool {
        // SAFETY: the model has everything that its function for moving vertices needs.
        unsafe {
            let count = length((*self.model).mesh.vertex_count);
            let mut vertices: Vec<Vec3> = vec![[0.0; 3]; count];
            let mut first: Vec<Vec3> = Vec::new();
            let mut extent = Extent::default();
            let mut differs = false;
            for frame in 0..(*self.model).pose_count {
                let frames = only(frame);
                let frames = frames.as_ptr().cast();
                move_vertices(self.model, frames, ptr::null(), vertices.as_mut_ptr());
                if frame == 0 {
                    first.clone_from(&vertices);
                } else if !differs {
                    let pairs = first.as_flattened().iter().zip(vertices.as_flattened());
                    differs = pairs.into_iter().any(|(a, b)| a.to_bits() != b.to_bits());
                }
                extent.add(&vertices);
            }
            self.set_bounds(extent.finish());
            differs
        }
    }

    /// Makes the tree for traces of the first frame. If the model doesn't move, all traces use it.
    fn finish(self, animated: bool) {
        // SAFETY: the model is loaded except for this.
        unsafe {
            let model = self.model;
            (*model).mesh.animated = forced_animation().unwrap_or(animated);
            Mod_MakeCollisionBIH(model, true, &raw mut (*model).collision_tree);
            if !(*model).mesh.animated {
                (*model).trace_box = Some(Mod_CollisionBIH_TraceBox as TraceBox);
                (*model).trace_brush = Some(Mod_CollisionBIH_TraceBrush as TraceBrush);
                (*model).trace_line = Some(Mod_CollisionBIH_TraceLine as TraceLine);
                (*model).trace_point = Some(Mod_CollisionBIH_TracePoint_Mesh as TracePoint);
                (*model).point_contents = Mod_CollisionBIH_PointSuperContents_Mesh as *const c_void;
            }
        }
    }

    /// Loads a model that moves with its bones.
    fn load_skeletal(self, file: &dyn SkeletalFile, kind: Skeletal) {
        // SAFETY: a model is loaded now.
        let skins = unsafe { Skins::load() };
        self.set_functions(move_skeletal);
        let contents = file.contents();
        let sizes = contents.sizes;
        let pool = self.pool;

        let vertices = sizes.vertices;
        let if_true = |condition: bool, count: usize| if condition { count } else { 0 };
        let weighted = if_true(sizes.weights, vertices);
        let mut positions = PoolArray::new(pool, vertices);
        let mut normals = PoolArray::new(pool, vertices);
        let mut tangents = [(); 2].map(|()| PoolArray::new(pool, vertices));
        let mut texcoords = PoolArray::new(pool, vertices);
        let mut colors = PoolArray::new(pool, if_true(sizes.colors, vertices));
        let mut blends = PoolArray::new(pool, weighted);
        let mut influences = [(); 2].map(|()| PoolArray::new(pool, weighted));
        let mut inverses = PoolArray::new(pool, sizes.bones);
        let mut elements = PoolArray::new(pool, sizes.triangles);
        let pose_count = sizes.poses.saturating_mul(sizes.bones);
        let mut poses = PoolArray::new(pool, pose_count);
        // SAFETY: these are the sizes.
        let combinations = unsafe {
            let [tangents, bitangents] = &mut tangents;
            let [bones, shares] = &mut influences;
            file.read(&mut Parts {
                positions: positions.get_mut(vertices),
                normals: normals.get_mut(vertices),
                tangents: [tangents.get_mut(vertices), bitangents.get_mut(vertices)],
                texcoords: texcoords.get_mut(vertices),
                colors: colors.get_mut(if_true(sizes.colors, vertices)),
                blends: blends.get_mut(weighted),
                influences: [bones.get_mut(weighted), shares.get_mut(weighted)],
                inverses: inverses.get_mut(sizes.bones),
                elements: elements.get_mut(sizes.triangles),
                poses: poses.get_mut(pose_count),
            })
        };
        // SAFETY: as above.
        let short = short_elements(pool, unsafe { elements.get(sizes.triangles) }, vertices);

        let bones = pool.list::<Bone>(contents.bones.len());
        // SAFETY: there is room for all bones, and `new` got a model.
        unsafe {
            for (i, bone) in contents.bones.iter().enumerate() {
                copy_name(&raw mut (*bones.add(i)).name, bone.name, self.function);
                (*bones.add(i)).flags = bone.flags;
                (*bones.add(i)).parent = bone.parent;
            }
            let model = self.model;
            (*model).bones = bones;
            (*model).bone_count = sizes.bones as c_int;
            (*model).base_pose_inverse = inverses.leak();
            (*model).poses = poses.leak();
            (*model).pose_count = sizes.poses as c_int;
            (*model).pose_scale = contents.pose_scale;
            (*model).pose_scale_inverse = contents.inverse_scale();
            let mesh = &mut (*model).mesh;
            mesh.vertex_count = vertices as c_int;
            mesh.triangle_count = sizes.triangles as c_int;
            mesh.vertices = positions.leak();
            mesh.normals = normals.leak();
            mesh.tangents = tangents.map(|list| list.leak().cast_const());
            mesh.texcoords = texcoords.leak();
            mesh.colors = colors.leak();
            mesh.elements = elements.leak();
            mesh.short_elements = short;
            mesh.blends = blends.leak();
            mesh.skeletal = influences.map(|list| list.leak().cast_const());
            mesh.blend_count = combinations.len() as c_int;
            let bytes = combinations
                .iter()
                .map(|weights| [weights.bones, weights.influences]);
            mesh.blend_weights = collect(pool, combinations.len(), bytes).cast();
        }

        self.set_scenes(&contents.scenes, self.function);
        self.set_named_surfaces(&contents.surfaces, skins);
        if kind == Skeletal::Separate {
            for surface in &contents.surfaces {
                self.check_elements(surface.vertices, surface.triangles);
            }
        } else {
            self.check_elements([0, vertices as c_int], [0, sizes.triangles as c_int]);
        }
        if !contents.normals {
            self.build_normals();
        }
        if !contents.tangents {
            self.build_tangents();
        }
        let mut animated = match contents.bounds {
            Some(bounds) => {
                self.set_bounds(bounds);
                false
            }
            None => self.find_bounds(),
        };
        if kind == Skeletal::ByBones {
            let scenes = &contents.scenes;
            animated = sizes.bones > 1 || scenes.len() > 1 || scenes[0].frame_count > 1;
        }
        self.finish(animated);
    }

    /// Finds the vertices of the first frame, and the directions of the texture's axes for all.
    fn build_morphs(self) {
        // SAFETY: the model has the vertices of all frames, and everything for its triangles.
        unsafe {
            let model = self.model;
            let count = length((*model).mesh.vertex_count);
            let frames = length((*model).mesh.morph_frames);
            let mesh = &mut (*model).mesh;
            mesh.vertices = PoolArray::<Vec3>::new(self.pool, count).leak();
            mesh.normals = PoolArray::<Vec3>::new(self.pool, count).leak();
            let axes = [(); 2].map(|()| PoolArray::<Vec3>::new(self.pool, count));
            mesh.tangents = axes.map(|list| list.leak().cast_const());
            let total = count.saturating_mul(frames);
            let packed: *mut [[i8; 3]; 2] = PoolArray::<[[i8; 3]; 2]>::new(self.pool, total).leak();
            mesh.morph_tangents = packed;
            // Backwards, so that the first frame is what stays.
            for frame in (0..frames).rev() {
                let mix = only(frame as c_int);
                if let Some(animate) = (*model).animate {
                    let mix = mix.as_ptr().cast();
                    let vertices = (*model).mesh.vertices.cast_mut();
                    let normals = (*model).mesh.normals.cast_mut();
                    let (skeleton, none) = (ptr::null(), ptr::null_mut());
                    animate(model, mix, skeleton, vertices, normals, none, none);
                }
                self.build_tangents();
                let axes = (*model).mesh.tangents.map(|axis| slice(axis, count));
                for (i, (&s, &t)) in axes[0].iter().zip(axes[1]).enumerate() {
                    let both = [s, t].map(|axis| axis.map(|x| to_signed_byte(x * 127.0)));
                    packed.add(frame * count + i).write(both);
                }
            }
        }
    }

    /// Sets the triangles and texture coordinates of a model without bones.
    fn set_mesh(
        self,
        elements: PoolArray<Triangle>,
        texcoords: PoolArray<[f32; 2]>,
        sizes: [usize; 3],
    ) {
        let [vertices, triangles, frames] = sizes;
        // SAFETY: there are this many triangles, and `new` got a model.
        unsafe {
            let short = short_elements(self.pool, elements.get(triangles), vertices);
            let mesh = &mut (*self.model).mesh;
            mesh.vertex_count = vertices as c_int;
            mesh.triangle_count = triangles as c_int;
            mesh.elements = elements.leak();
            mesh.short_elements = short;
            mesh.texcoords = texcoords.leak();
            mesh.morph_frames = frames as c_int;
            (*self.model).pose_count = frames as c_int;
        }
    }

    /// Sets what `MF_` bits mean, by the places that they have as `EF_` bits.
    fn set_effects(self, flags: c_int) {
        let flags = flags as c_uint;
        // SAFETY: `new` got a model.
        unsafe { (*self.model).effects = (flags & 255) << 24 | flags & 0x00FF_FF00 };
    }

    /// The name of the model.
    fn name(self) -> *const c_char {
        // SAFETY: `new` got a model.
        unsafe { (&raw const (*self.model).name).cast() }
    }

    /// Loads the image that a look of a Quake model has, or one that replaces it.
    ///
    /// # Safety
    ///
    /// `texture` must be a texture of the model, and the image must have this size.
    unsafe fn load_image(self, texture: *mut Texture, name: &CStr, image: &[u8], size: [c_int; 2]) {
        let [width, height] = size;
        // SAFETY: the caller guarantees this.
        unsafe {
            let pool = (*self.model).pool;
            let flags = texture_flags(ALPHA | COMPRESS);
            let name = name.as_ptr();
            if Mod_LoadTextureFromQ3Shader(
                pool,
                self.name(),
                texture,
                name,
                false,
                false,
                flags,
                WALL,
            ) {
                return;
            }
            let glow = r_fullbrights.integer;
            let flags = texture_flags(0);
            let skin =
                R_SkinFrame_LoadInternalQuake(name, flags, 1, glow, image.as_ptr(), width, height);
            Mod_LoadCustomMaterial(pool, texture, name, SOLID, WALL, skin);
        }
    }

    /// Loads the looks of a Quake model from its file, and more from images.
    fn load_quake_skins(self, file: &Mdl) {
        let name = move |numbers: &str| {
            let mut out = [0; 128];
            // SAFETY: there is room for this many, and the format fits both texts.
            unsafe {
                let numbers = to_c(numbers.as_bytes());
                let format = c"%s_%s".as_ptr();
                dpsnprintf(
                    out.as_mut_ptr(),
                    out.len(),
                    format,
                    self.name(),
                    numbers.as_ptr(),
                );
            }
            out
        };
        // SAFETY: names end with a zero.
        let as_text = |name: &[c_char; 128]| unsafe { CStr::from_ptr(name.as_ptr()) }.to_owned();

        // Images can add looks that the file doesn't have.
        let first = file.skins.len();
        let more = (first..).map_while(|i| {
            let name = as_text(&name(&i.to_string()));
            let flags = texture_flags(ALPHA | COMPRESS);
            // SAFETY: the name is a C string.
            let skin = unsafe { R_SkinFrame_LoadExternal(name.as_ptr(), flags, false, false) };
            (!skin.is_null()).then_some((name, skin))
        });
        let more: Vec<_> = more.collect();
        let image_count: usize = file.skins.iter().map(|skin| skin.images.len()).sum();

        let scenes = self.pool.list::<model::Scene>(first + more.len());
        // Each look needs a texture.
        let last = file.skins.last();
        let is_missing = more.is_empty() && last.is_none_or(|skin| skin.images.is_empty());
        let textures = self.allocate_textures(image_count + more.len() + usize::from(is_missing));
        let mut count = 0;
        // SAFETY: there is room for all looks and images, and `new` got a model.
        unsafe {
            (*self.model).skin_scenes = scenes;
            (*self.model).skin_count = (first + more.len()) as c_int;
            for (i, skin) in file.skins.iter().enumerate() {
                if let Some(text) = &skin.warning {
                    let text = to_c(text.as_bytes());
                    Con_Printf(c"%s%s".as_ptr(), self.name(), text.as_ptr());
                }
                let scene = scenes.add(i);
                copy_name(
                    &raw mut (*scene).name,
                    format!("skin {i}").as_bytes(),
                    self.function,
                );
                (*scene).first_frame = count as c_int;
                (*scene).frame_count = skin.images.len() as c_int;
                (*scene).frame_rate = skin.frame_rate;
                (*scene).loops = 1;
                for (j, image) in skin.images.iter().enumerate() {
                    let name = if skin.images.len() > 1 {
                        name(&format!("{i}_{j}"))
                    } else {
                        name(&i.to_string())
                    };
                    self.load_image(textures.add(count), &as_text(&name), image, file.skin_size);
                    count += 1;
                }
            }
            for (i, (name, skin)) in more.iter().enumerate() {
                let pool = (*self.model).pool;
                Mod_LoadCustomMaterial(
                    pool,
                    textures.add(count),
                    name.as_ptr(),
                    SOLID,
                    WALL,
                    *skin,
                );
                let scene = scenes.add(first + i);
                copy_name(&raw mut (*scene).name, name.to_bytes(), self.function);
                (*scene).first_frame = count as c_int;
                (*scene).frame_count = 1;
                (*scene).frame_rate = 10.0;
                (*scene).loops = 1;
                count += 1;
            }
            if is_missing {
                let (pool, missing) = ((*self.model).pool, R_SkinFrame_LoadMissing());
                let texture = textures.add(count);
                Mod_LoadCustomMaterial(pool, texture, self.name(), SOLID, WALL, missing);
            }
        }
    }

    /// Loads a Quake model.
    fn load_mdl(self, file: &[u8]) -> Result<(), Problem> {
        let mut file = Mdl::open(file)?;
        self.set_format(c"MDL");
        self.set_functions(move_mdl);
        self.set_effects(file.flags);
        let print = |text: &str| {
            // SAFETY: a model is loaded now.
            unsafe { warn(Subject::Model, &[0; 128], text) };
        };
        // SAFETY: a model is loaded now, and the triangles are as many as the function is told.
        unsafe {
            (*self.model).sync = file.sync;
            (*self.model).mesh.morph_scale = file.scale;
            let name = CStr::from_ptr(self.name()).to_bytes();
            let list = crate::raw::text(r_nolerp_list.string);
            if name.is_empty() || list.windows(name.len()).any(|part| part == name) {
                (*self.model).no_blending = true;
            }
            Mod_ValidateElements(
                file.elements.as_mut_ptr(),
                ptr::null_mut(),
                file.elements.len() as c_int,
                0,
                file.vertex_count,
                FILE.as_ptr(),
                line!() as c_int,
            );
        }
        file.split_vertices();
        let (vertices, triangles) = (file.texcoords.len(), file.elements.len());
        let frames = file.pose_count();
        let elements = to_array(self.pool, &file.elements);
        let texcoords = to_array(self.pool, &file.texcoords);
        self.set_mesh(elements, texcoords, [vertices, triangles, frames]);
        file.frame_warnings.iter().for_each(|text| print(text));
        self.set_scenes(&file.scenes, c"Mod_MDL_LoadFrames");
        let total = vertices * frames;
        let mut list = PoolArray::<ByteVertex>::new(self.pool, total);
        // SAFETY: it has this many, and `new` got a model.
        unsafe {
            file.read_vertices(list.get_mut(total));
            (*self.model).mesh.byte_vertices = list.leak();
        }
        let animated = self.find_bounds();
        self.build_morphs();

        self.set_surfaces([[[0, vertices as c_int], [0, triangles as c_int]]].into_iter());
        // SAFETY: a model is loaded now, which has one surface.
        unsafe {
            let skins = Skins::load();
            if skins.exist() {
                self.set_still_skins();
                let textures = self.allocate_textures(length((*self.model).skin_count));
                Mod_BuildAliasSkinsFromSkinFiles(
                    textures,
                    skins.0,
                    c"default".as_ptr(),
                    c"".as_ptr(),
                );
            } else {
                self.load_quake_skins(&file);
            }
        }
        self.link_textures();
        self.finish(animated);
        Ok(())
    }

    /// Loads a Quake 2 model.
    fn load_md2(self, file: &[u8]) -> Result<(), Problem> {
        // SAFETY: a model is loaded now.
        let mut print = |subject: Subject, text: &str| unsafe { warn(subject, &[0; 128], text) };
        let file = Md2::open(file, &mut print)?;
        self.set_format(c"MD2");
        self.set_functions(move_mdl);
        let (vertices, triangles) = (file.vertex_count(), file.elements.len());
        self.set_surfaces([[[0, vertices as c_int], [0, triangles as c_int]]].into_iter());

        // SAFETY: a model is loaded now, which has one surface.
        unsafe {
            let skins = Skins::load();
            if skins.exist() {
                let textures = self.allocate_textures(length((*self.model).skin_count));
                Mod_BuildAliasSkinsFromSkinFiles(
                    textures,
                    skins.0,
                    c"default".as_ptr(),
                    c"".as_ptr(),
                );
            } else {
                // Models of players name none.
                (*self.model).skin_count = file.skins.len().max(1) as c_int;
                let textures = self.allocate_textures(file.skins.len().max(1));
                let pool = (*self.model).pool;
                if file.skins.is_empty() {
                    let missing = R_SkinFrame_LoadMissing();
                    Mod_LoadCustomMaterial(pool, textures, self.name(), SOLID, WALL, missing);
                }
                for (i, skin) in file.skins.iter().enumerate() {
                    let name = to_c(skin);
                    let flags = texture_flags(ALPHA | COMPRESS);
                    Mod_LoadTextureFromQ3Shader(
                        pool,
                        self.name(),
                        textures.add(i),
                        name.as_ptr(),
                        true,
                        true,
                        flags,
                        WALL,
                    );
                }
            }
        }
        self.set_still_skins();
        self.link_textures();

        let frames = file.scenes.len();
        let mut texcoords = PoolArray::new(self.pool, vertices);
        // SAFETY: it has this many.
        file.read_texcoords(unsafe { texcoords.get_mut(vertices) }, &mut print);
        let elements = to_array(self.pool, &file.elements);
        self.set_mesh(elements, texcoords, [vertices, triangles, frames]);
        self.set_scenes(&file.scenes, self.function);
        let total = vertices * frames;
        let mut list = PoolArray::<ByteVertex>::new(self.pool, total);
        let scales = collect(self.pool, frames, file.scales.iter().copied());
        // SAFETY: it has this many, and `new` got a model.
        unsafe {
            file.read_vertices(list.get_mut(total));
            (*self.model).mesh.byte_vertices = list.leak();
            (*self.model).mesh.morph_scales = scales;
        }
        let animated = self.find_bounds();
        self.build_morphs();
        self.finish(animated);
        Ok(())
    }

    /// Loads a Quake 3 model.
    fn load_md3(self, file: &[u8]) -> Result<(), Problem> {
        let file = Md3::open(file)?;
        // SAFETY: a model is loaded now.
        let skins = unsafe { Skins::load() };
        self.set_format(c"MD3");
        self.set_functions(move_md3);
        self.set_effects(file.flags);
        self.set_scenes(&file.scenes, self.function);

        let frames = file.scenes.len();
        let tags = self.pool.list::<Tag>(file.tags().len());
        // SAFETY: there is room for all tags, and `new` got a model.
        unsafe {
            for (i, tag) in file.tags().enumerate() {
                copy_name(&raw mut (*tags.add(i)).name, tag.name, self.function);
                let transform = tag.transform;
                (*tags.add(i)).transform =
                    core::array::from_fn(|i| core::array::from_fn(|j| transform[i * 3 + j]));
            }
            (*self.model).tags = tags;
            (*self.model).tag_count = file.tag_count;
            (*self.model).tag_frames = frames as c_int;
        }

        let (vertices, triangles) = (file.vertex_count, file.triangle_count);
        let elements = to_array_from(self.pool, triangles, file.elements());
        let texcoords = to_array_from(self.pool, vertices, file.texcoords());
        self.set_mesh(elements, texcoords, [vertices, triangles, frames]);
        let total = vertices.saturating_mul(frames);
        let mut list = PoolArray::<Md3Vertex>::new(self.pool, total);
        // SAFETY: it has this many, and `new` got a model.
        unsafe {
            file.read_vertices(list.get_mut(total));
            (*self.model).mesh.md3_vertices = list.leak();
        }
        for surface in &file.surfaces {
            self.check_elements(surface.vertices, surface.triangles);
        }
        self.set_named_surfaces(&file.surfaces, skins);
        self.build_morphs();
        let animated = self.find_bounds();
        self.finish(animated);
        Ok(())
    }
}

/// How the formats with bones differ.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Skeletal {
    /// Whether it moves depends on its vertices in all frames.
    Normal,
    /// The same, and each surface only uses its own vertices.
    Separate,
    /// Whether it moves depends on the number of bones and frames.
    ByBones,
}

fn to_array<T: Plain>(pool: Pool, values: &[T]) -> PoolArray<T> {
    to_array_from(pool, values.len(), values.iter().copied())
}

fn to_array_from<T: Plain>(
    pool: Pool,
    count: usize,
    values: impl Iterator<Item = T>,
) -> PoolArray<T> {
    let mut list = PoolArray::new(pool, count);
    // SAFETY: it has this many.
    for (out, value) in unsafe { list.get_mut(count) }.iter_mut().zip(values) {
        *out = value;
    }
    list
}

/// Defines the functions that load a file of each format.
macro_rules! loaders {
    ($($(#[doc = $doc:literal])* $name:ident($loading:ident, $file:ident) $load:block)*) => {$(
        $(#[doc = $doc])*
        ///
        /// # Safety
        ///
        /// `loadmodel` must be a new model with a name and a pool, and `buffer` must have a file up
        /// to `end`. This may leave with `longjmp`.
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $name(
            _model: *mut Model,
            buffer: *mut c_void,
            end: *mut c_void,
        ) {
            /// Everything that owns memory is only in here.
            fn load($loading: Loading, $file: &[u8]) -> Result<(), Problem> {
                $load
            }
            let function = match CStr::from_bytes_with_nul(concat!(stringify!($name), "\0").as_bytes()) {
                Ok(name) => name,
                Err(_) => FILE,
            };
            // SAFETY: the caller guarantees this, and `load` has returned before `report`.
            unsafe { report(load(Loading::new(function), bytes(buffer, end)), None) };
        }
    )*};
}

loaders! {
    /// Loads a Quake model.
    Mod_IDP0_Load(loading, file) { loading.load_mdl(file) }
    /// Loads a Quake 2 model.
    Mod_IDP2_Load(loading, file) { loading.load_md2(file) }
    /// Loads a Quake 3 model.
    Mod_IDP3_Load(loading, file) { loading.load_md3(file) }
    /// Loads a Zymotic model.
    Mod_ZYMOTICMODEL_Load(loading, file) {
        loading.set_format(c"ZYM");
        loading.load_skeletal(&Zym::open(file)?, Skeletal::Normal);
        Ok(())
    }
    /// Loads a DarkPlaces model.
    Mod_DARKPLACESMODEL_Load(loading, file) {
        loading.set_format(c"DPM");
        loading.load_skeletal(&Dpm::open(file)?, Skeletal::Separate);
        Ok(())
    }
    /// Loads an Inter-Quake Model.
    Mod_INTERQUAKEMODEL_Load(loading, file) {
        loading.set_format(c"IQM");
        loading.load_skeletal(&Iqm::open(file)?, Skeletal::ByBones);
        Ok(())
    }
}

/// Loads a model of the Unreal Engine, whose animations are in a second file.
///
/// # Safety
///
/// As for [`Mod_IDP0_Load`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_PSKMODEL_Load(
    _model: *mut Model,
    buffer: *mut c_void,
    end: *mut c_void,
) {
    /// Everything that owns memory is only in here.
    ///
    /// # Safety
    ///
    /// A model must be loaded now.
    unsafe fn load(loading: Loading, file: &[u8], second: &[c_char; 128]) -> Result<(), Problem> {
        Psk::check(file)?;
        loading.set_format(c"PSK");
        // SAFETY: the caller guarantees this.
        let animations = unsafe { Contents::load(second.as_ptr()) };
        // SAFETY: as above.
        let mut print = |subject: Subject, text: &str| unsafe { warn(subject, second, text) };
        let mut verbose = |subject: Subject, text: &str| {
            // SAFETY: as above, and the format fits the texts.
            unsafe {
                let name = if subject == Subject::Animations {
                    second.as_ptr()
                } else {
                    loading.name()
                };
                Con_DPrintf(c"%s%s".as_ptr(), name, to_c(text.as_bytes()).as_ptr());
            }
        };
        // SAFETY: the engine only changes settings while nothing else uses them.
        let is_verbose = unsafe { developer_extra.integer != 0 };
        let file = Psk::open(
            file,
            animations.as_ref().map(Contents::bytes),
            &mut print,
            is_verbose.then_some(&mut verbose),
        )?;
        loading.load_skeletal(&file, Skeletal::Normal);
        Ok(())
    }
    // SAFETY: the caller guarantees this, and `load` has returned before `report`.
    unsafe {
        let loading = Loading::new(PSK);
        let mut second = [0; 128];
        FS_StripExtension(loading.name(), second.as_mut_ptr(), second.len());
        engine::dp__strlcat(
            second.as_mut_ptr(),
            c".psa".as_ptr(),
            second.len(),
            PSK.as_ptr(),
            line!(),
        );
        let result = load(loading, bytes(buffer, end), &second);
        report(result, Some(&second));
    }
}

// SAFETY: these are plain numbers.
unsafe impl Plain for ByteVertex {}
// SAFETY: as above.
unsafe impl Plain for Md3Vertex {}
// SAFETY: as above.
unsafe impl Plain for i8 {}
// SAFETY: as above.
unsafe impl Plain for i16 {}
