//! Replaces the functions of `model_shared.c` that calculate something for the triangles of models,
//! allocate them, and give them to the graphics card, and `Mod_ShadowMesh_*`.
//!
//! `Mod_Mesh_*` is in `model_shared_mesh.rs`. Loading materials is still in C.

use core::ffi::{CStr, c_char, c_int, c_void};
use core::ptr::{self, NonNull};

use dp_math::vector::Vec3;
use dp_model::triangles::{self, HEADS, Mistakes, Shape, Triangle, Welder};

use crate::engine::{self, Con_Print, Con_Printf, MeshBuffer, Setting};
use crate::model::{Buffer, Draw, Mesh, Model, Surface};
use crate::pool::{Pool, PoolArray, PoolBox};
use crate::raw::{length, slice, slice_mut};

const FILE: &CStr = c"model_shared_geometry.rs";

/// `MATERIALFLAG_SKY`
const SKY: c_int = 0x80;
/// `MATERIALFLAG_WATERSHADER`, `_REFRACTION`, `_REFLECTION` and `_CAMERA`
const WATER: c_int = 0x4_0000 | 0x8_0000 | 0x10_0000 | 0x200_0000;
/// `SUPERCONTENTS_SOLID`
const SOLID: c_int = 1;
/// Meshes with more vertices need numbers with 32 bits.
const SHORT_VERTICES: c_int = 1 << 16;

unsafe extern "C" {
    /// The model that is loaded now.
    static loadmodel: *mut Model;
    /// Whether to look for mistakes in meshes.
    static mut gl_paranoid: Setting;

    fn CL_KeepaliveMessage(read_messages: bool);
    /// Whether there is no client.
    fn Bridge_IsDedicated() -> bool;
    /// Copies data to the graphics card. The last four say whether these are numbers of vertices,
    /// whether they are for a shader, whether they change, and whether the numbers have 16 bits.
    fn R_Mesh_CreateMeshBuffer(
        data: *const c_void,
        size: usize,
        name: *const c_char,
        is_index: bool,
        is_uniform: bool,
        is_dynamic: bool,
        is_short: bool,
    ) -> *mut MeshBuffer;
    fn R_Mesh_DestroyMeshBuffer(buffer: *mut MeshBuffer);
    fn R_Mod_DrawSky(entity: *mut c_void);
    fn R_Mod_DrawAddWaterPlanes(entity: *mut c_void);
}

/// Tells the server that the client is still there, because loading can take a while.
fn keep_alive() {
    // SAFETY: this doesn't read messages, so nothing else changes.
    unsafe { CL_KeepaliveMessage(false) };
}

