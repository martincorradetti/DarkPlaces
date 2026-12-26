//! Replaces the function of `model_brush.c` that loads maps in the format of Quake 3.
//!
//! The file is read by [`dp_model::quake3`], and what belongs to the model goes straight to its
//! memory pool. Everything else has an owner here, and is gone when the function returns.

use core::cell::Cell;
use core::ffi::{CStr, c_char, c_int, c_uint, c_void};
use core::mem::transmute;
use core::ptr;

use dp_collision::brush::Face;
use dp_geometry::portals::Bounds;
use dp_image::pixels::{Brightness, lightmap_to_srgb};
use dp_math::vector::Vec3;
use dp_model::alias::{Problem, Subject};
use dp_model::quake3::{
    Child, Counts, Faces, Level, LightGrid, Lightmaps, Limits, Lump, MapFile, MeshParts, Note,
    Quality, Scale, Tile, Vertices, WorldSettings,
};
use dp_model::triangles::Triangle;

use crate::collision::Collision_NewBrushFromPlanes;
use crate::engine::{self, Con_DPrintf, Con_Printf, MAX_INPUTLINE, Setting, developer_extra};
use crate::loading::{copy_name, loadmodel, report, to_c};
use crate::model::{
    Effect, Leaf, MapBrush, MapPart, MapPlane, MapSide, Model, Node, Place, Surface, Texture,
    TraceBox, TraceBrush, TraceLine, TracePoint,
};
use crate::model_brush_portals::{complete_tree, count_leafs, make_portals};
use crate::model_brush_tree::Mod_MakeCollisionBIH;
use crate::pool::{Pool, PoolArray, PoolBytes};
use crate::raw::{length, slice, slice_mut};

use crate::model_brush_bsp::{
    Mod_BSP_BoxTouchingLeafPVS, Mod_BSP_BoxTouchingPVS, Mod_BSP_BoxTouchingVisibleLeafs,
    Mod_BSP_FatPVS, Mod_BSP_FindBoxClusters, Mod_BSP_FindNonSolidLocation, Mod_BSP_GetPVS,
    Mod_BSP_PointInLeaf, Mod_Q3BSP_LightPoint, Mod_Q3BSP_TraceLineOfSight,
};
use crate::model_brush_trace::{
    Mod_CollisionBIH_PointSuperContents, Mod_CollisionBIH_TraceBox, Mod_CollisionBIH_TraceBrush,
    Mod_CollisionBIH_TraceLine, Mod_CollisionBIH_TracePoint,
};
/// The file for reports about memory.
const FILE: &CStr = c"model_brush.c";
/// `mod_brushq3`
const MAP: c_int = 5;
/// `MATERIALFLAG_WALL`
const WALL: c_int = 0x40;
/// `TEXF_`: what a texture is for.
const MIPMAP: c_int = 0x2;
const CLAMP: c_int = 0x20;
const FORCE_LINEAR: c_int = 0x80;
const PICMIP: c_int = 0x100;
const COMPRESS: c_int = 0x200;
const IS_WORLD: c_int = 0x4000;
/// `TEXTYPE_`: the order of colors, and whether they are as in image files.
const RGBA: c_int = 2;
const BGRA: c_int = 3;
const SRGB_BGRA: c_int = 12;

/// `CONTENTSQ3_` bits and the `SUPERCONTENTS_` bits for them.
const CONTENTS: [[c_int; 2]; 11] = [
    [0x1, 0x1],
    [0x20, 0x2],
    [0x10, 0x4],
    [0x8, 0x8],
    [0x200_0000, 0x20],
    [0x400_0000, 0x40],
    [0x8000_0000_u32 as c_int, 0x80],
    [0x1_0000, 0x100],
    [0x2_0000, 0x200],
    [0x20_0000, 0x400],
    [0x40_0000, 0x800],
];
/// Not solid enough to hide what is behind it. The engine has the opposite.
const TRANSLUCENT: c_int = 0x2000_0000;
const OPAQUE: c_int = 0x1000;

