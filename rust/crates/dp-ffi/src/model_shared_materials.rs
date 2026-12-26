//! Replaces the functions of `model_shared.c` that load the materials of models, and the files that
//! give a model other materials.
//!
//! All material files are read when the first material is needed, see [`dp_model::materials`].

#![cfg_attr(feature = "oracle", allow(non_snake_case))]

use core::ffi::{CStr, c_char, c_int, c_long, c_uint, c_void};
use core::ptr::{self, NonNull};
use std::io::Write;
use std::sync::{Arc, Mutex, PoisonError};

use dp_model::materials::{
    Coordinates, Defaults, Engine, Layer, Library, MAX_CHANGES, MAX_FRAMES, Material, NAME_SIZE,
    Name, Relief, Rule, SORT_BY_DISTANCE, blend, effects, surface, text, texture_flags,
};

use crate::engine::{Con_DPrintf, Con_Printf, MAX_INPUTLINE, Setting, dp__strlcpy};
use crate::file::{Contents, Search};
use crate::model::{Model, Pass, SkinFrame, Texture};
use crate::pool::{Pool, PoolBox};

const FILE: &CStr = c"model_shared_materials.rs";

/// `MATERIALFLAG_`: how a surface is drawn.
mod flags {
    use super::c_int;
    pub const MESH_COLLISIONS: c_int = 1;
    pub const ALPHA: c_int = 2;
    pub const ADD: c_int = 4;
    pub const FULL_BRIGHT: c_int = 0x20;
    pub const WALL: c_int = 0x40;
    pub const SKY: c_int = 0x80;
    pub const NO_DRAW: c_int = 0x200;
    pub const ALPHA_TEST: c_int = 0x800;
    pub const BLENDED: c_int = 0x1000;
    pub const CUSTOM_BLEND: c_int = 0x2000;
    pub const NO_SHADOW: c_int = 0x4000;
    pub const NO_CULL_FACE: c_int = 0x1_0000;
    pub const WATER_SHADER: c_int = 0x4_0000;
    pub const REFRACTION: c_int = 0x8_0000;
    pub const REFLECTION: c_int = 0x10_0000;
    pub const CAMERA: c_int = 0x200_0000;
    pub const NO_LAMPS: c_int = 0x400_0000;
    pub const VERTEX_ALPHA: c_int = 0x800_0000;
    pub const VERTEX_COLOR: c_int = 0x2000_0000;
}

/// `SUPERCONTENTS_`: what happens to things that touch it.
mod contents {
    use super::c_int;
    pub const SOLID: c_int = 1;
    pub const WATER: c_int = 2;
    pub const SLIME: c_int = 4;
    pub const LAVA: c_int = 8;
    pub const SKY: c_int = 0x10;
    pub const NO_DROP: c_int = 0x80;
    pub const PLAYER_CLIP: c_int = 0x100;
    pub const MONSTER_CLIP: c_int = 0x200;
    pub const DO_NOT_ENTER: c_int = 0x400;
    pub const BOT_CLIP: c_int = 0x800;
    pub const OPAQUE: c_int = 0x1000;
}

/// `TEXF_ISWORLD` and `TEXF_ISSPRITE`
const TEXTURE_KIND: c_int = 0x4000 | 0x8000;
/// `Q3SURFACEFLAG_NODRAW`
const SURFACE_NO_DRAW: c_int = 0x80;
/// `Q3SURFACEFLAG_SKY`
const SURFACE_SKY: c_int = 4;

/// What a surface in a material file is for, and the flag in maps that means the same
/// (`Q3SURFACEFLAG_`).
const SURFACE_FLAGS: [(u32, c_int); 15] = [
    (surface::NODAMAGE, 1),
    (surface::SLICK, 2),
    (surface::SKY, SURFACE_SKY),
    (surface::NOIMPACT, 0x10),
    (surface::NOMARKS, 0x20),
    (surface::NODRAW, SURFACE_NO_DRAW),
    (surface::HINT, 0x100),
    (surface::NOLIGHTMAP, 0x400),
    (surface::POINTLIGHT, 0x800),
    (surface::METALSTEPS, 0x1000),
    (surface::NONSOLID, 0x4000),
    (surface::LIGHTFILTER, 0x8000),
    (surface::ALPHASHADOW, 0x1_0000),
    (surface::NODLIGHT, 0x2_0000),
    (surface::DUST, 0x4_0000),
];