/// Replaces numbers of vertices that aren't in `first..first + vertex_count`, and prints a message
/// if there are any. Returns whether all were valid. If both lists are there, they have to be the
/// same.
///
/// # Safety
///
/// Both lists must be null or have `triangle_count` triangles, and `file` must be a C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_ValidateElements(
    elements: *mut Triangle,
    short_elements: *mut [u16; 3],
    triangle_count: c_int,
    first: c_int,
    vertex_count: c_int,
    file: *const c_char,
    line: c_int,
) -> bool {
    let last = first.wrapping_add(vertex_count).wrapping_sub(1);
    let count = length(triangle_count);
    // SAFETY: the caller guarantees this.
    let (long, short) = unsafe {
        (
            slice_mut(elements, count).as_flattened_mut(),
            slice_mut(short_elements, count).as_flattened_mut(),
        )
    };
    let is_wrong = |element: c_int| element < first || element > last;
    // Both count for the first message, because of bug 222 in KNOWN_BUGS.md.
    let invalid = Mistakes::find(long.iter().map(|&element| is_wrong(element))).and(
        Mistakes::find(short.iter().map(|&element| is_wrong(element.into()))),
    );
    let pairs = short.iter().zip(&*long);
    let different = Mistakes::find(pairs.map(|(&short, &long)| c_int::from(short) != long));
    if invalid.count == 0 && different.count == 0 {
        return true;
    }
    let long_at = |place: usize| long.get(place).copied().unwrap_or(0);
    let short_at = |place: usize| short.get(place).map_or(0, |&element| c_int::from(element));
    // SAFETY: the formats match, and `file` is a C string.
    unsafe {
        Con_Printf(
            c"Mod_ValidateElements(%i, %i, %i, %p, %p) called at %s:%d".as_ptr(),
            triangle_count.wrapping_mul(3),
            first,
            last,
            elements,
            short_elements,
            file,
            line,
        );
        Con_Printf(
            c", %i elements are invalid in element3i (example: element3i[%i] == %i)".as_ptr(),
            invalid.count as c_int,
            invalid.last as c_int,
            long_at(invalid.last),
        );
        Con_Printf(
            c", %i elements are invalid in element3s (example: element3s[%i] == %i)".as_ptr(),
            0,
            0,
            short_at(0),
        );
        Con_Printf(
            c", %i elements mismatch between element3i and element3s (example: element3s[%i] is %i and element3i[%i] is %i)"
                .as_ptr(),
            different.count as c_int,
            different.last as c_int,
            short_at(different.last),
            different.last as c_int,
            long_at(different.last),
        );
        Con_Print(
            c".  Please debug the engine code - these elements have been modified to not crash, but nothing more.\n"
                .as_ptr(),
        );
    }
    for element in long.iter_mut().filter(|element| is_wrong(**element)) {
        *element = first;
    }
    for element in short.iter_mut().filter(|x| is_wrong((**x).into())) {
        *element = first as u16;
    }
    for (short, &long) in short.iter_mut().zip(&*long) {
        *short = long as u16;
    }
    false
}

/// The number of values before the end of a part, for lists that start with the first vertex.
fn end(first: c_int, count: c_int) -> usize {
    length(first) + length(count)
}

/// Calculates the normals of some vertices, see [`triangles::normals`].
///
/// # Safety
///
/// Both lists of vertices must have `first + vertex_count` of them and be apart in memory, and
/// `elements` must have `triangle_count` triangles.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_BuildNormals(
    first: c_int,
    vertex_count: c_int,
    triangle_count: c_int,
    vertices: *const Vec3,
    elements: *const Triangle,
    normals: *mut Vec3,
    by_area: bool,
) {
    let count = end(first, vertex_count);
    // SAFETY: the caller guarantees this.
    unsafe {
        triangles::normals(
            length(first),
            slice(vertices, count),
            slice(elements, length(triangle_count)),
            slice_mut(normals, count),
            by_area,
        );
    }
}

/// Calculates the directions of the texture's axes for some vertices, see [`triangles::tangents`].
///
/// # Safety
///
/// As for [`Mod_BuildNormals`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_BuildTextureVectorsFromNormals(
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
) {
    let count = end(first, vertex_count);
    // SAFETY: the caller guarantees this.
    unsafe {
        let shape = Shape {
            positions: slice(vertices, count),
            texcoords: slice(texcoords, count),
            normals: slice(normals, count),
        };
        triangles::tangents(
            length(first),
            shape,
            slice(elements, length(triangle_count)),
            [slice_mut(tangents, count), slice_mut(bitangents, count)],
            by_area,
        );
    }
}

/// Rounds numbers down to multiples of `step`.
///
/// # Safety
///
/// There must be `size` numbers for each vertex.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_SnapVertices(
    size: c_int,
    vertex_count: c_int,
    vertices: *mut f32,
    step: f32,
) {
    // SAFETY: the caller guarantees this.
    let vertices = unsafe { slice_mut(vertices, length(size) * length(vertex_count)) };
    triangles::snap(vertices, step);
}

/// Copies the triangles that aren't lines or points. Returns how many these are.
///
/// # Safety
///
/// Both lists must have `count` triangles, and can be the same. All vertices must exist.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_RemoveDegenerateTriangles(
    count: c_int,
    elements: *const Triangle,
    out: *mut Triangle,
    vertices: *const Vec3,
) -> c_int {
    let mut kept = 0;
    for place in 0..length(count) {
        // SAFETY: the caller guarantees this. There are no references to the lists, and nothing is
        // written behind the place that is read.
        unsafe {
            let triangle = elements.add(place).read();
            let corners = triangle.map(|vertex| vertices.offset(vertex as isize).read());
            if triangles::has_area([0, 1, 2], &corners) {
                out.add(kept).write(triangle);
                kept += 1;
            }
        }
    }
    kept as c_int
}

