//! Replaces the functions `Mod_Mesh_*` of `model_shared.c`, which put a mesh together for each
//! frame: what is drawn on the screen, polygons of QuakeC programs, and beams.
//!
//! Creating such a model and removing it is still C, because it consists of pointers to C
//! functions.

use core::ffi::{CStr, c_char, c_int, c_void};
use core::ptr;
use core::slice::from_raw_parts_mut;

use dp_math::vector::Vec3;
use dp_model::dynamic::{self, FREE, Vertex, Vertices};

use crate::engine::{self, Con_DPrint, Setting};
use crate::model::{Buffer, Draw, Model, Surface, Texture};
use crate::raw::{length, slice, slice_mut};

const FILE: &CStr = c"model_shared_mesh.rs";

/// `DRAWFLAG_MASK`
const BLENDING: c_int = 0xff;
/// `MATERIALFLAG_ADD`, `MATERIALFLAG_BLENDED` and `MATERIALFLAG_CUSTOMBLEND`
const ADD: c_int = 0x4;
const BLENDED: c_int = 0x1000;
const CUSTOM_BLEND: c_int = 0x2000;
/// `MATERIALFLAG_SKY`
pub const SKY: c_int = 0x80;
/// `MATERIALFLAG_WATERSHADER`, `_REFRACTION`, `_REFLECTION` and `_CAMERA`
pub const WATER: c_int = 0x4_0000 | 0x8_0000 | 0x10_0000 | 0x200_0000;

unsafe extern "C" {
    /// Whether to look for mistakes in meshes.
    static mut gl_paranoid: Setting;

    /// Whether what is drawn now has no depth.
    safe fn Bridge_Is2D() -> bool;
    /// Loads a material, or uses an image with this name. The last two are for the latter.
    fn Mod_LoadTextureFromQ3Shader(
        pool: *mut c_void,
        model: *const c_char,
        texture: *mut Texture,
        name: *const c_char,
        warn: bool,
        fallback: bool,
        texture_flags: c_int,
        material_flags: c_int,
    ) -> bool;
    /// The directions of the texture's axes for each vertex.
    fn Mod_BuildTextureVectorsFromNormals(
        first_vertex: c_int,
        vertex_count: c_int,
        triangle_count: c_int,
        vertices: *const Vec3,
        texcoords: *const [f32; 2],
        normals: *const Vec3,
        elements: *const [c_int; 3],
        tangents: *mut Vec3,
        bitangents: *mut Vec3,
        weigh_by_area: bool,
    );
    /// Copies data to a buffer for this frame.
    fn R_BufferData_Store(
        size: usize,
        data: *const c_void,
        kind: c_int,
        offset: *mut c_int,
    ) -> *mut c_void;
    fn R_Mod_DrawSky(entity: *mut c_void);
    fn R_Mod_DrawAddWaterPlanes(entity: *mut c_void);
}

/// Kinds of buffers, `r_bufferdata_type_t`
const VERTICES: c_int = 0;
const SHORT_ELEMENTS: c_int = 1;
const ELEMENTS: c_int = 2;

/// Makes room for `count` values in an array of a mesh.
///
/// # Safety
///
/// The pool and the array must belong to the same model, and nothing may use the array.
#[inline(never)]
unsafe fn grow<T>(pool: *mut c_void, array: &mut *const T, count: c_int, line: u32) {
    let size = length(count) * size_of::<T>();
    let old = array.cast_mut().cast();
    // SAFETY: the caller guarantees this.
    *array = unsafe { engine::reallocate(pool, old, size, FILE, line) }.cast();
}

/// Removes all that a mesh has, to fill it again for the next frame.
///
/// # Safety
///
/// The model must come from `Mod_Mesh_Create`, and nothing else may use it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_Mesh_Reset(model: *mut Model) {
    // SAFETY: the caller guarantees this. The table has this size.
    let (model, table) = unsafe {
        let model = &mut *model;
        let mesh = &model.mesh;
        let table = slice_mut(mesh.table.cast_mut(), length(mesh.table_size));
        (model, table)
    };
    model.surface_count = 0;
    model.mesh.vertex_count = 0;
    model.mesh.triangle_count = 0;
    table.fill(FREE);
    model.draw_background = [None; 2];
}