unsafe extern "C" {
    /// The sine of the angles from 0 to 319, where 256 is a full turn.
    static mod_md3_sin: [f32; 320];
    /// The last word that `COM_ParseToken_Simple` read.
    static com_token: [c_char; MAX_INPUTLINE as usize];
    /// The size of the last image that was loaded.
    static image_width: c_int;
    static image_height: c_int;
    /// A texture for surfaces that are flat (`rtexture_t`).
    static r_texture_blanknormalmap: *const c_void;

    static mut developer_loading: Setting;
    static mut gl_texturecompression_q3bspdeluxemaps: Setting;
    static mut gl_texturecompression_q3bsplightmaps: Setting;
    static mut mod_bsp_portalize: Setting;
    static mut mod_q3bsp_curves_subdivisions_maxtess: Setting;
    static mut mod_q3bsp_curves_subdivisions_maxvertices: Setting;
    static mut mod_q3bsp_curves_subdivisions_mintess: Setting;
    static mut mod_q3bsp_curves_subdivisions_tolerance: Setting;
    static mut mod_q3bsp_lightgrid_texture: Setting;
    static mut mod_q3bsp_lightmapmergepower: Setting;
    static mut mod_q3bsp_nolightmaps: Setting;
    static mut mod_q3bsp_sRGBlightmaps: Setting;
    static mut r_smoothnormals_areaweighting: Setting;
    static mut r_subdivisions_maxtess: Setting;
    static mut r_subdivisions_maxvertices: Setting;
    static mut r_subdivisions_mintess: Setting;
    static mut r_subdivisions_tolerance: Setting;

    fn Bridge_IsDedicated() -> bool;
    /// Whether the engine has to convert colors itself, because the graphics card can't.
    fn Bridge_FixesSRGB() -> bool;
    fn Bridge_MaxTextureSize() -> c_int;

    // Only the addresses of these are used here.
    fn R_Mod_Draw(entity: *mut c_void);
    fn R_Mod_DrawDepth(entity: *mut c_void);
    fn R_Mod_DrawDebug(entity: *mut c_void);
    fn R_Mod_DrawPrepass(entity: *mut c_void);
    fn R_Mod_GetLightInfo();
    fn R_Mod_CompileShadowMap();
    fn R_Mod_DrawShadowMap();
    fn R_Mod_DrawLight();

    /// Tells the server that this client is still there.
    fn CL_KeepaliveMessage(read_messages: bool);
    fn Com_BlockChecksum(data: *mut c_void, length: c_int) -> c_uint;
    /// Reads the next word of a text to [`com_token`], and moves `text` behind it. At the end of the
    /// text, this returns false.
    fn COM_ParseToken_Simple(
        text: *mut *const c_char,
        lines: bool,
        backslashes: bool,
        comments: bool,
    ) -> bool;
    fn FS_StripExtension(name: *const c_char, out: *mut c_char, size: usize);
    /// Reads a number, and moves `end` behind it.
    fn strtof(text: *const c_char, end: *mut *mut c_char) -> f32;

    fn R_AllocTexturePool() -> *mut c_void;
    fn R_LoadTexture2D(
        pool: *mut c_void,
        name: *const c_char,
        width: c_int,
        height: c_int,
        pixels: *const u8,
        kind: c_int,
        flags: c_int,
        level: c_int,
        palette: *const c_void,
    ) -> *mut c_void;
    fn R_LoadTexture3D(
        pool: *mut c_void,
        name: *const c_char,
        width: c_int,
        height: c_int,
        depth: c_int,
        pixels: *const u8,
        kind: c_int,
        flags: c_int,
        level: c_int,
        palette: *const c_uint,
    ) -> *const c_void;
    fn R_TextureWidth(texture: *const c_void) -> c_int;
    fn R_TextureHeight(texture: *const c_void) -> c_int;
    /// Loads an image, or returns null. The caller has to free it.
    fn loadimagepixelsbgra(
        name: *const c_char,
        complain: bool,
        fixes_edges: bool,
        converts_colors: bool,
        level: *mut c_int,
    ) -> *mut c_void;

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
    /// The model with this name, which is a part of another one. Makes it if there is none.
    fn Mod_FindName(name: *const c_char, parent: *const c_char) -> *mut Model;
    fn Mod_AllocSurfMesh(
        pool: *mut c_void,
        vertices: c_int,
        triangles: c_int,
        lightmap_offsets: bool,
        colors: bool,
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
    fn Mod_BuildVBOs();
    fn Mod_MakeSortedSurfaces(model: *mut Model);
    fn Mod_SetDrawSkyAndWater(model: *mut Model);
}

/// Converts what is in a brush to what it means in all formats.
#[unsafe(no_mangle)]
pub extern "C" fn Mod_Q3BSP_SuperContentsFromNativeContents(contents: c_int) -> c_int {
    let mapped = CONTENTS.iter().filter(|[theirs, _]| contents & theirs != 0);
    let opaque = if contents & TRANSLUCENT == 0 {
        OPAQUE
    } else {
        0
    };
    mapped.fold(opaque, |all, [_, ours]| all | ours)
}

/// The other way around.
#[unsafe(no_mangle)]
pub extern "C" fn Mod_Q3BSP_NativeContentsFromSuperContents(contents: c_int) -> c_int {
    let mapped = CONTENTS.iter().filter(|[_, ours]| contents & ours != 0);
    let translucent = if contents & OPAQUE == 0 {
        TRANSLUCENT
    } else {
        0
    };
    mapped.fold(translucent, |all, [theirs, _]| all | theirs)
}

/// An image that the engine loaded.
struct Picture {
    pixels: *mut u8,
    /// How wide and high it is.
    size: [usize; 2],
}

impl Picture {
    /// Loads an image, if there is one.
    fn load(name: &CStr) -> Option<Self> {
        // SAFETY: the name is a C string. The size is that of this image.
        unsafe {
            let pixels: *mut u8 =
                loadimagepixelsbgra(name.as_ptr(), false, false, false, ptr::null_mut()).cast();
            (!pixels.is_null()).then(|| Self {
                pixels,
                size: [length(image_width), length(image_height)],
            })
        }
    }

    fn bytes(&self) -> &[u8] {
        // SAFETY: it has this many pixels with four bytes each, and belongs to this.
        unsafe { slice(self.pixels, self.size[0] * self.size[1] * 4) }
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        // SAFETY: nothing else frees it, and it isn't used again.
        unsafe { engine::free(self.pixels.cast(), FILE, line!()) };
    }
}

/// The model that is loaded now, and its file.
struct Loading<'a> {
    model: *mut Model,
    pool: Pool,
    file: MapFile<'a>,
    is_dedicated: bool,
    brightness: Brightness,
    counts: Counts,
}

impl<'a> Loading<'a> {
    /// # Safety
    ///
    /// A model must be loaded now, and stay so while this is in use.
    unsafe fn new(file: MapFile<'a>) -> Self {
        // SAFETY: the caller guarantees this.
        unsafe {
            let is_encoded = mod_q3bsp_sRGBlightmaps.integer != 0;
            Self {
                model: loadmodel,
                pool: Pool::new((*loadmodel).pool, FILE),
                file,
                is_dedicated: Bridge_IsDedicated(),
                brightness: match (is_encoded, Bridge_FixesSRGB()) {
                    // The brightness of lightmaps is corrected when they are drawn.
                    (true, true) | (false, false) => Brightness::Even,
                    (true, false) => Brightness::ToLinear,
                    (false, true) => Brightness::LightmapToSrgb,
                },
                counts: Counts::default(),
            }
        }
    }

    /// The name of the model.
    fn name(&self) -> *const c_char {
        // SAFETY: `new` got a model.
        unsafe { (&raw const (*self.model).name).cast() }
    }

    /// Allocates memory for some values, and writes them there.
    #[track_caller]
    fn store<T>(&self, values: impl ExactSizeIterator<Item = T>) -> *mut T {
        let count = values.len();
        let list = self.pool.list::<T>(count);
        for (i, value) in values.enumerate().take(count) {
            // SAFETY: there is room for all.
            unsafe { list.add(i).write(value) };
        }
        list
    }

    /// Prints a message.
    fn print(&self, problem: &Problem) {
        let (before, after) = (
            to_c(problem.before.as_bytes()),
            to_c(problem.after.as_bytes()),
        );
        let name = if problem.subject == Subject::Model {
            self.name()
        } else {
            c"".as_ptr()
        };
        // SAFETY: the format fits the texts.
        unsafe { Con_Printf(c"%s%s%s".as_ptr(), before.as_ptr(), name, after.as_ptr()) };
    }