/// Allocates the vertices and triangles of the model that is loaded, all of them in one block.
///
/// # Safety
///
/// A model must be loaded now, and `pool` must be a memory pool.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_AllocSurfMesh(
    pool: *mut c_void,
    vertex_count: c_int,
    triangle_count: c_int,
    lightmap_offsets: bool,
    colors: bool,
) {
    /// Takes the next `count` values of the block.
    fn take<T>(place: &mut usize, count: usize) -> Option<usize> {
        let start = *place;
        *place = place.saturating_add(count.saturating_mul(size_of::<T>()));
        (count > 0).then_some(start)
    }
    let (vertices, triangles) = (length(vertex_count), length(triangle_count));
    let has_short = vertex_count <= SHORT_VERTICES;
    let size = &mut 0;
    let positions = take::<Vec3>(size, vertices);
    let tangents = [(); 2].map(|()| take::<Vec3>(size, vertices));
    let normals = take::<Vec3>(size, vertices);
    let texcoords = take::<[f32; 2]>(size, vertices);
    let light_texcoords = take::<[f32; 2]>(size, vertices);
    let light_colors = take::<[f32; 4]>(size, if colors { vertices } else { 0 });
    let offsets = take::<c_int>(size, if lightmap_offsets { vertices } else { 0 });
    let elements = take::<Triangle>(size, triangles);
    let short_elements = take::<[u16; 3]>(size, if has_short { triangles } else { 0 });

    /// Changes a pointer, if there is something in this part.
    fn set<T>(pointer: &mut *const T, block: *const u8, start: Option<usize>) {
        if let Some(start) = start {
            *pointer = block.wrapping_add(start).cast();
        }
    }
    // SAFETY: the caller guarantees this.
    unsafe {
        let block: *const u8 = engine::allocate(pool, *size, FILE, line!()).cast();
        let mesh = &mut (*loadmodel).mesh;
        mesh.vertex_count = vertex_count;
        mesh.triangle_count = triangle_count;
        set(&mut mesh.vertices, block, positions);
        for (pointer, start) in mesh.tangents.iter_mut().zip(tangents) {
            set(pointer, block, start);
        }
        set(&mut mesh.normals, block, normals);
        set(&mut mesh.texcoords, block, texcoords);
        set(&mut mesh.light_texcoords, block, light_texcoords);
        set(&mut mesh.colors, block, light_colors);
        set(&mut mesh.lightmap_offsets, block, offsets);
        set(&mut mesh.elements, block, elements);
        set(&mut mesh.short_elements, block, short_elements);
    }
}

/// A buffer of the graphics card, which is destroyed with this.
#[repr(transparent)]
#[derive(Debug, Default)]
struct CardBuffer(Option<NonNull<MeshBuffer>>);

/// What is in a buffer.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Contents {
    Vertices,
    Elements,
    ShortElements,
}

impl CardBuffer {
    fn new<T>(data: &[T], name: &CStr, contents: Contents) -> Self {
        // SAFETY: the data has this size, and the name is a C string.
        Self(NonNull::new(unsafe {
            create(data.as_ptr(), size_of_val(data), name.as_ptr(), contents)
        }))
    }
}

impl Drop for CardBuffer {
    fn drop(&mut self) {
        if let Some(buffer) = self.0 {
            // SAFETY: nothing else destroys it, and it isn't used again.
            unsafe { R_Mesh_DestroyMeshBuffer(buffer.as_ptr()) };
        }
    }
}

/// Copies data to the graphics card.
///
/// # Safety
///
/// The data must have `size` bytes, and `name` must be a C string.
unsafe fn create<T>(
    data: *const T,
    size: usize,
    name: *const c_char,
    contents: Contents,
) -> *mut MeshBuffer {
    let is_index = contents != Contents::Vertices;
    let is_short = contents == Contents::ShortElements;
    // SAFETY: the caller guarantees this.
    unsafe { R_Mesh_CreateMeshBuffer(data.cast(), size, name, is_index, false, false, is_short) }
}