const NOT_SOLID: usize = 7;
/// What a texture is made of. One that has any of the first [`NOT_SOLID`] isn't solid.
const CONTENTS: [(u32, c_int); 9] = [
    (surface::NONSOLID, 0),
    (surface::LAVA, contents::LAVA),
    (surface::SLIME, contents::SLIME),
    (surface::WATER, contents::WATER),
    (surface::PLAYERCLIP, contents::PLAYER_CLIP),
    (
        surface::BOTCLIP,
        contents::BOT_CLIP | contents::MONSTER_CLIP,
    ),
    (surface::SKY, contents::SKY),
    (surface::DONOTENTER, contents::DO_NOT_ENTER),
    (surface::NODROP, contents::NO_DROP),
];

unsafe extern "C" {
    /// The model that is loaded now, or null.
    static loadmodel: *mut Model;
    static com_token: [c_char; MAX_INPUTLINE as usize];
    static mut cvars_all: c_void;
    static developer_loading: Setting;
    static developer_extra: Setting;
    static developer_insane: Setting;
    static mod_noshader_default_offsetmapping: Setting;
    static mod_q3shader_default_offsetmapping: Setting;
    static mod_q3shader_default_offsetmapping_scale: Setting;
    static mod_q3shader_default_offsetmapping_bias: Setting;
    static mod_q3shader_default_polygonoffset: Setting;
    static mod_q3shader_default_polygonfactor: Setting;
    static mod_q3shader_default_refractive_index: Setting;
    static mod_q3shader_force_addalpha: Setting;
    static mod_q3shader_force_terrain_alphaflag: Setting;

    /// Reads the next word of a text to [`com_token`], and moves `text` behind it. At the end of the
    /// text, this returns false and `text` is null.
    fn COM_ParseToken_QuakeC(text: *mut *const c_char, lines: bool) -> bool;
    fn Cvar_VariableValue(settings: *mut c_void, name: *const c_char, flags: c_uint) -> f32;
    fn Bridge_IsDedicated() -> bool;
    fn Mod_Q2BSP_SuperContentsFromNativeContents(contents: c_int) -> c_int;
    /// Loads a texture. Returns null if there is none and `fallback` isn't set.
    fn R_SkinFrame_LoadExternal(
        name: *const c_char,
        texture_flags: c_int,
        complain: bool,
        fallback: bool,
    ) -> *const SkinFrame;
    fn R_SkinFrame_LoadMissing() -> *const SkinFrame;
    fn R_SkinFrame_PurgeSkinFrame(skin: *mut c_void);
    fn R_GetCubemap(name: *const c_char) -> *const c_void;
    fn atof(text: *const c_char) -> f64;
    fn strtol(text: *const c_char, end: *mut *mut c_char, base: c_int) -> c_long;
}

impl Pass {
    /// A layer with a texture, or without one.
    fn new(skin: *const SkinFrame) -> Self {
        let mut skins = [ptr::null(); MAX_FRAMES];
        skins[0] = skin;
        Self {
            alpha_test: false,
            frame_rate: 0.0,
            frame_count: 1,
            skins,
            blend: [blend::ONE, blend::ZERO],
            color: Rule::default(),
            opacity: Rule::default(),
            coordinates: Coordinates {
                kind: dp_model::materials::COORDINATES_OF_TEXTURE,
                ..Coordinates::default()
            },
            changes: [Rule::default(); MAX_CHANGES],
        }
    }

    /// Loads the textures of a layer.
    fn load(layer: &Layer, texture_flags: c_int) -> Self {
        let mut pass = Self {
            alpha_test: layer.alpha_test,
            frame_rate: layer.frame_rate.get(),
            frame_count: layer.textures.len() as c_int,
            blend: layer.blend,
            color: layer.color,
            opacity: layer.opacity,
            coordinates: layer.coordinates,
            ..Self::new(ptr::null())
        };
        let known = layer.changes.iter().filter(|change| change.kind != 0);
        for (place, change) in pass.changes.iter_mut().zip(known) {
            *place = *change;
        }
        for (place, name) in pass.skins.iter_mut().zip(&layer.textures) {
            let name = with_zero(name);
            // SAFETY: the name is a C string.
            *place = unsafe { R_SkinFrame_LoadExternal(name.as_ptr(), texture_flags, false, true) };
        }
        pass
    }
}

/// A name as a C string.
fn with_zero(name: &[u8]) -> std::ffi::CString {
    let end = name.iter().position(|&byte| byte == 0);
    std::ffi::CString::new(&name[..end.unwrap_or(name.len())]).unwrap_or_default()
}

/// The materials of the game. `None` if they have to be read again.
static LIBRARY: Mutex<Option<Library>> = Mutex::new(None);