/// The material with this name and these hints. It is loaded if the mesh doesn't have it yet.
///
/// # Safety
///
/// As for [`Mod_Mesh_Reset`]. The name must be a string. Pointers to materials are only valid
/// until the next call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_Mesh_GetTexture(
    model: *mut Model,
    name: *const c_char,
    draw_flags: c_int,
    texture_flags: c_int,
    material_flags: c_int,
) -> *mut Texture {
    let blending = draw_flags & BLENDING;
    let hints = [blending, texture_flags, material_flags];
    // SAFETY: the caller guarantees this. There is room for `max_textures`, and the first
    // `texture_count` of them are loaded. A material that C has cleared or loaded is valid.
    unsafe {
        let (model_name, model) = (&raw const (*model).name, &mut *model);
        let text = CStr::from_ptr(name).to_bytes_with_nul();
        let textures = slice(model.texture_list, length(model.texture_count));
        let is_same = |texture: &Texture| texture.hints == hints && texture.name.starts_with(text);
        if let Some(index) = textures.iter().position(is_same) {
            return model.texture_list.cast_mut().add(index);
        }
        if model.max_textures <= model.texture_count {
            let old = model.texture_list.addr();
            let old_size = length(model.texture_count) * size_of::<Texture>();
            model.max_textures = (model.max_textures * 2).max(1024);
            let count = model.max_textures;
            grow(model.pool, &mut model.texture_list, count, line!());
            let surfaces = slice_mut(model.surfaces.cast_mut(), length(model.surface_count));
            for surface in surfaces {
                // Surfaces follow the materials of this list.
                let offset = surface.texture.addr().wrapping_sub(old);
                if offset < old_size {
                    surface.texture = model.texture_list.byte_add(offset);
                }
            }
        }
        let place = length(model.texture_count);
        model.texture_count += 1;
        let texture = model.texture_list.cast_mut().add(place);
        Mod_LoadTextureFromQ3Shader(
            model.pool,
            model_name.cast(),
            texture,
            name,
            true,
            true,
            texture_flags,
            material_flags,
        );
        let texture = &mut *texture;
        texture.hints = hints;
        let (flags, blend) = match blending {
            1 => (ADD | BLENDED, None),
            // Multiplied with what is there: once, twice, and with the inverse.
            2 => (CUSTOM_BLEND | BLENDED, Some([0x306, 0])),
            3 => (CUSTOM_BLEND | BLENDED, Some([0x306, 0x300])),
            4 => (CUSTOM_BLEND | BLENDED, Some([0x307, 1])),
            _ => return texture,
        };
        texture.base_material |= flags;
        texture.material = texture.base_material;
        if let Some(blend) = blend {
            texture.custom_blend = blend;
        }
        texture
    }
}

/// Starts a surface with this material. If `batch` is true and the last one has the same,
/// this returns that one.
///
/// # Safety
///
/// As for [`Mod_Mesh_Reset`]. The material must be valid until the mesh is reset. Pointers to
/// surfaces are only valid until the next call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_Mesh_AddSurface(
    model: *mut Model,
    texture: *mut Texture,
    batch: bool,
) -> *mut Surface {
    // SAFETY: the caller guarantees this. There is room for `max_surfaces`, and null pointers
    // and zeros are valid for all that a surface consists of.
    unsafe {
        let model = &mut *model;
        let count = length(model.surface_count);
        if batch && count > 0 {
            let last = model.surfaces.cast_mut().add(count - 1);
            if ptr::eq((*last).texture, texture) {
                return last;
            }
        }
        if model.max_surfaces == model.surface_count {
            model.max_surfaces = 2 * model.surface_count.max(64);
            let count = model.max_surfaces;
            grow(model.pool, &mut model.surfaces, count, line!());
            grow(model.pool, &mut model.sorted_surfaces, count, line!());
        }
        let surface = model.surfaces.cast_mut().add(count);
        model.surface_count += 1;
        surface.write_bytes(0, 1);
        (*surface).texture = texture;
        (*surface).first_triangle = model.mesh.triangle_count;
        (*surface).first_vertex = model.mesh.vertex_count;
        let flags = (*texture).base_material;
        if flags & SKY != 0 {
            model.draw_background[0] = Some(R_Mod_DrawSky as Draw);
        }
        if flags & WATER != 0 {
            model.draw_background[1] = Some(R_Mod_DrawAddWaterPlanes as Draw);
        }
        surface
    }
}

/// All vertices of a mesh, and the room for more.
///
/// # Safety
///
/// As for [`Mod_Mesh_Reset`]. There must be room for at least one vertex, so that no array is
/// missing. Nothing else may use the vertices while this is alive.
#[inline(always)]
unsafe fn vertices<'a>(model: *mut Model) -> Vertices<'a> {
    // SAFETY: the caller guarantees this. All arrays have room for this many.
    unsafe {
        let mesh = &(*model).mesh;
        let count = length(mesh.max_vertices);
        Vertices {
            positions: from_raw_parts_mut(mesh.vertices.cast_mut(), count),
            normals: from_raw_parts_mut(mesh.normals.cast_mut(), count),
            texcoords: from_raw_parts_mut(mesh.texcoords.cast_mut(), count),
            light_texcoords: from_raw_parts_mut(mesh.light_texcoords.cast_mut(), count),
            colors: from_raw_parts_mut(mesh.colors.cast_mut(), count),
            table: from_raw_parts_mut(mesh.table.cast_mut(), length(mesh.table_size)),
        }
    }
}