    /// Prints a message about surfaces.
    fn tell(&self, note: &Note) {
        // SAFETY: the format fits the texts. The textures are complete, and have these numbers.
        unsafe {
            if note.level == Level::Extra && developer_extra.integer == 0 {
                return;
            }
            let print = if note.level == Level::All {
                Con_Printf
            } else {
                Con_DPrintf
            };
            let before = to_c(note.before.as_bytes());
            let (name, after) = match &note.texture {
                Some((texture, after)) => {
                    let texture = (*self.model).texture_list.add(*texture);
                    ((&raw const (*texture).name).cast(), after.as_bytes())
                }
                None => (c"".as_ptr(), &[][..]),
            };
            let after = to_c(after);
            print(c"%s%s%s".as_ptr(), before.as_ptr(), name, after.as_ptr());
        }
    }

    /// Reads the texts about the things in the map, and what the first of them says about lights.
    fn load_entities(&self) {
        let text = self.file.lump(Lump::Entities);
        // SAFETY: `new` got a model. The text ends with a zero. `strtof` only moves in the text that
        // it gets.
        unsafe {
            let cell = &raw mut (*self.model).quake3.light_cell[0];
            *cell = [64.0, 64.0, 128.0];
            if text.is_empty() {
                return;
            }
            let mut copy = PoolBytes::new(self.pool, text.len() + 1);
            copy[..text.len()].copy_from_slice(text);
            let entities = copy.into_raw().cast::<c_char>();
            (*self.model).brush.entities = entities;

            let mut next = entities.cast_const();
            let settings = WorldSettings::read(|| {
                let found = COM_ParseToken_Simple(&mut next, false, false, true);
                let word = CStr::from_ptr((&raw const com_token).cast());
                found.then(|| word.to_bytes().to_vec())
            });
            for value in &settings.grid_size {
                let value = to_c(value);
                let mut size: Vec3 = [64.0, 64.0, 128.0];
                let mut place = value.as_ptr().cast_mut();
                let mut found = 0;
                for number in &mut size {
                    let mut end = place;
                    let read = strtof(place, &mut end);
                    if end == place {
                        break;
                    }
                    (*number, place) = (read, end);
                    found += 1;
                }
                let [x, y, z] = size.map(f64::from);
                if found != 3 {
                    let format = c"Mod_Q3BSP_LoadEntities: funny gridsize \"%s\" in %s, \
                                   interpreting as \"%f %f %f\" to match q3map2's parsing\n";
                    Con_Printf(format.as_ptr(), value.as_ptr(), self.name(), x, y, z);
                }
                if size.iter().all(|&x| x != 0.0) {
                    *cell = size;
                }
            }
            if let Some(is_in_model) = settings.deluxe {
                (*self.model).quake3.direction_maps = [true, is_in_model];
            }
        }
    }

    fn load_textures(&mut self) -> Result<(), Problem> {
        let textures = self.file.textures()?;
        let count = textures.len();
        let list = self.pool.list::<Texture>(count);
        self.counts.textures = count;
        // SAFETY: `new` got a model. There is room for all textures.
        unsafe {
            (*self.model).texture_list = list;
            (*self.model).texture_count = count as c_int;
            (*self.model).textures_per_skin = count as c_int;
            for (i, texture) in textures.enumerate() {
                let out = list.add(i);
                let set = || {
                    (*out).surface_flags = texture.surface_flags;
                    (*out).contents = Mod_Q3BSP_SuperContentsFromNativeContents(texture.contents);
                };
                set();
                Mod_LoadTextureFromQ3Shader(
                    (*self.model).pool,
                    self.name(),
                    out,
                    to_c(texture.name).as_ptr(),
                    true,
                    true,
                    MIPMAP | IS_WORLD | PICMIP | COMPRESS,
                    WALL,
                );
                // The material could have changed them.
                set();
            }
        }
        Ok(())
    }

    fn load_planes(&mut self) -> Result<(), Problem> {
        let planes = self.file.planes()?;
        self.counts.planes = planes.len();
        // SAFETY: `new` got a model.
        let brush = unsafe { &mut (*self.model).brush };
        brush.plane_count = planes.len() as c_int;
        brush.planes = self.store(planes.map(MapPlane::new));
        Ok(())
    }

    fn load_brushes(&mut self) -> Result<(), Problem> {
        let sides = self.file.sides(&self.counts)?;
        self.counts.sides = sides.len();
        // SAFETY: `new` got a model, and nothing else uses these parts of it meanwhile. All numbers
        // are those of planes, textures and sides that exist.
        unsafe {
            let (planes, textures) = ((*self.model).brush.planes, (*self.model).texture_list);
            let map_sides = self.store(sides.iter().map(|side| MapSide {
                plane: planes.add(side.plane),
                texture: textures.add(side.texture),
            }));
            (*self.model).brush.side_count = sides.len() as c_int;
            (*self.model).brush.sides = map_sides;

            let brushes = self.file.brushes(&self.counts)?;
            self.counts.brushes = brushes.len();
            let list = self.pool.list::<MapBrush>(brushes.len());
            (*self.model).brush.brush_count = brushes.len() as c_int;
            (*self.model).brush.brushes = list;
            for (i, brush) in brushes.iter().enumerate() {
                let texture = textures.add(brush.texture);
                let as_surface = |texture: *const Texture| ptr::NonNull::new(texture.cast_mut());
                let faces: Vec<_> = sides[brush.sides.range()]
                    .iter()
                    .map(|side| Face {
                        texture: as_surface(textures.add(side.texture)),
                        surface_flags: (*textures.add(side.texture)).surface_flags,
                        plane: (*planes.add(side.plane)).plane,
                    })
                    .collect();
                let flags = faces.iter().fold(0, |all, face| all | face.surface_flags);
                let shape = Collision_NewBrushFromPlanes(
                    (*self.model).pool,
                    faces.len() as c_int,
                    faces.as_ptr(),
                    (*texture).contents,
                    flags,
                    as_surface(texture),
                    1,
                );
                list.add(i).write(MapBrush {
                    brush: shape.cast(),
                    side_count: brush.sides.count,
                    sides: map_sides.add(brush.sides.first),
                    texture,
                });
                // This can take a while.
                CL_KeepaliveMessage(false);
            }
        }
        Ok(())
    }