/// A file that is read, and the engine's functions for it.
struct Source<'a> {
    /// Null at the end.
    next: *const c_char,
    /// The file.
    _contents: &'a Contents,
}

impl<'a> Source<'a> {
    fn new(contents: &'a Contents) -> Self {
        Self {
            // The engine has put a zero behind it.
            next: contents.bytes().as_ptr().cast(),
            _contents: contents,
        }
    }
}

impl Engine for Source<'_> {
    fn word(&mut self, word: &mut Vec<u8>, lines: bool) -> bool {
        word.clear();
        // SAFETY: the text is in the file, ends with a zero, or is null. Nothing else uses the
        // word meanwhile.
        unsafe {
            let found = COM_ParseToken_QuakeC(&mut self.next, lines);
            word.extend_from_slice(CStr::from_ptr((&raw const com_token).cast()).to_bytes());
            found
        }
    }

    fn number(&self, text: &Name) -> f64 {
        // SAFETY: names end with a zero.
        unsafe { atof(text.as_ptr().cast()) }
    }

    fn flags(&self, text: &[u8]) -> i32 {
        // SAFETY: a C string.
        unsafe { strtol(with_zero(text).as_ptr(), ptr::null_mut(), 0) as i32 }
    }

    fn setting(&self, name: &Name) -> f32 {
        // SAFETY: names end with a zero.
        unsafe { Cvar_VariableValue(&raw mut cvars_all, name.as_ptr().cast(), !0) }
    }

    fn debug(&self, message: &[u8]) {
        // SAFETY: the format needs one text.
        unsafe { Con_DPrintf(c"%s".as_ptr(), with_zero(message).as_ptr()) };
    }

    fn warn(&self, message: &[u8]) {
        // SAFETY: the format needs one text.
        unsafe { Con_Printf(c"%s".as_ptr(), with_zero(message).as_ptr()) };
    }

    fn warn_cut(&self, name: &[u8]) {
        copy_text(&mut [0; NAME_SIZE], name, c"Mod_LoadQ3Shaders");
    }

    fn prints_all(&self) -> bool {
        // SAFETY: only this thread changes settings.
        unsafe { developer_insane.integer != 0 }
    }
}

/// The technique of `OFFSETMAPPING_` that a setting chooses.
///
/// # Safety
///
/// Only the main thread may call this.
unsafe fn technique(setting: *const Setting) -> c_int {
    // SAFETY: the caller guarantees this.
    c_int::from(unsafe { (*setting).value } != 0.0)
}

/// Reads all material files.
///
/// # Safety
///
/// Only the main thread may call this.
unsafe fn load_library() -> Library {
    let mut library = Library::default();
    // SAFETY: the names are C strings, and the caller guarantees the rest.
    unsafe {
        let defaults = Defaults {
            relief: Relief {
                technique: technique(&raw const mod_q3shader_default_offsetmapping),
                scale: mod_q3shader_default_offsetmapping_scale.value.into(),
                bias: mod_q3shader_default_offsetmapping_bias.value.into(),
            },
            polygon_offset: [
                mod_q3shader_default_polygonfactor.value.into(),
                mod_q3shader_default_polygonoffset.value.into(),
            ],
            forces_terrain_alpha: mod_q3shader_force_terrain_alphaflag.integer != 0,
            forces_add_alpha: mod_q3shader_force_addalpha.integer != 0,
        };
        if let Some(file) = Contents::load(c"scripts/custinfoparms.txt".as_ptr()) {
            library.read_flags(&mut Source::new(&file));
        }
        if let Some(search) = Search::new(c"scripts/*.shader".as_ptr(), false) {
            for (index, name) in search.names().enumerate() {
                if let Some(file) = Contents::load(name.as_ptr()) {
                    let source = &mut Source::new(&file);
                    library.read(source, name.to_bytes(), index == 0, &defaults);
                }
            }
        }
    }
    library
}

/// The material with this name, or `None`.
///
/// # Safety
///
/// Only the main thread may call this.
unsafe fn find(name: &[u8]) -> Option<Arc<Material>> {
    let mut library = LIBRARY.lock().unwrap_or_else(PoisonError::into_inner);
    // SAFETY: the caller guarantees this.
    let library = library.get_or_insert_with(|| unsafe { load_library() });
    library.get(name)
}

/// Forgets all materials, so that the files are read again.
#[unsafe(no_mangle)]
pub extern "C" fn Mod_FreeQ3Shaders() {
    *LIBRARY.lock().unwrap_or_else(PoisonError::into_inner) = None;
}