/// `shadowmesh_t`, a mesh that only consists of places. Each of them has only one vertex.
#[repr(C)]
#[derive(Debug)]
pub struct ShadowMesh {
    pool: *mut c_void,
    vertex_count: c_int,
    max_vertices: c_int,
    vertices: PoolArray<Vec3>,
    vertex_buffer: CardBuffer,
    vertex_offset: c_int,
    triangle_count: c_int,
    max_triangles: c_int,
    elements: PoolArray<Triangle>,
    element_buffer: CardBuffer,
    element_offset: c_int,
    /// The same with 16 bits, if that is enough.
    short_elements: PoolArray<[u16; 3]>,
    short_element_buffer: CardBuffer,
    short_element_offset: c_int,
    /// For each side of a cube, the first triangle that is visible there, and how many.
    pub sides: [[c_int; 6]; 2],
    /// Only until the mesh is finished, see [`Welder`].
    heads: PoolArray<[u32; HEADS]>,
    next: PoolArray<u32>,
}

impl ShadowMesh {
    fn new(pool: Pool, c_pool: *mut c_void, max_vertices: c_int, max_triangles: c_int) -> Self {
        Self {
            pool: c_pool,
            vertex_count: 0,
            max_vertices,
            vertices: PoolArray::new(pool, length(max_vertices)),
            vertex_buffer: CardBuffer::default(),
            vertex_offset: 0,
            triangle_count: 0,
            max_triangles,
            elements: PoolArray::new(pool, length(max_triangles)),
            element_buffer: CardBuffer::default(),
            element_offset: 0,
            short_elements: PoolArray::new(pool, 0),
            short_element_buffer: CardBuffer::default(),
            short_element_offset: 0,
            sides: [[0; 6]; 2],
            heads: PoolArray::new(pool, 1),
            next: PoolArray::new(pool, length(max_vertices)),
        }
    }

    /// Adds triangles. Returns whether there was room for all.
    fn add(&mut self, vertices: impl Fn(c_int) -> Vec3, triangles: &[Triangle]) -> bool {
        let max_vertices = length(self.max_vertices);
        // SAFETY: the arrays have these lengths while the mesh isn't finished. Afterwards, there is
        // no table anymore.
        let (heads, next, positions, elements) = unsafe {
            (
                self.heads.get_mut(1),
                self.next.get_mut(max_vertices),
                self.vertices.get_mut(max_vertices),
                self.elements.get_mut(length(self.max_triangles)),
            )
        };
        let Some(heads) = heads.first_mut() else {
            return triangles.is_empty();
        };
        let mut welder = Welder {
            heads,
            next,
            positions,
            count: length(self.vertex_count),
        };
        let mut places = elements.iter_mut().skip(length(self.triangle_count));
        let is_complete = triangles.iter().all(|triangle| {
            let Some(place) = places.next() else {
                return false;
            };
            for (place, &vertex) in place.iter_mut().zip(triangle) {
                let Some(vertex) = welder.vertex(vertices(vertex)) else {
                    return false;
                };
                *place = vertex;
            }
            self.triangle_count += 1;
            true
        });
        self.vertex_count = welder.count as c_int;
        is_complete
    }

    /// The sides only have triangles that were added.
    fn limit_sides(&mut self) {
        let [starts, counts] = &mut self.sides;
        for (start, count) in starts.iter_mut().zip(counts) {
            *start = (*start).clamp(0, self.triangle_count);
            *count = (*count).clamp(0, self.triangle_count - *start);
        }
    }