/// Makes room for twice as many vertices. The table then only has those of the surface.
///
/// # Safety
///
/// As for [`Mod_Mesh_Reset`].
#[cold]
unsafe fn grow_vertices(model: *mut Model, first: c_int) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let (pool, mesh) = ((*model).pool, &mut (*model).mesh);
        mesh.max_vertices = (mesh.vertex_count * 2).max(256);
        let count = mesh.max_vertices;
        grow(pool, &mut mesh.vertices, count, line!());
        for tangents in &mut mesh.tangents {
            grow(pool, tangents, count, line!());
        }
        grow(pool, &mut mesh.normals, count, line!());
        grow(pool, &mut mesh.texcoords, count, line!());
        grow(pool, &mut mesh.light_texcoords, count, line!());
        grow(pool, &mut mesh.colors, count, line!());
        // The largest power of two that this can be divided by. It is one already, because
        // the number of vertices starts with one.
        let size = 4 * count;
        mesh.table_size = size & size.wrapping_neg();
        let size = mesh.table_size;
        grow(pool, &mut mesh.table, size, line!());
        let used = length(first)..length(mesh.vertex_count);
        vertices(model).rebuild_table(used);
    }
}

/// The number of a vertex: one that the surface has already if it is the same in everything,
/// or a new one.
///
/// # Safety
///
/// As for [`Mod_Mesh_Reset`]. The surface must be the last one of the model.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_Mesh_IndexForVertex(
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
) -> c_int {
    let vertex = Vertex {
        position: [x, y, z],
        normal: [nx, ny, nz],
        texcoord: [s, t],
        light_texcoord: [u, v],
        color: [r, g, b, a],
    };
    // SAFETY: the caller guarantees this. Surfaces, vertices and the model are apart in memory.
    unsafe {
        let surface = &mut *surface;
        let first = surface.first_vertex;
        if (*model).mesh.max_vertices == (*model).mesh.vertex_count {
            grow_vertices(model, first);
        }
        let count = (*model).mesh.vertex_count;
        let (index, is_new) = vertices(model).find_or_add(&vertex, length(first), length(count));
        if is_new {
            (*model).mesh.vertex_count = count + 1;
            let bounds = &mut surface.bounds;
            if surface.vertex_count > 0 {
                dynamic::include(&mut bounds.mins, &mut bounds.maxs, vertex.position);
            } else {
                (bounds.mins, bounds.maxs) = (vertex.position, vertex.position);
            }
            surface.vertex_count = count + 1 - first;
        }
        index as c_int
    }
}

/// Adds a triangle to the last surface.
///
/// # Safety
///
/// As for [`Mod_Mesh_IndexForVertex`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_Mesh_AddTriangle(
    model: *mut Model,
    surface: *mut Surface,
    a: c_int,
    b: c_int,
    c: c_int,
) {
    // SAFETY: the caller guarantees this. Both arrays have room for `max_triangles`.
    unsafe {
        let (pool, mesh) = ((*model).pool, &mut (*model).mesh);
        if mesh.max_triangles == mesh.triangle_count {
            mesh.max_triangles = 2 * mesh.triangle_count.max(128);
            let count = mesh.max_triangles;
            grow(pool, &mut mesh.short_elements, count, line!());
            grow(pool, &mut mesh.elements, count, line!());
        }
        let place = length(mesh.triangle_count);
        let short = [a, b, c].map(|element| element as u16);
        mesh.short_elements.cast_mut().add(place).write(short);
        mesh.elements.cast_mut().add(place).write([a, b, c]);
        mesh.triangle_count += 1;
        (*surface).triangle_count += 1;
    }
}

/// Puts surfaces with the same material behind each other. Returns how many there are.
fn sort(surfaces: &mut [Surface], sorted: &mut [c_int]) -> c_int {
    let mut places = sorted.iter_mut();
    let mut count = 0;
    for surface in &mut *surfaces {
        surface.included = false;
    }
    for first in 0..surfaces.len() {
        if surfaces[first].included {
            continue;
        }
        let texture = surfaces[first].texture;
        for (index, surface) in surfaces.iter_mut().enumerate().skip(first) {
            if !surface.included && ptr::eq(surface.texture, texture) {
                surface.included = true;
                if let Some(place) = places.next() {
                    *place = index as c_int;
                    count += 1;
                }
            }
        }
    }
    count
}