/// Reads all material files, if they haven't been read yet.
///
/// # Safety
///
/// Only the main thread may call this.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_LoadQ3Shaders() {
    let mut library = LIBRARY.lock().unwrap_or_else(PoisonError::into_inner);
    // SAFETY: the caller guarantees this.
    library.get_or_insert_with(|| unsafe { load_library() });
}

/// Makes a layer that shows a texture.
///
/// # Safety
///
/// `pool` must be a memory pool.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_CreateShaderPass(
    pool: *mut c_void,
    skin: *const SkinFrame,
) -> *mut Pass {
    // SAFETY: the caller guarantees this.
    let pool = unsafe { Pool::new(pool, FILE) };
    PoolBox::new(pool, Pass::new(skin)).into_raw().as_ptr()
}

/// Copies a text. If there isn't enough room, the end is missing and a warning is printed, in which
/// `function` is what did this.
fn copy_text(out: &mut [u8], text: &[u8], function: &CStr) {
    let text = with_zero(text);
    let [to, from] = [out.as_mut_ptr().cast(), text.as_ptr().cast_mut()];
    // SAFETY: there is room for so many bytes, which can't be none, and these are C strings.
    unsafe { dp__strlcpy(to, from, out.len(), function.as_ptr(), line!()) };
}

impl Texture {
    /// Sets what all materials have in common.
    ///
    /// # Safety
    ///
    /// Only the main thread may call this.
    unsafe fn reset(&mut self) {
        self.base_alpha = 1.0;
        // SAFETY: the caller guarantees this.
        self.offset_mapping = unsafe { technique(&raw const mod_noshader_default_offsetmapping) };
        self.offset_scale = 1.0;
        self.offset_bias = 0.0;
        self.specular_scale = 1.0;
        self.specular_power_scale = 1.0;
        self.ambient = 0.0;
        self.transparent_sort = SORT_BY_DISTANCE;
    }

    /// Uses a material, except for its layers.
    fn apply(&mut self, material: &Material) {
        let has = |flag: u32| material.surface & flag != 0;
        let layers = material.used_layers();
        self.base_material = if has(surface::SKY) {
            flags::SKY
        } else if self.surface_flags & SURFACE_NO_DRAW != 0 || layers.is_empty() {
            flags::NO_DRAW | flags::NO_SHADOW
        } else {
            flags::WALL
        };
        // This also counts if the material isn't used.
        if material
            .layers
            .first()
            .is_some_and(|layer| layer.alpha_test)
        {
            self.base_material |= flags::ALPHA_TEST | flags::NO_SHADOW;
        }
        for (effect, flag) in [
            (effects::TWO_SIDED, flags::NO_SHADOW | flags::NO_CULL_FACE),
            (effects::REFRACTION, flags::REFRACTION),
            (effects::REFLECTION, flags::REFLECTION),
            (effects::WATER, flags::WATER_SHADER),
            (effects::CAMERA, flags::CAMERA),
        ] {
            if material.effects & effect != 0 {
                self.base_material |= flag;
            }
        }
        if material.effects & effects::POLYGON_OFFSET != 0 {
            for (sum, offset) in self.polygon_offsets.iter_mut().zip(material.polygon_offset) {
                *sum += offset.get();
            }
        }
        self.custom_blend = layers
            .first()
            .map_or([blend::ONE, blend::ZERO], |layer| layer.blend);
        self.transparent_sort = material.sort;
        self.base_material |= match self.custom_blend {
            [blend::ONE, blend::ZERO] => 0,
            [blend::ONE | blend::SRC_ALPHA, blend::ONE] => {
                flags::ADD | flags::BLENDED | flags::NO_SHADOW
            }
            [blend::SRC_ALPHA, blend::ONE_MINUS_SRC_ALPHA] => {
                flags::ALPHA | flags::BLENDED | flags::NO_SHADOW
            }
            _ => flags::CUSTOM_BLEND | flags::FULL_BRIGHT | flags::BLENDED | flags::NO_SHADOW,
        };
        if !material.is_lit {
            self.base_material |= flags::FULL_BRIGHT;
        }
    }