    fn load_effects(&self) -> Result<usize, Problem> {
        let effects = self.file.effects()?;
        let count = effects.len();
        let list = self.pool.list::<Effect>(count);
        // SAFETY: `new` got a model. There is room for all effects.
        unsafe {
            (*self.model).quake3.effect_count = count as c_int;
            (*self.model).quake3.effects = list;
            for (i, effect) in effects.enumerate() {
                let out = list.add(i);
                copy_name(&raw mut (*out).name, effect.name, c"Mod_Q3BSP_LoadEffects");
                (*out).brush = effect.brush;
                (*out).unknown = effect.unknown;
                let brushes = self.counts.brushes;
                if usize::try_from(effect.brush).is_ok_and(|brush| brush >= brushes) {
                    let format = c"Mod_Q3BSP_LoadEffects: invalid brushindex %i (%i brushes), \
                                   setting to -1\n";
                    Con_Printf(format.as_ptr(), effect.brush, brushes as c_int);
                    (*out).brush = -1;
                }
            }
        }
        Ok(count)
    }

    /// Loads images for the light on surfaces, if there are any that are not in the map itself.
    fn load_pictures(&self) -> Vec<Picture> {
        let mut folder = [0; 128];
        // SAFETY: both are C strings with enough space. All formats fit their arguments.
        unsafe {
            FS_StripExtension(self.name(), folder.as_mut_ptr(), folder.len());
            let folder = CStr::from_ptr(folder.as_ptr());
            let load = |number: usize| {
                let end = format!("/lm_{number:04}");
                let name = to_c(&[folder.to_bytes(), end.as_bytes()].concat());
                Picture::load(&name)
            };
            let Some(first) = load(0) else {
                return Vec::new();
            };
            Con_Printf(c"Using external lightmaps\n".as_ptr());
            let [size, height] = first.size;
            if size != size.next_power_of_two() || size != height {
                let format = c"Mod_Q3BSP_LoadLightmaps: irregularly sized external lightmap in %s";
                Con_Printf(format.as_ptr(), self.name());
            }
            let mut pictures = vec![first];
            while let Some(picture) = load(pictures.len()) {
                if picture.size != [size, size] {
                    let format = c"Mod_Q3BSP_LoadLightmaps: mismatched lightmap size in %s - \
                                   external lightmap %s/lm_%04d does not match earlier ones\n";
                    let number = pictures.len() as c_int;
                    Con_Printf(format.as_ptr(), self.name(), folder.as_ptr(), number);
                    break;
                }
                pictures.push(picture);
            }
            pictures
        }
    }

    /// Makes textures of the light on surfaces. Returns how many lightmaps there are.
    fn load_lightmaps(&self) -> Result<usize, Problem> {
        /// How many bytes one in the map has.
        const SIZE: usize = 128 * 128 * 3;
        // SAFETY: `new` got a model.
        unsafe {
            (*self.model).quake3.lightmap_size = 128;
            if self.is_dedicated || mod_q3bsp_nolightmaps.integer != 0 {
                return Ok(0);
            }
            let inside = self.file.lightmaps()?;
            if !inside.is_empty() {
                // A map doesn't say whether there are others.
                if developer_loading.integer != 0 {
                    Con_Printf(c"Using internal lightmaps\n".as_ptr());
                }
                let lightmaps: Vec<_> = inside.chunks_exact(SIZE).collect();
                self.make_light_textures::<3>(&lightmaps, 128, [2, 1, 0]);
                return Ok(lightmaps.len());
            }
            let pictures = self.load_pictures();
            let lightmaps: Vec<_> = pictures.iter().map(Picture::bytes).collect();
            if let Some(first) = pictures.first() {
                self.make_light_textures::<4>(&lightmaps, first.size[0], [0, 1, 2]);
            }
            Ok(lightmaps.len())
        }
    }

    /// The same for lightmaps with `N` bytes for a pixel. `order` is where blue, green and red are.
    fn make_light_textures<const N: usize>(
        &self,
        lightmaps: &[&[u8]],
        size: usize,
        order: [usize; 3],
    ) {
        let count = lightmaps.len();
        // SAFETY: `new` got a model, and nothing else uses this part of it.
        let quake3 = unsafe { &mut (*self.model).quake3 };
        quake3.lightmap_size = size as c_int;
        quake3.lightmap_count = count as c_int;
        if !quake3.direction_maps[0] {
            let is_black = || {
                let mut parts = lightmaps[1].chunks_exact(N).take(size * size);
                parts.all(|pixel| order.iter().all(|&i| pixel[i] == 0))
            };
            let is_deluxe = Lightmaps::detect_deluxe(count, self.file.used_lightmaps(), is_black);
            quake3.direction_maps = [is_deluxe, true];
        }
        let is_deluxe = quake3.direction_maps[0];
        // SAFETY: the formats fit the arguments.
        let plan = unsafe {
            let not = if is_deluxe { c"" } else { c"not " };
            Con_Printf(
                c"%s is %sdeluxemapped\n".as_ptr(),
                self.name(),
                not.as_ptr(),
            );
            let merge = mod_q3bsp_lightmapmergepower.integer;
            Lightmaps::new(count, size, is_deluxe, merge, Bridge_MaxTextureSize())
        };
        let [columns, rows] = plan.powers.map(|power| power as c_int);
        quake3.lightmap_powers = [columns, rows, plan.shift() as c_int];
        quake3.light_texture_count = plan.textures() as c_int;
        let textures = [
            self.pool.list::<*const c_void>(plan.textures()),
            self.pool.list(if is_deluxe { plan.textures() } else { 0 }),
        ];
        quake3.lightmaps = textures.map(<*mut *const c_void>::cast_const);

        let [width, height] = plan.texture_size;
        let empty = vec![[0_u8; 4]; width * height];
        let mut pixels = [if is_deluxe { empty.clone() } else { Vec::new() }, empty];
        pixels.reverse();
        for (i, lightmap) in lightmaps.iter().enumerate() {
            let tile = plan.tile(i);
            let [x, y] = tile.corner.map(|x| x as c_int);
            if !tile.is_direction {
                let format = c"copying original lightmap %i (%ix%i) to %i (at %i,%i)\n".as_ptr();
                let (i, size, texture) = (i as c_int, size as c_int, tile.texture as c_int);
                // SAFETY: the format fits the arguments.
                unsafe { Con_DPrintf(format, i, size, size, texture, x, y) };
            }
            let kind = usize::from(tile.is_direction);
            plan.copy::<N>(&tile, lightmap, order, &mut pixels[kind]);
            // Only complete textures are kept.
            if tile.is_last && tile.texture < plan.textures() {
                let texture = self.load_light_texture(&tile, plan.texture_size, &mut pixels[kind]);
                // SAFETY: there is one for each texture.
                unsafe { textures[kind].add(tile.texture).write(texture) };
            }
        }
    }