/// Replaces numbers of vertices that don't belong to the surface by the first one that does.
/// Returns whether there were any.
fn repair(surfaces: &[Surface], elements: &mut [[c_int; 3]]) -> bool {
    let mut is_wrong = false;
    for surface in surfaces {
        let first = surface.first_vertex;
        let vertices = first..first.wrapping_add(surface.vertex_count);
        let start = length(surface.first_triangle);
        let end = start + length(surface.triangle_count);
        let Some(triangles) = elements.get_mut(start..end) else {
            continue;
        };
        for element in triangles.as_flattened_mut() {
            if !vertices.contains(element) {
                *element = first;
                is_wrong = true;
            }
        }
    }
    is_wrong
}

/// Looks for triangles that use vertices of other surfaces.
///
/// # Safety
///
/// As for [`Mod_Mesh_Reset`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_Mesh_Validate(model: *mut Model) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let model = &*model;
        let surfaces = slice(model.surfaces, length(model.surface_count));
        let count = length(model.mesh.triangle_count);
        if repair(surfaces, slice_mut(model.mesh.elements.cast_mut(), count)) {
            let text = c"^3Mod_Mesh_Validate: detected corrupt surface - debug me!\n";
            Con_DPrint(text.as_ptr());
        }
    }
}

/// Copies an array of a mesh to a buffer for this frame. Without an array, there is none.
///
/// # Safety
///
/// The array must be null or have this many values.
unsafe fn upload<T>(array: *const T, count: c_int, kind: c_int) -> Option<Buffer> {
    if array.is_null() {
        return None;
    }
    let (size, mut offset) = (length(count) * size_of::<T>(), 0);
    // SAFETY: the caller guarantees this.
    let buffer = unsafe { R_BufferData_Store(size, array.cast(), kind, &mut offset) };
    Some(Buffer { buffer, offset })
}

/// Prepares a mesh to be drawn: how large it is, the order of its surfaces, and buffers.
///
/// # Safety
///
/// As for [`Mod_Mesh_Reset`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_Mesh_Finalize(model: *mut Model) {
    // SAFETY: the caller guarantees this. All arrays have as many values as the mesh says.
    unsafe {
        if gl_paranoid.integer != 0 {
            Mod_Mesh_Validate(model);
        }
        let model = &mut *model;
        let vertex_count = model.mesh.vertex_count;
        let extent = dynamic::extent(slice(model.mesh.vertices, length(vertex_count)));
        for (bounds, [mins, maxs]) in model.bounds.iter_mut().zip(extent.bounds) {
            (bounds.mins, bounds.maxs) = (mins, maxs);
        }
        model.radius = extent.radius;
        model.radius_squared = extent.radius_squared;

        let surfaces = slice_mut(model.surfaces.cast_mut(), length(model.surface_count));
        let sorted = slice_mut(
            model.sorted_surfaces.cast_mut(),
            length(model.surface_count),
        );
        model.submodel_surfaces = [0, sort(surfaces, sorted)];

        let mesh = &mut model.mesh;
        if !Bridge_Is2D() {
            Mod_BuildTextureVectorsFromNormals(
                0,
                vertex_count,
                mesh.triangle_count,
                mesh.vertices,
                mesh.texcoords,
                mesh.normals,
                mesh.elements,
                mesh.tangents[0].cast_mut(),
                mesh.tangents[1].cast_mut(),
                true,
            );
        }

        let store = |place: &mut Buffer, new: Option<Buffer>| match new {
            Some(new) => *place = new,
            // The offset stays as it was.
            None => place.buffer = ptr::null(),
        };
        let triangles = mesh.triangle_count;
        let short = upload(mesh.short_elements, triangles, SHORT_ELEMENTS);
        store(&mut mesh.short_element_buffer, short);
        let long = upload(mesh.elements, triangles, ELEMENTS);
        store(&mut mesh.element_buffer, long);
        let arrays = [
            upload(mesh.vertices, vertex_count, VERTICES),
            upload(mesh.tangents[0], vertex_count, VERTICES),
            upload(mesh.tangents[1], vertex_count, VERTICES),
            upload(mesh.normals, vertex_count, VERTICES),
            upload(mesh.texcoords, vertex_count, VERTICES),
            upload(mesh.light_texcoords, vertex_count, VERTICES),
            upload(mesh.colors, vertex_count, VERTICES),
            upload(mesh.skeletal[0], vertex_count, VERTICES),
        ];
        for (place, new) in mesh.buffers.iter_mut().zip(arrays) {
            store(place, new);
        }
        let last = upload(mesh.skeletal[1], vertex_count, VERTICES);
        mesh.last_buffer = last.as_ref().map_or(ptr::null(), |new| new.buffer);
        if let Some(last) = last {
            mesh.last_offset = last.offset;
        }
    }
}