    /// Loads the layers of a material.
    ///
    /// # Safety
    ///
    /// `pool` must be a memory pool. The flags are those of [`Mod_LoadTextureFromQ3Shader`].
    unsafe fn load_layers(
        &mut self,
        pool: *mut c_void,
        material: &Material,
        texture_flags: c_int,
        material_flags: c_int,
    ) {
        let has_vertex_color = material_flags & flags::VERTEX_COLOR != 0;
        let Some(order) = material.order(has_vertex_color) else {
            return;
        };
        if order.uses_vertex_color {
            self.base_material |= flags::VERTEX_COLOR | flags::VERTEX_ALPHA;
        }
        // The model decides whether its textures can be made smaller.
        let optional = texture_flags::PICMIP | texture_flags::COMPRESS;
        let mask = !optional | (texture_flags & optional);
        let empty = Layer::default();
        let first = [order.main].into_iter().chain(order.background);
        let start = first.clone().count();
        let end = start + order.before.len();
        let all = first.chain(order.before).chain(order.after);
        let mut count = 0;
        // SAFETY: the caller guarantees this.
        let pool = unsafe { Pool::new(pool, FILE) };
        for (place, index) in self.passes.iter_mut().zip(all) {
            let layer = material.layers.get(index).unwrap_or(&empty);
            let layer_flags = (layer.flags & mask) | (texture_flags & TEXTURE_KIND);
            let pass = PoolBox::new(pool, Pass::load(layer, layer_flags));
            *place = pass.into_raw().as_ptr();
            count += 1;
        }
        self.pass = self.passes[0];
        if order.background.is_some() {
            self.background_pass = self.passes[1];
        }
        // Nothing sets the end of the layers that come after the others, and nothing draws them,
        // see bug 229 in KNOWN_BUGS.md.
        let [before_start, before_end, after_start, _] = &mut self.pass_ranges;
        *before_start = start as u8;
        *before_end = end as u8;
        *after_start = count;
    }

    /// Uses the rest of a material.
    ///
    /// # Safety
    ///
    /// Only the main thread may call this.
    unsafe fn apply_effects(&mut self, material: &Material) {
        let has = |flag: u32| material.surface & flag != 0;
        if material.shadow {
            self.base_material &= !flags::NO_SHADOW;
        }
        for (is_set, flag) in [
            (material.no_shadow, flags::NO_SHADOW),
            (material.no_lamps, flags::NO_LAMPS),
            (material.has_vertex_alpha, flags::VERTEX_ALPHA),
            (material.mesh_collisions, flags::MESH_COLLISIONS),
        ] {
            if is_set {
                self.base_material |= flag;
            }
        }
        self.deforms = Default::default();
        for (place, deform) in self.deforms.iter_mut().zip(&material.deforms) {
            *place = *deform;
        }
        self.reflection = material.reflection;
        self.offset_mapping = material.relief.technique;
        self.offset_scale = material.relief.scale.get();
        self.offset_bias = material.relief.bias.get();
        self.specular_scale = material.gloss.get();
        self.specular_power_scale = material.gloss_exponent.get();
        self.ambient = material.ambient.get();
        // SAFETY: the caller guarantees this, and the name ends with a zero.
        unsafe {
            self.refractive_index = mod_q3shader_default_refractive_index.value;
            if material.cube[0] != 0 {
                self.reflection_cube = R_GetCubemap(material.cube.as_ptr().cast());
            }
        }

        let is_solid = !CONTENTS[..NOT_SOLID].iter().any(|(flag, _)| has(*flag));
        self.contents = if is_solid {
            contents::SOLID | contents::OPAQUE
        } else {
            0
        };
        for (_, contents) in CONTENTS.iter().filter(|(flag, _)| has(*flag)) {
            self.contents |= contents;
        }
        self.surface_flags = material.surface_flags;
        for (_, flag) in SURFACE_FLAGS.iter().filter(|(flag, _)| has(*flag)) {
            self.surface_flags |= flag;
        }
    }

    /// Prints a message for developers, with the name of the model.
    ///
    /// # Safety
    ///
    /// Only the main thread may call this, the texts must be C strings, and `format` needs two.
    unsafe fn log(&self, format: &CStr, model: *const c_char, name: *const c_char) {
        // SAFETY: the caller guarantees this.
        unsafe {
            if developer_extra.integer != 0 {
                Con_DPrintf(format.as_ptr(), model, name);
            }
        }
    }

    /// Shows a texture without a material file. Returns whether there is one.
    ///
    /// # Safety
    ///
    /// As for [`Mod_LoadTextureFromQ3Shader`].
    unsafe fn load_image(
        &mut self,
        pool: *mut c_void,
        fallback: bool,
        texture_flags: c_int,
        material_flags: c_int,
    ) -> bool {
        (self.base_material, self.contents) = if self.surface_flags & SURFACE_NO_DRAW != 0 {
            (flags::NO_DRAW | flags::NO_SHADOW, contents::SOLID)
        } else if self.surface_flags & SURFACE_SKY != 0 {
            (flags::SKY, contents::SKY)
        } else {
            (material_flags, contents::SOLID | contents::OPAQUE)
        };
        let name = self.name.as_ptr().cast();
        // SAFETY: the caller guarantees this.
        unsafe {
            if Bridge_IsDedicated() {
                self.pass = ptr::null();
                return false;
            }
            let skin = R_SkinFrame_LoadExternal(name, texture_flags, false, fallback);
            let Some(texture) = skin.as_ref() else {
                return false;
            };
            self.set_pass(pool, skin);
            if texture.has_alpha {
                self.base_material |= flags::ALPHA | flags::BLENDED | flags::NO_SHADOW;
            }
            if self.quake2_contents != 0 {
                self.contents = Mod_Q2BSP_SuperContentsFromNativeContents(self.quake2_contents);
            }
        }
        true
    }