    /// Gives a texture with light to the graphics card.
    fn load_light_texture(
        &self,
        tile: &Tile,
        [width, height]: [usize; 2],
        pixels: &mut [[u8; 4]],
    ) -> *const c_void {
        // SAFETY: `new` got a model. The texture has this size, and the name is a C string.
        unsafe {
            let (name, compress, kind) = if tile.is_direction {
                (
                    "deluxemap",
                    gl_texturecompression_q3bspdeluxemaps.integer,
                    BGRA,
                )
            } else {
                // Lightmaps that are as in image files stay so. The graphics card converts them,
                // or the brightness is corrected when they are drawn.
                let kind = if self.brightness == Brightness::ToLinear {
                    SRGB_BGRA
                } else {
                    BGRA
                };
                if self.brightness == Brightness::LightmapToSrgb {
                    let cells = Cell::from_mut(&mut *pixels).as_slice_of_cells();
                    lightmap_to_srgb(cells, cells);
                }
                (
                    "lightmap",
                    gl_texturecompression_q3bsplightmaps.integer,
                    kind,
                )
            };
            let name = to_c(format!("{name}{:04}", tile.texture).as_bytes());
            R_LoadTexture2D(
                (*self.model).texture_pool,
                name.as_ptr(),
                width as c_int,
                height as c_int,
                pixels.as_ptr().cast(),
                kind,
                FORCE_LINEAR | if compress != 0 { COMPRESS } else { 0 },
                -1,
                ptr::null(),
            )
        }
    }

    /// Where the light for lightmap `index` is, in which texture. Null if there is none.
    fn light_texture(&self, index: usize, directions: bool) -> *const c_void {
        // SAFETY: `new` got a model, and the lists have this length.
        unsafe {
            let quake3 = &(*self.model).quake3;
            let list = quake3.lightmaps[usize::from(directions)];
            let list = slice(list, length(quake3.light_texture_count));
            let texture = list.get(index >> quake3.lightmap_powers[2]);
            texture.copied().unwrap_or(ptr::null())
        }
    }

    /// The settings for curves.
    fn limits(&self, effects: usize, lightmaps: usize) -> Limits {
        // SAFETY: the engine only changes settings while nothing else uses them.
        unsafe {
            let most = mod_q3bsp_curves_subdivisions_maxvertices.integer;
            Limits {
                effects,
                lightmaps: (!self.is_dedicated).then_some(lightmaps),
                collision: Quality {
                    tolerance: mod_q3bsp_curves_subdivisions_tolerance.value,
                    parts: [
                        mod_q3bsp_curves_subdivisions_mintess.integer,
                        mod_q3bsp_curves_subdivisions_maxtess.integer,
                    ],
                },
                visual: Quality {
                    tolerance: r_subdivisions_tolerance.value,
                    parts: [
                        r_subdivisions_mintess.integer,
                        r_subdivisions_maxtess.integer,
                    ],
                },
                max_points: if self.is_dedicated {
                    most
                } else {
                    most.min(r_subdivisions_maxvertices.integer)
                },
            }
        }
    }

    fn load_faces(
        &mut self,
        vertices: &Vertices,
        elements: &[c_int],
        limits: &Limits,
    ) -> Result<(), Problem> {
        let tell = &mut |note: Note| self.tell(&note);
        let data = (vertices, elements);
        let faces = Faces::plan(&self.file, &self.counts, limits, data, tell)?;
        let [vertex_count, triangle_count] = faces.visual;
        let [points, triangles] = faces.collision;
        let mut collision_vertices = PoolArray::<Vec3>::new(self.pool, points);
        let mut collision_triangles = PoolArray::<Triangle>::new(self.pool, triangles);
        // SAFETY: `new` got a model, and nothing else uses these parts of it meanwhile. All lists
        // have these lengths.
        let built = unsafe {
            let model = self.model;
            Mod_AllocSurfMesh(
                (*model).pool,
                vertex_count as c_int,
                triangle_count as c_int,
                false,
                true,
            );
            let mesh = &(*model).mesh;
            let mut parts = MeshParts {
                positions: slice_mut(mesh.vertices.cast_mut(), vertex_count),
                normals: slice_mut(mesh.normals.cast_mut(), vertex_count),
                texcoords: slice_mut(mesh.texcoords.cast_mut(), vertex_count),
                light_texcoords: slice_mut(mesh.light_texcoords.cast_mut(), vertex_count),
                colors: slice_mut(mesh.colors.cast_mut(), vertex_count),
                triangles: slice_mut(mesh.elements.cast_mut(), triangle_count),
                collision_positions: collision_vertices.get_mut(points),
                collision_triangles: collision_triangles.get_mut(triangles),
            };
            let textures = slice((*model).texture_list, self.counts.textures);
            let flags: Vec<_> = textures
                .iter()
                .map(|texture| texture.surface_flags)
                .collect();
            let size = (*model).quake3.lightmap_size;
            let shift = u32::from((*model).quake3.direction_maps[0]);
            let scale = |lightmap: usize| {
                let texture = self.light_texture(lightmap, false);
                (!texture.is_null()).then(|| {
                    let sizes = [R_TextureWidth(texture), R_TextureHeight(texture)];
                    Scale::new((lightmap >> shift) as i32, sizes.map(|x| x / size))
                })
            };
            faces.build(&mut parts, scale, &flags, tell)
        };

        // SAFETY: as above. All numbers are those of textures and effects that exist.
        unsafe {
            let model = &mut *self.model;
            model.brush.collision_vertices = collision_vertices.leak();
            model.brush.collision_elements = collision_triangles.leak();
            let (textures, effects) = (model.texture_list, model.quake3.effects);
            let is_deluxe = model.quake3.direction_maps[0];
            let surfaces = faces.faces.iter().zip(&built).map(|(face, built)| {
                let light_textures = match face.lightmap {
                    None => [ptr::null(); 2],
                    Some(Some(i)) if is_deluxe => {
                        [false, true].map(|directions| self.light_texture(i, directions))
                    }
                    Some(i) => [
                        i.map_or(ptr::null(), |i| self.light_texture(i, false)),
                        r_texture_blanknormalmap,
                    ],
                };
                let [mins, maxs] = built.bounds;
                Surface {
                    triangle_count: built.triangles[1],
                    first_triangle: built.triangles[0],
                    vertex_count: built.vertices[1],
                    first_vertex: built.vertices[0],
                    texture: face.texture.map_or(ptr::null(), |i| textures.add(i)),
                    light_textures,
                    bounds: Bounds { mins, maxs },
                    lightmap: ptr::null(),
                    effect: face.effect.map_or(ptr::null(), |i| effects.add(i).cast()),
                    collision: built.collision,
                    included: false,
                }
            });
            let surfaces = self.store(surfaces);
            self.counts.surfaces = built.len();
            let model = &mut *self.model;
            model.surfaces = surfaces;
            model.surface_count = built.len() as c_int;
            model.lit |= faces
                .faces
                .iter()
                .any(|face| face.lightmap.flatten().is_some());

            let mesh = &model.mesh;
            Mod_BuildTextureVectorsFromNormals(
                0,
                mesh.vertex_count,
                mesh.triangle_count,
                mesh.vertices,
                mesh.texcoords,
                mesh.normals,
                mesh.elements,
                mesh.tangents[0].cast_mut(),
                mesh.tangents[1].cast_mut(),
                r_smoothnormals_areaweighting.integer != 0,
            );
            if !mesh.short_elements.is_null() {
                let short = slice_mut(mesh.short_elements.cast_mut(), triangle_count);
                for (short, triangle) in short.iter_mut().zip(slice(mesh.elements, triangle_count))
                {
                    *short = triangle.map(|element| element as u16);
                }
            }
        }
        Ok(())
    }