    /// Frees what isn't needed anymore when all triangles are there.
    fn finish(&mut self, pool: Pool, create_buffers: bool) {
        self.heads = PoolArray::new(pool, 0);
        self.next = PoolArray::new(pool, 0);
        let (vertex_count, count) = (length(self.vertex_count), length(self.triangle_count));
        // SAFETY: the arrays were at least as long, and have these lengths afterwards.
        let (vertices, elements) = unsafe {
            if self.max_vertices > self.vertex_count {
                self.vertices.truncate(pool, vertex_count);
                self.max_vertices = self.vertex_count;
            }
            if self.max_triangles > self.triangle_count {
                self.elements.truncate(pool, count);
                self.max_triangles = self.triangle_count;
            }
            (self.vertices.get(vertex_count), self.elements.get(count))
        };
        let has_short = self.vertex_count <= SHORT_VERTICES;
        if has_short {
            self.short_elements = PoolArray::new(pool, count);
            // SAFETY: it has this length.
            let short = unsafe { self.short_elements.get_mut(count) };
            for (short, triangle) in short.iter_mut().zip(elements) {
                *short = triangle.map(|vertex| vertex as u16);
            }
        }
        if !create_buffers {
            return;
        }
        let name = c"shadowmesh";
        if has_short {
            // SAFETY: as above.
            let short = unsafe { self.short_elements.get(count) };
            self.short_element_buffer = CardBuffer::new(short, name, Contents::ShortElements);
        } else {
            self.element_buffer = CardBuffer::new(elements, name, Contents::Elements);
        }
        self.vertex_buffer = CardBuffer::new(vertices, name, Contents::Vertices);
    }
}

/// Starts a mesh with room for so many vertices and triangles. `Mod_ShadowMesh_Free` frees it.
///
/// # Safety
///
/// `pool` must be a memory pool that exists as long as the mesh is used.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_ShadowMesh_Begin(
    pool: *mut c_void,
    max_vertices: c_int,
    max_triangles: c_int,
) -> *mut ShadowMesh {
    keep_alive();
    // SAFETY: the caller guarantees this.
    let owner = unsafe { Pool::new(pool, FILE) };
    let mesh = ShadowMesh::new(owner, pool, max_vertices, max_triangles);
    PoolBox::new(owner, mesh).into_raw().as_ptr()
}

/// Adds triangles. If there isn't enough room, prints a message and leaves out the rest.
///
/// # Safety
///
/// `mesh` must come from [`Mod_ShadowMesh_Begin`], `elements` must have `count` triangles, and all of
/// their vertices must exist.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_ShadowMesh_AddMesh(
    mesh: *mut ShadowMesh,
    vertices: *const Vec3,
    count: c_int,
    elements: *const Triangle,
) {
    // SAFETY: the caller guarantees this.
    let is_complete = unsafe {
        let vertex = |number: c_int| vertices.offset(number as isize).read();
        (*mesh).add(vertex, slice(elements, length(count)))
    };
    if !is_complete {
        let text = c"^3Mod_ShadowMesh_AddMesh: insufficient memory allocated!\n";
        // SAFETY: a C string.
        unsafe { Con_Print(text.as_ptr()) };
        return;
    }
    keep_alive();
}

/// Ends the preparation of a mesh, and returns it. If `create_buffers` is true, it can be drawn.
///
/// # Safety
///
/// As for [`Mod_ShadowMesh_AddMesh`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_ShadowMesh_Finish(
    mesh: *mut ShadowMesh,
    create_buffers: bool,
) -> *mut ShadowMesh {
    // SAFETY: the caller guarantees this, and that the pool still exists.
    unsafe {
        let mesh = &mut *mesh;
        mesh.limit_sides();
        if mesh.vertex_count >= 3 && mesh.triangle_count >= 1 {
            mesh.finish(Pool::new(mesh.pool, FILE), create_buffers);
        }
    }
    keep_alive();
    mesh
}

/// Frees a mesh and its buffers.
///
/// # Safety
///
/// As for [`Mod_ShadowMesh_AddMesh`], and nothing may use it afterwards.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_ShadowMesh_Free(mesh: *mut ShadowMesh) {
    if let Some(mesh) = NonNull::new(mesh) {
        // SAFETY: the caller guarantees this.
        drop(unsafe { PoolBox::from_raw(mesh) });
    }
}