    /// Has one layer with this texture.
    ///
    /// # Safety
    ///
    /// `pool` must be a memory pool.
    unsafe fn set_pass(&mut self, pool: *mut c_void, skin: *const SkinFrame) {
        // SAFETY: the caller guarantees this.
        self.passes[0] = unsafe { Mod_CreateShaderPass(pool, skin) };
        self.pass = self.passes[0];
    }
}

/// Loads a material, or a texture with this name if there is none. Returns whether it was found.
///
/// # Safety
///
/// Only the main thread may call this. `pool` must be a memory pool, and `texture` valid. The texts
/// must be C strings, and `name` can be null.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn Mod_LoadTextureFromQ3Shader(
    pool: *mut c_void,
    model_name: *const c_char,
    texture: *mut Texture,
    name: *const c_char,
    warns: bool,
    fallback: bool,
    texture_flags: c_int,
    material_flags: c_int,
) -> bool {
    let name = if name.is_null() { c"".as_ptr() } else { name };
    // SAFETY: the caller guarantees this. The name can be the one of the texture, so it is copied.
    unsafe {
        let own_name = CStr::from_ptr(name).to_owned();
        let name = own_name.as_ptr();
        let texture = &mut *texture;
        copy_text(
            &mut texture.name,
            own_name.to_bytes(),
            c"Mod_LoadTextureFromQ3Shader",
        );
        let material = if own_name.is_empty() {
            None
        } else {
            find(own_name.to_bytes())
        };
        texture.reset();
        let mut is_found = true;
        if let Some(material) = material {
            if developer_loading.integer != 0 {
                Con_Printf(c"%s: loaded shader for %s\n".as_ptr(), model_name, name);
            }
            if material.surface & surface::SKY != 0 && material.sky[0] != 0 {
                if let Some(model) = loadmodel.as_mut() {
                    // Quake 3 adds this, too.
                    let sky = text(&material.sky);
                    model.brush.sky[..sky.len()].copy_from_slice(sky);
                    model.brush.sky[sky.len()] = b'_';
                    model.brush.sky[sky.len() + 1] = 0;
                }
            }
            texture.apply(&material);
            texture.load_layers(pool, &material, texture_flags, material_flags);
            texture.apply_effects(&material);
            if material.is_killed {
                let format = c"^1%s:^7 killing shader ^3\"%s\" because of cvar\n";
                texture.log(format, model_name, name);
            }
        } else {
            match text(&texture.name) {
                b"" | b"noshader" => {
                    let format = c"^1%s:^7 using fallback noshader material for ^3\"%s\"\n";
                    texture.log(format, model_name, name);
                    texture.base_material = material_flags;
                    texture.contents = contents::SOLID | contents::OPAQUE;
                }
                b"common/nodraw" | b"textures/common/nodraw" => {
                    let format = c"^1%s:^7 using fallback nodraw material for ^3\"%s\"\n";
                    texture.log(format, model_name, name);
                    texture.base_material = flags::NO_DRAW | flags::NO_SHADOW;
                    texture.contents = contents::SOLID;
                }
                _ => {
                    let format = c"^1%s:^7 No shader found for texture ^3\"%s\"\n";
                    texture.log(format, model_name, texture.name.as_ptr().cast());
                    is_found = texture.load_image(pool, fallback, texture_flags, material_flags);
                    if !is_found && warns && !Bridge_IsDedicated() {
                        Con_Printf(
                            c"^1%s:^7 could not load texture ^3\"%s\"\n".as_ptr(),
                            model_name,
                            texture.name.as_ptr(),
                        );
                    }
                }
            }
        }
        texture.current = texture;
        texture.material = texture.base_material;
        if texture.pass.is_null() {
            texture.set_pass(pool, R_SkinFrame_LoadMissing());
        }
        let pass = texture.pass.cast_mut();
        if (*pass).skins[0].is_null() {
            (*pass).skins[0] = R_SkinFrame_LoadMissing();
        }
        texture.skin = (*pass).skins[0];
        let background = texture.background_pass.as_ref();
        texture.background_skin = background.map_or(ptr::null(), |pass| pass.skins[0]);
        is_found
    }
}