    fn load_models(&self) -> Result<(), Problem> {
        let models = self.file.models(&self.counts)?;
        let list = self.store(models.iter().map(|model| {
            let [mins, maxs] = model.bounds;
            MapPart {
                bounds: Bounds { mins, maxs },
                surfaces: [model.faces.first as c_int, model.faces.count],
                brushes: [model.brushes.first as c_int, model.brushes.count],
            }
        }));
        // SAFETY: `new` got a model.
        unsafe {
            (*self.model).quake3.models = list;
            (*self.model).quake3.model_count = models.len() as c_int;
        }
        Ok(())
    }

    /// Loads the leafs and nodes.
    fn load_tree(&mut self) -> Result<(), Problem> {
        let brushes = self.file.leaf_brushes(&self.counts)?;
        self.counts.leaf_brushes = brushes.len();
        let surfaces = self.file.leaf_faces(&self.counts)?;
        self.counts.leaf_faces = surfaces.len();
        let leafs = self.file.leafs(&self.counts)?;
        self.counts.leafs = leafs.len();
        let nodes = self.file.nodes(&self.counts)?;
        // SAFETY: `new` got a model, and nothing else uses this part of it. All numbers are those of
        // planes, nodes and leafs that exist.
        unsafe {
            let brush = &mut (*self.model).brush;
            brush.leaf_brush_count = brushes.len() as c_int;
            brush.leaf_brushes = PoolArray::copy_of(self.pool, &brushes).leak();
            brush.leaf_surface_count = surfaces.len() as c_int;
            brush.leaf_surfaces = PoolArray::copy_of(self.pool, &surfaces).leak();
            let place = |plane, [mins, maxs]: [Vec3; 2]| Place {
                plane,
                parent: ptr::null(),
                portals: ptr::null(),
                bounds: Bounds { mins, maxs },
            };
            let list = self.store(leafs.iter().map(|leaf| Leaf {
                place: place(ptr::null(), leaf.bounds),
                contents: 0,
                cluster: leaf.cluster,
                area: leaf.area,
                has_collision_surfaces: 0,
                surface_count: leaf.faces.count,
                surfaces: brush.leaf_surfaces.wrapping_add(leaf.faces.first),
                brush_count: leaf.brushes.count,
                brushes: brush.leaf_brushes.wrapping_add(leaf.brushes.first),
                ambient_sounds: [0; 4],
                native_contents: 0,
                portal_mark: 0,
            }));
            brush.leafs = list;
            brush.leaf_count = leafs.len() as c_int;

            let node_list = self.pool.list::<Node>(nodes.len());
            brush.nodes = node_list;
            brush.node_count = nodes.len() as c_int;
            for (i, node) in nodes.iter().enumerate() {
                node_list.add(i).write(Node {
                    place: place(brush.planes.add(node.plane), node.bounds),
                    contents: 0,
                    children: node.children.map(|child| match child {
                        Child::Node(i) => node_list.add(i).cast_const(),
                        Child::Leaf(i) => list.add(i).cast(),
                    }),
                    first_surface: 0,
                    surface_count: 0,
                });
            }
            if complete_tree(node_list, ptr::null()) {
                Ok(())
            } else {
                Err(Problem::damaged())
            }
        }
    }

    /// Loads the light for things that move.
    fn load_light_grid(&self) -> Result<(), Problem> {
        let mut samples = self.file.light_samples()?;
        // SAFETY: `new` got a model, and nothing else uses this part of it. The formats fit the
        // arguments.
        unsafe {
            let quake3 = &mut (*self.model).quake3;
            let world = slice(quake3.models, length(quake3.model_count)).first();
            let bounds = world.map_or([[0.0; 3]; 2], |world| {
                [world.bounds.mins, world.bounds.maxs]
            });
            let grid = LightGrid::new(quake3.light_cell[0], bounds);
            quake3.light_cell[1] = grid.scale;
            quake3.light_bounds = grid.corners;
            quake3.light_size = grid.size;
            quake3.light_place = grid.place().0;
            // Without any, the light comes from somewhere else.
            if samples.is_empty() {
                return Ok(());
            }
            let size = samples.len() * 8;
            let needed = |count: usize| count.wrapping_mul(8) as c_int;
            let Some(count) = grid.count().filter(|&count| count <= samples.len()) else {
                let [x, y, z] = grid.size;
                let needed = needed(grid.count().unwrap_or(usize::MAX));
                let format = c"^1Mod_Q3BSP_LoadLightGrid: invalid lightgrid lump size %i bytes, \
                               should be %i bytes (%ix%ix%i)";
                Con_Printf(format.as_ptr(), size as c_int, needed, x, y, z);
                return Ok(());
            };
            if count != samples.len() {
                let format = c"^3Mod_Q3BSP_LoadLightGrid: Warning: calculated lightgrid size %i \
                               bytes does not match lump size %i\n";
                Con_Printf(format.as_ptr(), needed(count), size as c_int);
                samples.truncate(count);
            }
            if self.brightness != Brightness::Even {
                let bytes = self.brightness.bytes();
                for part in samples.iter_mut().flat_map(|sample| &mut sample[..6]) {
                    *part = bytes[usize::from(*part)];
                }
            }
            quake3.light_samples = PoolArray::copy_of(self.pool, &samples).leak().cast();
            quake3.light_count = count as c_int;

            let texture = (mod_q3bsp_lightgrid_texture.integer != 0)
                .then(|| grid.texture(&samples, &mod_md3_sin))
                .flatten();
            if let Some(texture) = texture {
                quake3.light_texture_size = texture.size;
                quake3.light_texture_place = texture.place.0;
                let [width, height, depth] = texture.size;
                quake3.light_texture = R_LoadTexture3D(
                    (*self.model).texture_pool,
                    c"lightgrid".as_ptr(),
                    width,
                    height,
                    depth,
                    texture.pixels.as_ptr().cast(),
                    RGBA,
                    CLAMP,
                    0,
                    ptr::null(),
                );
            }
        }
        Ok(())
    }