/// Makes a mesh of all solid surfaces of a model for the physics engine, or of the surface that is
/// made for this.
///
/// # Safety
///
/// The model must be loaded.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_CreateCollisionMesh(model: *mut Model) {
    // SAFETY: the caller guarantees this. All surfaces have a material.
    unsafe {
        let mut pool = (*model).pool;
        if let Some(parent) = (*model).brush.parent.as_ref().filter(|_| pool.is_null()) {
            pool = parent.pool;
        }
        let [start, end] = (*model).submodel_surfaces.map(length);
        let surfaces = slice((*model).surfaces, end).get(start..).unwrap_or(&[]);
        let is_made_for_this = |surface: &&Surface| {
            let name = (*surface.texture).name.split(|&byte| byte == 0).next();
            matches!(name, Some(b"collision" | b"collisionconvex"))
        };
        let is_solid = |surface: &&Surface| (*surface.texture).contents & SOLID != 0;
        let single = surfaces.iter().find(is_made_for_this);
        let used = || {
            let all = surfaces
                .iter()
                .filter(move |x| single.is_none() && is_solid(x));
            single.into_iter().chain(all)
        };
        let count = used().fold(0_i32, |sum, x| sum.wrapping_add(x.triangle_count));
        let mesh = Mod_ShadowMesh_Begin(pool, count.wrapping_mul(3), count);
        for surface in used() {
            let first = (*model)
                .mesh
                .elements
                .offset(surface.first_triangle as isize);
            Mod_ShadowMesh_AddMesh(mesh, (*model).mesh.vertices, surface.triangle_count, first);
        }
        (*model).brush.collision_mesh = Mod_ShadowMesh_Finish(mesh, false).cast();
    }
}

/// Finds out whether a model has sky or water.
///
/// # Safety
///
/// The model must be valid. Surfaces without a material are allowed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_SetDrawSkyAndWater(model: *mut Model) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let model = &mut *model;
        let [start, end] = model.submodel_surfaces.map(length);
        let surfaces = slice(model.surfaces, end).get(start..).unwrap_or(&[]);
        let flags = surfaces
            .iter()
            .filter_map(|surface| surface.texture.as_ref())
            .fold(0, |flags, texture| flags | texture.base_material);
        model.draw_background = [
            (flags & SKY != 0).then_some(R_Mod_DrawSky as Draw),
            (flags & WATER != 0).then_some(R_Mod_DrawAddWaterPlanes as Draw),
        ];
    }
}

/// Finds the order in which the surfaces of each part of a map are drawn, so that the material
/// changes seldom.
///
/// # Safety
///
/// The model must be valid, and belong to the one that is loaded.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_MakeSortedSurfaces(model: *mut Model) {
    // SAFETY: this needs nothing.
    if unsafe { Bridge_IsDedicated() } {
        return;
    }
    // SAFETY: the caller guarantees this.
    unsafe {
        // Before there is a reference, because it can be the same model.
        let pool = (*loadmodel).pool;
        let model = &mut *model;
        let count = length(model.surface_count);
        if model.sorted_surfaces.is_null() && count > 0 {
            let size = count * size_of::<c_int>();
            let sorted = engine::allocate(pool, size, FILE, line!());
            model.sorted_surfaces = sorted.cast();
        }
        let surfaces = slice(model.surfaces, count);
        let sorted = slice_mut(model.sorted_surfaces.cast_mut(), count);
        for (place, index) in sorted.iter_mut().zip(0..) {
            *place = index;
        }
        let key = |&index: &c_int| {
            let surface = &surfaces[length(index)];
            let light = surface.light_textures[0].addr();
            (surface.effect.addr(), surface.texture.addr(), light, index)
        };
        for &submodel in slice(model.brush.submodels, length(model.brush.submodel_count)) {
            let [start, end] = (*submodel).submodel_surfaces.map(length);
            if let Some(part) = sorted.get_mut(start..end) {
                part.sort_unstable_by_key(key);
            }
        }
    }
}