/// Makes a material that shows a texture.
///
/// # Safety
///
/// Only the main thread may call this. `pool` must be a memory pool, `texture` valid, `name` a C
/// string, and `skin` a texture or null.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn Mod_LoadCustomMaterial(
    pool: *mut c_void,
    texture: *mut Texture,
    name: *const c_char,
    contents: c_int,
    material_flags: c_int,
    skin: *const SkinFrame,
) {
    // SAFETY: the caller guarantees this. The name can be the one of the texture, so it is copied.
    unsafe {
        let name = CStr::from_ptr(name).to_owned();
        let texture = &mut *texture;
        if material_flags & (flags::WALL | flags::SKY) == 0 {
            Con_DPrintf(
                c"^1Custom texture ^3\"%s\" does not have MATERIALFLAG_WALL set\n".as_ptr(),
                texture.name.as_ptr(),
            );
        }
        copy_text(
            &mut texture.name,
            name.to_bytes(),
            c"Mod_LoadCustomMaterial",
        );
        texture.reset();
        texture.base_material = material_flags;
        texture.contents = contents;
        if developer_extra.integer != 0 {
            Con_DPrintf(
                c"^1Custom texture ^3\"%s\"\n".as_ptr(),
                texture.name.as_ptr(),
            );
        }
        if !skin.is_null() {
            texture.set_pass(pool, skin);
        }
        texture.material = texture.base_material;
        texture.current = texture;
        texture.skin = skin;
        texture.background_skin = ptr::null();
    }
}

/// Frees the layers of a material, and their textures if `purges` is true.
///
/// # Safety
///
/// Only the main thread may call this, and nothing may use the layers afterwards. The material must
/// come from a function above.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_UnloadCustomMaterial(texture: *mut Texture, purges: bool) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let texture = &mut *texture;
        for pass in &mut texture.passes {
            let Some(pass) = NonNull::new(core::mem::take(pass)) else {
                continue;
            };
            let pass = PoolBox::from_raw(pass);
            if purges {
                for skin in pass.skins {
                    if skin.as_ref().is_some_and(|skin| !skin.base.is_null()) {
                        R_SkinFrame_PurgeSkinFrame(skin.cast_mut().cast());
                    }
                }
            }
        }
        texture.pass = ptr::null();
        texture.skin = ptr::null();
        texture.background_skin = ptr::null();
    }
}

/// `skinfileitem_t`: the material that a mesh gets.
#[repr(C)]
#[derive(Debug)]
pub struct Replacement {
    next: Option<PoolBox<Replacement>>,
    mesh: [u8; 128],
    material: [u8; 128],
}

/// `skinfile_t`: the materials for all meshes of a model, and those for the next look.
#[repr(C)]
#[derive(Debug)]
pub struct Skin {
    next: Option<PoolBox<Skin>>,
    items: Option<PoolBox<Replacement>>,
}

/// Frees a list from the start on, because dropping it would need a call for each part.
impl Drop for Skin {
    fn drop(&mut self) {
        let mut skin = self.next.take();
        while let Some(mut this) = skin {
            skin = this.next.take();
        }
        let mut item = self.items.take();
        while let Some(mut this) = item {
            item = this.next.take();
        }
    }
}

impl Replacement {
    fn new(mesh: &[u8], material: &[u8]) -> Self {
        let mut item = Self {
            next: None,
            mesh: [0; 128],
            material: [0; 128],
        };
        item.mesh[..mesh.len()].copy_from_slice(mesh);
        item.material[..material.len()].copy_from_slice(material);
        item
    }
}

/// The most words in a line of these files.
const MAX_WORDS: usize = 10;

/// The words of a line. Those that it doesn't have are the ones of lines before, also in other files.
type Words = [[u8; 128]; MAX_WORDS];