    /// Loads which leafs are visible from each other.
    fn load_visibility(&self) -> Result<(), Problem> {
        // SAFETY: `new` got a model, and nothing else uses this part of it.
        unsafe {
            let brush = &mut (*self.model).brush;
            let leafs = slice(brush.leafs, self.counts.leafs);
            let found = self
                .file
                .visibility(leafs.iter().map(|leaf| leaf.cluster))?;
            let mut clusters = PoolBytes::new(self.pool, found.total());
            match found.bits {
                Some(bits) => clusters.copy_from_slice(bits),
                None => clusters.fill(0xFF),
            }
            brush.cluster_count = found.clusters;
            brush.cluster_size = found.size;
            brush.clusters = clusters.into_raw();
        }
        Ok(())
    }

    /// Calculates the checksums of the map, with which clients prove that they have the same.
    fn check_sums(&self) {
        let mut sums = [0, 0];
        for (lump, is_in_second) in self.file.checked_lumps() {
            // SAFETY: the function only reads this many bytes.
            unsafe {
                let sum = Com_BlockChecksum(lump.as_ptr().cast_mut().cast(), lump.len() as c_int);
                sums[0] ^= sum;
                if is_in_second {
                    sums[1] ^= sum;
                    CL_KeepaliveMessage(false);
                }
            }
        }
        // SAFETY: `new` got a model.
        unsafe { (*self.model).brush.checksums = sums };
    }

    /// Loads everything that all parts of the map share.
    fn load(&mut self) -> Result<(), Problem> {
        // SAFETY: `new` got a model.
        unsafe {
            self.check_sums();
            if (*self.model).texture_pool.is_null() {
                (*self.model).texture_pool = R_AllocTexturePool();
            }
            self.load_entities();
            self.load_textures()?;
            self.load_planes()?;
            self.load_brushes()?;
            let effects = self.load_effects()?;
            let vertices = self.file.vertices(&self.brightness.values())?;
            (*self.model).lit |= vertices.is_lit;
            let count = vertices.positions.len();
            let elements = self.file.elements(count, |problem| self.print(&problem))?;
            let lightmaps = self.load_lightmaps()?;
            self.load_faces(&vertices, &elements, &self.limits(effects, lightmaps))?;
        }
        self.load_models()?;
        self.load_tree()?;
        self.load_light_grid()?;
        self.load_visibility()
    }

    /// Makes the models for the world and all parts that can move.
    fn make_parts(&self) {
        // SAFETY: `new` got a model, which is complete except for what is set here. The parts are
        // other models. All lists have these lengths.
        unsafe {
            let main = self.model;
            let count = length((*main).quake3.model_count);
            let submodels = self.pool.list::<*const Model>(count);
            (*main).brush.submodel_count = count as c_int;
            (*main).brush.submodels = submodels;
            let surface_count = (*main).surface_count;
            (*main).sorted_surfaces = self.pool.list::<c_int>(length(surface_count));
            for i in 0..count {
                let mut model = main;
                if i > 0 {
                    let name = format!("*{i}");
                    let name = &name.as_bytes()[..name.len().min(9)];
                    model = Mod_FindName(to_c(name).as_ptr(), self.name());
                    ptr::copy_nonoverlapping(main, model, 1);
                    copy_name(&raw mut (*model).name, name, c"Mod_Q3BSP_Load");
                    let part = &mut *model;
                    part.brush.parent = main;
                    // They belong to the main model.
                    part.texture_pool = ptr::null_mut();
                    part.pool = ptr::null_mut();
                    part.brush.visibility_functions = [ptr::null(); 6];
                    part.brush.light_function = ptr::null();
                    part.brush.ambient_function = ptr::null();
                }
                submodels.add(i).write(model);
                let part = &*(*main).quake3.models.add(i);
                {
                    let model = &mut *model;
                    model.brush.submodel = i as c_int;
                    let [first, count] = part.surfaces;
                    model.submodel_surfaces = [first, first + count];
                    [model.first_brush, model.brush_count] = part.brushes;
                    set_bounds(model, part.bounds);
                }
                Mod_SetDrawSkyAndWater(model);
                Mod_MakeCollisionBIH(model, false, &raw mut (*model).collision_tree);
                Mod_MakeCollisionBIH(model, true, &raw mut (*model).render_tree);
                // The other parts get a copy of these.
                if i == 0 {
                    Mod_BuildVBOs();
                }
            }
            Mod_MakeSortedSurfaces(main);
        }
    }
}