/// Copies the vertices and triangles of the loaded model to the graphics card, if they aren't there.
///
/// # Safety
///
/// A model must be loaded now.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_BuildVBOs() {
    // SAFETY: this needs nothing.
    if unsafe { Bridge_IsDedicated() } {
        return;
    }
    // SAFETY: the caller guarantees this. All arrays have as many values as the mesh says.
    unsafe {
        let name: *const c_char = (&raw const (*loadmodel).name).cast();
        let mesh = &mut (*loadmodel).mesh;
        if mesh.vertex_count == 0 {
            return;
        }
        let count = length(mesh.triangle_count);
        if gl_paranoid.integer != 0 && !mesh.short_elements.is_null() && !mesh.elements.is_null() {
            compare_elements(
                slice_mut(mesh.short_elements.cast_mut(), count).as_flattened_mut(),
                slice(mesh.elements, count).as_flattened(),
            );
        }
        let short = mesh.short_elements;
        if !short.is_null() && mesh.short_element_buffer.buffer.is_null() {
            let size = count * size_of::<[u16; 3]>();
            mesh.short_element_buffer.buffer =
                create(short, size, name, Contents::ShortElements).cast();
        }
        if short.is_null() && !mesh.elements.is_null() && mesh.element_buffer.buffer.is_null() {
            let size = count * size_of::<Triangle>();
            mesh.element_buffer.buffer =
                create(mesh.elements, size, name, Contents::Elements).cast();
        }
        if mesh.buffers[0].buffer.is_null() {
            upload_vertices(mesh, name);
        }
    }
}

/// Prints a message for each number with 16 bits that isn't the same as the one with 32, and
/// corrects it.
fn compare_elements(short: &mut [u16], long: &[c_int]) {
    for ((place, short), &long) in (0..).zip(short).zip(long) {
        if c_int::from(*short) != long {
            // SAFETY: the format needs three numbers.
            unsafe {
                Con_Printf(
                    c"^3Mod_BuildVBOs: element %u is incorrect (%u should be %u)\n".as_ptr(),
                    place as c_int,
                    c_int::from(*short),
                    long,
                );
            }
            *short = long as u16;
        }
    }
}

/// Copies all that the vertices of a mesh have to one buffer, one array after the other.
///
/// # Safety
///
/// The arrays must have as many values as the mesh says, and `name` must be a C string.
unsafe fn upload_vertices(mesh: &mut Mesh, name: *const c_char) {
    let count = length(mesh.vertex_count);
    /// An array as bytes. Empty if there is none.
    ///
    /// # Safety
    ///
    /// It must have this many values, which are only numbers.
    unsafe fn bytes<'a, T>(array: *const T, count: usize) -> Option<&'a [u8]> {
        // SAFETY: the caller guarantees this.
        (!array.is_null()).then(|| unsafe { slice(array.cast(), count * size_of::<T>()) })
    }
    // SAFETY: the caller guarantees this.
    let arrays = unsafe {
        [
            bytes(mesh.vertices, count),
            bytes(mesh.tangents[0], count),
            bytes(mesh.tangents[1], count),
            bytes(mesh.normals, count),
            bytes(mesh.texcoords, count),
            bytes(mesh.light_texcoords, count),
            bytes(mesh.colors, count),
            bytes(mesh.skeletal[0], count),
            bytes(mesh.skeletal[1], count),
        ]
    };
    let size = arrays.iter().flatten().map(|array| array.len()).sum();
    let mut data = Vec::with_capacity(size);
    let offsets = arrays.map(|array| {
        let offset = data.len() as c_int;
        data.extend_from_slice(array.unwrap_or(&[]));
        offset
    });
    // SAFETY: the data has this size, and the caller guarantees the name.
    let buffer: *const c_void =
        unsafe { create(data.as_ptr(), size, name, Contents::Vertices) }.cast();
    let mut parts = arrays.into_iter().zip(offsets).map(|(array, offset)| {
        let buffer = array.map_or(ptr::null(), |_| buffer);
        Buffer { buffer, offset }
    });
    for (place, part) in mesh.buffers.iter_mut().zip(&mut parts) {
        *place = part;
    }
    // The first one is the one of all, even if there were no places.
    mesh.buffers[0].buffer = buffer;
    if let Some(last) = parts.next() {
        (mesh.last_buffer, mesh.last_offset) = (last.buffer, last.offset);
    }
}