/// Reads a file with the materials for a model, whose name is in `path`.
///
/// # Safety
///
/// Only the main thread may call this.
unsafe fn read_skin(pool: Pool, path: &CStr, contents: &Contents, words: &mut Words) -> Skin {
    let mut skin = Skin {
        next: None,
        items: None,
    };
    let mut source = Source::new(contents);
    let mut word = Vec::new();
    let mut line: c_int = 0;
    let file = path.as_ptr();
    while source.word(&mut word, true) {
        let number = line;
        line += 1;
        if word == b"\n" {
            continue;
        }
        let mut count = 0;
        loop {
            if let Some(place) = words.get_mut(count) {
                copy_text(place, &word, c"Mod_LoadSkinFiles");
            }
            count += 1;
            if !source.word(&mut word, true) || word == b"\n" {
                break;
            }
        }
        let [first, second, third] = [0, 1, 2].map(|index: usize| {
            let word: &[u8; 128] = &words[index];
            word.split(|&byte| byte == 0).next().unwrap_or(word)
        });
        let [first_text, second_text, third_text] =
            [0, 1, 2].map(|index: usize| words[index].as_ptr());
        let (mesh, material) = if count > MAX_WORDS {
            // SAFETY: the format needs a text and a number.
            unsafe {
                Con_Printf(c"Mod_LoadSkinFiles: parsing error in file \"%s\" on line #%i: line with too many statements, skipping\n".as_ptr(), file, number);
            }
            continue;
        } else if first == b"replace" {
            if count != 3 {
                // SAFETY: the format needs a text, a number and a text.
                unsafe {
                    Con_Printf(c"Mod_LoadSkinFiles: parsing error in file \"%s\" on line #%i: wrong number of parameters to command \"%s\", see documentation in DP_GFX_SKINFILES extension in dpextensions.qc\n".as_ptr(), file, number, first_text);
                }
                continue;
            }
            ((second, second_text), (third, third_text))
        } else if count >= 2 && first.starts_with(b"tag_") {
            // For weapons in the hands of players. Nothing uses this.
            continue;
        } else if count >= 2 && second == b"," {
            ((first, first_text), (third, third_text))
        } else {
            // SAFETY: the format needs a text and a number.
            unsafe {
                Con_Printf(c"Mod_LoadSkinFiles: parsing error in file \"%s\" on line #%i: does not look like tag or mesh specification, or replace command, see documentation in DP_GFX_SKINFILES extension in dpextensions.qc\n".as_ptr(), file, number);
            }
            continue;
        };
        // SAFETY: the format needs two texts, and the caller guarantees the thread.
        unsafe {
            if developer_loading.integer != 0 {
                Con_Printf(
                    c"Mod_LoadSkinFiles: parsed mesh \"%s\" shader replacement \"%s\"\n".as_ptr(),
                    mesh.1,
                    material.1,
                );
            }
        }
        let mut item = Replacement::new(mesh.0, material.0);
        item.next = skin.items.take();
        skin.items = Some(PoolBox::new(pool, item));
    }
    skin
}

/// Reads the files with other materials for the model that is loaded, which are called
/// `<model>_<number>.skin`. Returns null if there are none.
///
/// # Safety
///
/// Only the main thread may call this, and a model must be loaded now.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_LoadSkinFiles() -> *mut Skin {
    // SAFETY: the caller guarantees this.
    unsafe {
        let pool = Pool::new((*loadmodel).pool, FILE);
        let model = CStr::from_ptr((&raw const (*loadmodel).name).cast()).to_owned();
        let mut skins = Vec::new();
        let mut words = [[0; 128]; MAX_WORDS];
        for number in 0..256 {
            let mut path = Vec::with_capacity(model.count_bytes() + 10);
            path.extend_from_slice(model.to_bytes());
            // Writing to a list always works.
            let _ = write!(path, "_{number}.skin");
            let path = with_zero(&path);
            let Some(contents) = Contents::load_quietly(path.as_ptr()) else {
                break;
            };
            skins.push(read_skin(pool, &path, &contents, &mut words));
        }
        if !skins.is_empty() {
            (*loadmodel).skin_count = skins.len() as c_int;
        }
        let mut first = None;
        for mut skin in skins.into_iter().rev() {
            skin.next = first;
            first = Some(PoolBox::new(pool, skin));
        }
        first.map_or(ptr::null_mut(), |skin| skin.into_raw().as_ptr())
    }
}

/// Frees what [`Mod_LoadSkinFiles`] returned.
///
/// # Safety
///
/// Nothing may use it afterwards. It can be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_FreeSkinFiles(skin: *mut Skin) {
    // SAFETY: the caller guarantees this.
    drop(NonNull::new(skin).map(|skin| unsafe { PoolBox::from_raw(skin) }));
}

/// The number of looks.
///
/// # Safety
///
/// It must come from [`Mod_LoadSkinFiles`], or be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_CountSkinFiles(skin: *const Skin) -> c_int {
    // SAFETY: the caller guarantees this.
    let mut skin = unsafe { skin.as_ref() };
    let mut count = 0;
    while let Some(this) = skin {
        skin = this.next.as_deref();
        count += 1;
    }
    count
}