/// Sets how much space a part of a map needs, in any direction.
///
/// # Safety
///
/// The model must have all of its surfaces and vertices.
unsafe fn set_bounds(model: &mut Model, mut bounds: Bounds) {
    // SAFETY: the caller guarantees this.
    let (surfaces, vertices) = unsafe {
        (
            slice(model.surfaces, length(model.surface_count)),
            slice(model.mesh.vertices, length(model.mesh.vertex_count)),
        )
    };
    // The box from the compiler is sometimes too small, because it is meant for the light.
    let [first, end] = model.submodel_surfaces.map(length);
    for surface in surfaces.get(first..end).unwrap_or_default() {
        let first = length(surface.first_vertex);
        let vertices = vertices.get(first..first + length(surface.vertex_count));
        for &vertex in vertices.unwrap_or_default() {
            bounds = bounds.union(&Bounds {
                mins: vertex,
                maxs: vertex,
            });
        }
    }
    let Bounds { mins, maxs } = bounds;
    let corner = [0, 1, 2].map(|i| {
        let [a, b] = [mins[i].abs(), maxs[i].abs()];
        if a > b { a } else { b }
    });
    let flat = corner[0] * corner[0] + corner[1] * corner[1];
    let radius = (flat + corner[2] * corner[2]).sqrt();
    let yaw_radius = flat.sqrt();
    model.bounds = [
        bounds,
        Bounds {
            mins: [-yaw_radius, -yaw_radius, mins[2]],
            maxs: [yaw_radius, yaw_radius, maxs[2]],
        },
        Bounds {
            mins: [-radius; 3],
            maxs: [radius; 3],
        },
    ];
    model.radius = radius;
    model.radius_squared = radius * radius;
}

/// Sets the functions for maps in this format.
///
/// # Safety
///
/// `model` must be a model that is loaded now.
unsafe fn set_functions(model: *mut Model) {
    // SAFETY: the caller guarantees this. The types of the functions only differ in what pointers
    // are to.
    unsafe {
        let model = &mut *model;
        model.centered_sounds = 1;
        // The type of the trace isn't in the types of the pointers.
        let trace_line = Mod_CollisionBIH_TraceLine as *const c_void;
        let trace_line = transmute::<*const c_void, TraceLine>(trace_line);
        let trace_box = Mod_CollisionBIH_TraceBox as *const c_void;
        let trace_brush = Mod_CollisionBIH_TraceBrush as *const c_void;
        let trace_point = Mod_CollisionBIH_TracePoint as *const c_void;
        model.trace_box = Some(transmute::<*const c_void, TraceBox>(trace_box));
        model.trace_brush = Some(transmute::<*const c_void, TraceBrush>(trace_brush));
        model.trace_line = Some(trace_line);
        model.trace_point = Some(transmute::<*const c_void, TracePoint>(trace_point));
        model.point_contents = Mod_CollisionBIH_PointSuperContents as *const c_void;
        model.trace_visible = Some(trace_line);
        let brush = &mut model.brush;
        brush.sight_function = Mod_Q3BSP_TraceLineOfSight as *const c_void;
        brush.contents_functions = [
            Mod_Q3BSP_SuperContentsFromNativeContents as *const c_void,
            Mod_Q3BSP_NativeContentsFromSuperContents as *const c_void,
        ];
        brush.visibility_functions = [
            Mod_BSP_GetPVS as *const c_void,
            Mod_BSP_FatPVS as *const c_void,
            Mod_BSP_BoxTouchingPVS as *const c_void,
            Mod_BSP_BoxTouchingLeafPVS as *const c_void,
            Mod_BSP_BoxTouchingVisibleLeafs as *const c_void,
            Mod_BSP_FindBoxClusters as *const c_void,
        ];
        brush.light_function = Mod_Q3BSP_LightPoint as *const c_void;
        brush.find_free_place = Some(Mod_BSP_FindNonSolidLocation);
        brush.ambient_function = ptr::null();
        brush.round_up_box = None;
        brush.find_leaf = Mod_BSP_PointInLeaf as *const c_void;
        model.draw = Some(R_Mod_Draw);
        model.draw_depth = Some(R_Mod_DrawDepth);
        model.draw_debug = Some(R_Mod_DrawDebug);
        model.draw_prepass = Some(R_Mod_DrawPrepass);
        model.light_info_function = R_Mod_GetLightInfo as *const c_void;
        model.shadow_functions = [
            R_Mod_CompileShadowMap as *const c_void,
            R_Mod_DrawShadowMap as *const c_void,
        ];
        model.draw_light = R_Mod_DrawLight as *const c_void;
    }
}

/// Loads a map.
///
/// # Safety
///
/// `model` must be the model that is loaded now.
unsafe fn load(model: *mut Model, data: &[u8]) -> Result<(), Problem> {
    // SAFETY: the caller guarantees this. The formats fit the arguments.
    unsafe {
        (*model).data_type = c"Q3BSP".as_ptr();
        (*model).kind = MAP;
        (*model).brush.formats = [false, false, false, false, true, true];
        // There are no other textures, but messages about that would be annoying.
        (*model).frame_count = 2;
        (*model).skin_count = 1;
        let file = MapFile::open(data)?;
        set_functions(model);
        let mut loading = Loading::new(file);
        loading.load()?;

        if mod_bsp_portalize.integer != 0 && !loading.is_dedicated {
            make_portals().map_err(|problem| {
                Problem::plain(format!("Mod_BSP_RecursiveNodePortals: {problem}"))
            })?;
        }
        (*model).brush.water_alpha = true;
        (*model).brush.leaf_count = count_leafs((*model).brush.nodes) as c_int;
        loading.make_parts();
        if loading.brightness == Brightness::ToLinear {
            // The middle of the values of a lightmap stays the same.
            (*model).lightmap_scale *= 2.336;
        }
        let (brush, mesh) = (&(*model).brush, &(*model).mesh);
        Con_DPrintf(
            c"Stats for q3bsp model \"%s\": %i faces, %i nodes, %i leafs, %i clusters, %i \
              clusterportals, mesh: %i vertices, %i triangles, %i surfaces\n"
                .as_ptr(),
            loading.name(),
            (*model).surface_count,
            brush.node_count,
            brush.leaf_count,
            brush.cluster_count,
            brush.portal_count,
            mesh.vertex_count,
            mesh.triangle_count,
            (*model).surface_count,
        );
    }
    Ok(())
}

/// Loads a map in the format of Quake 3.
///
/// # Safety
///
/// `model` must be the model that is loaded now, and `buffer` readable until `end`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_Q3BSP_Load(model: *mut Model, buffer: *mut c_void, end: *mut c_void) {
    let size = end.addr().saturating_sub(buffer.addr());
    // SAFETY: the caller guarantees this. Everything that `load` needed is gone when a problem is
    // reported.
    unsafe {
        let result = load(model, slice(buffer.cast(), size));
        report(result, None);
    }
}
