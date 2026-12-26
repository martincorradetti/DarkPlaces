//! The functions for the triangles of models in `model_shared.c` against their Rust replacement:
//! the same directions, meshes, orders, messages and buffers.

use std::ffi::{c_char, c_int, c_void};
use std::ptr;
use std::sync::{Mutex, MutexGuard, PoisonError};

use dp_ffi::model::{Model, Surface, Texture};
use dp_ffi::model_shared_geometry::*;
use dp_oracle::gl_rmain_framedata::oracle_quiet_buffers;
use dp_oracle::model_shared_mesh::{oracle_free_mesh, oracle_new_mesh, oracle_print_mesh_buffers};
use dp_oracle::prvm_edict_loader::{oracle_loader_pool, oracle_program_memory};
use dp_oracle::{Rng, console, model_shared_geometry::*};

type Triangle = [c_int; 3];
type Vec3 = [f32; 3];

/// All threads use the same settings and the same loaded model.
fn lock() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What was printed since the last call.
fn printed() -> String {
    String::from_utf8(console()).unwrap()
}

/// Mostly a small number, so that many vertices are the same and many triangles have no area.
fn number(rng: &mut Rng) -> f32 {
    match rng.below(200) {
        0 => f32::NAN,
        1 => f32::INFINITY,
        2 => (rng.signed() * 1e25) as f32,
        3 => -0.0,
        4..60 => rng.signed() as f32 * 1000.0,
        _ => rng.below(5) as f32 - 2.0,
    }
}

fn vertices<const N: usize>(rng: &mut Rng, count: usize) -> Vec<[f32; N]> {
    let vertex = |_| [0; N].map(|_| number(rng));
    (0..count).map(vertex).collect()
}

fn triangles(rng: &mut Rng, count: usize, first: usize, vertex_count: usize) -> Vec<Triangle> {
    let triangle = |_| [0; 3].map(|_| (first + rng.below(vertex_count)) as c_int);
    (0..count).map(triangle).collect()
}

/// The bits of numbers. All that aren't numbers are the same.
fn bits(numbers: &[f32]) -> Vec<u32> {
    let bits = |x: &f32| if x.is_nan() { u32::MAX } else { x.to_bits() };
    numbers.iter().map(bits).collect()
}

#[test]
fn directions_match() {
    let mut rng = Rng(1);
    for round in 0..3000 {
        let first = rng.below(4);
        let vertex_count = 1 + rng.below(40);
        let all = first + vertex_count + 2;
        let places = vertices::<3>(&mut rng, all);
        let texcoords = vertices::<2>(&mut rng, all);
        let count = rng.below(80);
        let elements = triangles(&mut rng, count, first, vertex_count);
        let by_area = rng.below(2) == 0;
        let old = vertices::<3>(&mut rng, all);
        let mut normals = [old.clone(), old.clone()];
        let mut tangents = [old.clone(), old.clone()];
        let mut bitangents = [old.clone(), old.clone()];
        let [n, vertex_count, count] = [first, vertex_count, count].map(|x| x as c_int);
        // SAFETY: all lists have as many vertices and triangles as this says, and these exist.
        unsafe {
            let build = [
                c_Mod_BuildNormals
                    as unsafe extern "C" fn(_, _, _, *const Vec3, *const Triangle, *mut Vec3, _),
                Mod_BuildNormals,
            ];
            for (build, normals) in build.into_iter().zip(&mut normals) {
                let out = normals.as_mut_ptr();
                let [places, elements] = [places.as_ptr(), elements.as_ptr().cast()];
                build(
                    n,
                    vertex_count,
                    count,
                    places,
                    elements.cast(),
                    out,
                    by_area,
                );
            }
            let normals = &normals[0];
            c_Mod_BuildTextureVectorsFromNormals(
                n,
                vertex_count,
                count,
                places.as_ptr(),
                texcoords.as_ptr(),
                normals.as_ptr(),
                elements.as_ptr(),
                tangents[0].as_mut_ptr(),
                bitangents[0].as_mut_ptr(),
                by_area,
            );
            Mod_BuildTextureVectorsFromNormals(
                n,
                vertex_count,
                count,
                places.as_ptr(),
                texcoords.as_ptr(),
                normals.as_ptr(),
                elements.as_ptr(),
                tangents[1].as_mut_ptr(),
                bitangents[1].as_mut_ptr(),
                by_area,
            );
        }
        for [c, rust] in [&normals, &tangents, &bitangents] {
            assert_eq!(
                bits(c.as_flattened()),
                bits(rust.as_flattened()),
                "round {round}"
            );
        }
    }
}

#[test]
fn snapped_vertices_match() {
    let mut rng = Rng(2);
    for _ in 0..2000 {
        let size = 1 + rng.below(4);
        let count = rng.below(30);
        let step = [1.0, 0.125, 1.0 / 3.0, 0.0, -2.0, 1.0 / 1024.0][rng.below(6)];
        let mut c: Vec<f32> = (0..size * count + 3).map(|_| number(&mut rng)).collect();
        let mut rust = c.clone();
        // SAFETY: there are more than these numbers.
        unsafe {
            c_Mod_SnapVertices(size as c_int, count as c_int, c.as_mut_ptr(), step);
            Mod_SnapVertices(size as c_int, count as c_int, rust.as_mut_ptr(), step);
        }
        assert_eq!(bits(&c), bits(&rust));
    }
}

#[test]
fn triangles_without_area_match() {
    let mut rng = Rng(3);
    let mut removed = 0;
    for round in 0..2000 {
        let vertex_count = 1 + rng.below(20);
        let mut places = vertices::<3>(&mut rng, vertex_count);
        if round % 3 == 0 {
            // Then many areas are near the smallest one that counts.
            for place in places.as_flattened_mut() {
                *place *= 0.15;
            }
        }
        let count = rng.below(50);
        let elements = triangles(&mut rng, count, 0, vertex_count);
        let run = |remove: unsafe extern "C" fn(_, *const Triangle, *mut Triangle, _) -> c_int| {
            let mut list = elements.clone();
            let mut out = vec![[-1; 3]; count];
            // SAFETY: both lists have this many triangles, and the vertices exist.
            let kept = unsafe {
                if round % 2 == 0 {
                    // Most callers change the list.
                    let list = list.as_mut_ptr();
                    remove(count as c_int, list, list, places.as_ptr())
                } else {
                    let list = list.as_ptr();
                    remove(count as c_int, list, out.as_mut_ptr(), places.as_ptr())
                }
            };
            (kept, list, out)
        };
        let c = run(c_Mod_RemoveDegenerateTriangles);
        removed += count - c.0 as usize;
        assert_eq!(c, run(Mod_RemoveDegenerateTriangles), "round {round}");
    }
    assert!(removed > 1000);
}

type Validate = unsafe extern "C" fn(
    *mut Triangle,
    *mut [u16; 3],
    c_int,
    c_int,
    c_int,
    *const c_char,
    c_int,
) -> bool;

#[test]
fn validated_elements_match() {
    let mut rng = Rng(4);
    let mut messages = 0;
    for round in 0..3000 {
        let first = rng.below(3) * 10;
        let vertex_count = 1 + rng.below(30);
        let count = rng.below(20);
        let mut long = triangles(&mut rng, count, first, vertex_count);
        let mut short: Vec<_> = long.iter().map(|x| x.map(|x| x as u16)).collect();
        for _ in 0..rng.below(4) {
            if count > 0 {
                let (place, corner) = (rng.below(count), rng.below(3));
                let wrong = match rng.below(4) {
                    0 => -1,
                    1 => (first + vertex_count) as c_int,
                    2 => 70_000 + rng.below(40) as c_int,
                    _ => rng.below(60) as c_int,
                };
                match rng.below(3) {
                    0 => long[place][corner] = wrong,
                    1 => short[place][corner] = wrong as u16,
                    _ => {
                        long[place][corner] = wrong;
                        short[place][corner] = wrong as u16;
                    }
                }
            }
        }
        let has = [rng.below(4) != 0, rng.below(4) != 0];
        // Both use the same memory, because the message has the addresses.
        let start = (long.clone(), short.clone());
        let mut run = |validate: Validate| {
            long.copy_from_slice(&start.0);
            short.copy_from_slice(&start.1);
            let list = if has[0] {
                long.as_mut_ptr()
            } else {
                ptr::null_mut()
            };
            let short_list = if has[1] {
                short.as_mut_ptr()
            } else {
                ptr::null_mut()
            };
            let (first, vertex_count) = (first as c_int, vertex_count as c_int);
            let file = c"file.c".as_ptr();
            // SAFETY: both lists have this many triangles or are null.
            let valid = unsafe {
                validate(
                    list,
                    short_list,
                    count as c_int,
                    first,
                    vertex_count,
                    file,
                    7,
                )
            };
            (valid, long.clone(), short.clone(), printed())
        };
        let c = run(c_Mod_ValidateElements);
        messages += usize::from(!c.0);
        assert_eq!(c, run(Mod_ValidateElements), "round {round}");
    }
    assert!(messages > 1000);
}

#[test]
fn memory_of_meshes_matches() {
    let _guard = lock();
    let mut rng = Rng(5);
    for round in 0..500 {
        let vertex_count = [0, rng.below(100), 65_536, 65_537][rng.below(4)] as c_int;
        let triangle_count = [0, rng.below(100)][rng.below(2)] as c_int;
        let [offsets, colors] = [0; 2].map(|_| rng.below(2) == 0);
        let run = |allocate: unsafe extern "C" fn(*mut c_void, c_int, c_int, bool, bool)| {
            // SAFETY: the model exists until it's freed, and its memory is freed when it's printed.
            unsafe {
                let model = oracle_new_mesh();
                oracle_load_geometry(model, false, false);
                let blocks = oracle_allocations();
                allocate(oracle_pool(), vertex_count, triangle_count, offsets, colors);
                let used = vertex_count + triangle_count > 0;
                assert_eq!(oracle_allocations() - blocks, c_int::from(used));
                oracle_print_mesh_places(&raw const (*model).mesh);
                assert_eq!(oracle_allocations(), blocks);
                (*model).mesh = std::mem::zeroed();
                oracle_free_mesh(model);
            }
            printed()
        };
        let c = run(c_Mod_AllocSurfMesh);
        assert_eq!(c, run(Mod_AllocSurfMesh), "round {round}");
    }
}

/// The functions for shadow meshes.
struct ShadowMeshes {
    begin: unsafe extern "C" fn(*mut c_void, c_int, c_int) -> *mut ShadowMesh,
    add: unsafe extern "C" fn(*mut ShadowMesh, *const Vec3, c_int, *const Triangle),
    finish: unsafe extern "C" fn(*mut ShadowMesh, bool) -> *mut ShadowMesh,
    free: unsafe extern "C" fn(*mut ShadowMesh),
}

const C: ShadowMeshes = ShadowMeshes {
    begin: c_Mod_ShadowMesh_Begin,
    add: c_Mod_ShadowMesh_AddMesh,
    finish: c_Mod_ShadowMesh_Finish,
    free: c_Mod_ShadowMesh_Free,
};
const RUST: ShadowMeshes = ShadowMeshes {
    begin: Mod_ShadowMesh_Begin,
    add: Mod_ShadowMesh_AddMesh,
    finish: Mod_ShadowMesh_Finish,
    free: Mod_ShadowMesh_Free,
};

/// Makes a mesh of some lists of triangles, and prints it each time.
fn shadow_mesh(
    version: &ShadowMeshes,
    places: &[Vec3],
    lists: &[Vec<Triangle>],
    max_triangles: usize,
    buffers: bool,
) -> String {
    // SAFETY: there is room for three vertices for each triangle, and the vertices exist.
    unsafe {
        oracle_load_geometry(ptr::null_mut(), false, false);
        let blocks = oracle_allocations();
        let max_triangles = max_triangles as c_int;
        let mut mesh = (version.begin)(oracle_pool(), 3 * max_triangles, max_triangles);
        for list in lists {
            (version.add)(mesh, places.as_ptr(), list.len() as c_int, list.as_ptr());
        }
        oracle_print_shadow_mesh(mesh);
        mesh = (version.finish)(mesh, buffers);
        oracle_print_shadow_mesh(mesh);
        (version.free)(mesh);
        assert_eq!(oracle_allocations(), blocks);
    }
    // The order in which the buffers are freed doesn't matter.
    let text = printed();
    let mut lines: Vec<_> = text.lines().collect();
    let start = lines.iter().position(|line| line.starts_with("free "));
    lines[start.unwrap_or(0)..].sort_by_key(|line| line.starts_with("free ").then_some(*line));
    lines.join("\n")
}

#[test]
fn shadow_meshes_match() {
    let _guard = lock();
    // SAFETY: this has the lock.
    unsafe { oracle_quiet_buffers(false) };
    let mut rng = Rng(6);
    let mut all = String::new();
    for round in 0..1500 {
        let vertex_count = 1 + rng.below(60);
        let mut places = vertices::<3>(&mut rng, vertex_count);
        for place in places.as_flattened_mut() {
            // C calculates a number for the table, which has to fit.
            if place.abs() > 1e4 || (place.is_nan() && round % 2 == 0) {
                *place = 5.0;
            }
        }
        let lists: Vec<_> = (0..rng.below(4))
            .map(|_| {
                let count = rng.below(40);
                triangles(&mut rng, count, 0, vertex_count)
            })
            .collect();
        let total: usize = lists.iter().map(Vec::len).sum();
        let max_triangles = 1 + match rng.below(3) {
            0 => rng.below(total + 1),
            1 => total,
            _ => total + rng.below(50),
        };
        let buffers = rng.below(2) == 0;
        let c = shadow_mesh(&C, &places, &lists, max_triangles, buffers);
        let rust = shadow_mesh(&RUST, &places, &lists, max_triangles, buffers);
        assert_eq!(c, rust, "round {round}");
        all += &c;
    }
    for text in [
        "insufficient memory",
        "0 of ",
        "new buffer shadowmesh",
        "free a buffer",
    ] {
        assert!(all.contains(text), "{text}");
    }
}

/// With so many vertices, there are no numbers with 16 bits.
#[test]
fn large_shadow_meshes_match() {
    let _guard = lock();
    // SAFETY: this has the lock.
    unsafe { oracle_quiet_buffers(false) };
    for vertex_count in [65_535, 65_536, 65_537, 65_538] {
        let places: Vec<_> = (0..vertex_count)
            .map(|i| [(i % 256) as f32, (i / 256) as f32, 1.0])
            .collect();
        let fan = (0..vertex_count - 2).map(|i| [i, i + 1, i + 2]);
        let lists = [fan.collect::<Vec<Triangle>>()];
        let run = |version| shadow_mesh(version, &places, &lists, vertex_count as usize, true);
        let c = run(&C);
        assert_eq!(c, run(&RUST));
        assert!(c.contains(if vertex_count > 65_536 {
            "bytes, 1 1 0 0 0\n"
        } else {
            "bytes, 1 1 0 0 1\n"
        }));
    }
}

/// A map with some parts, which all have some surfaces.
struct Map {
    model: *mut Model,
    parts: Vec<*const Model>,
    _surfaces: Vec<Surface>,
    _textures: Vec<Texture>,
    _elements: Vec<Triangle>,
    _short_elements: Vec<[u16; 3]>,
    _vertices: Vec<[f32; 4]>,
}

impl Map {
    fn new(seed: u64) -> Self {
        let rng = &mut Rng(seed);
        // SAFETY: null pointers and zeros are allowed everywhere in these.
        unsafe {
            let model = oracle_new_mesh();
            let vertex_count = 3 + rng.below(100);
            let vertices: Vec<[f32; 4]> = (0..vertex_count)
                .map(|_| [0; 4].map(|_| rng.below(6) as f32))
                .collect();
            let mut textures = Vec::new();
            for _ in 0..1 + rng.below(6) {
                let mut texture: Texture = std::mem::zeroed();
                let name: &[u8] = match rng.below(40) {
                    0 => b"collision",
                    1 => b"collisionconvex",
                    2 => b"collision2",
                    _ => b"wall",
                };
                texture.name[..name.len()].copy_from_slice(name);
                texture.contents = [1, 0, 2, 3][rng.below(4)];
                texture.base_material = match rng.below(3) {
                    0 => 1 << rng.below(31),
                    _ => 0,
                };
                textures.push(texture);
            }
            let mut elements = Vec::new();
            let mut surfaces = Vec::new();
            for _ in 0..rng.below(50) {
                let mut surface: Surface = std::mem::zeroed();
                let count = rng.below(8);
                surface.first_triangle = elements.len() as c_int;
                surface.triangle_count = count as c_int;
                surface.texture = &textures[rng.below(textures.len())];
                // These are only compared.
                surface.light_textures[0] = ptr::without_provenance(rng.below(3) * 16);
                surface.effect = ptr::without_provenance((rng.below(8) / 6) * 16);
                elements.extend(triangles(rng, count, 0, vertex_count));
                surfaces.push(surface);
            }
            let mut short_elements: Vec<_> = elements.iter().map(|x| x.map(|x| x as u16)).collect();
            if rng.below(3) == 0 && !elements.is_empty() {
                let place = rng.below(elements.len());
                short_elements[place][rng.below(3)] ^= 5;
            }

            (*model).surfaces = surfaces.as_ptr();
            (*model).surface_count = surfaces.len() as c_int;
            let mut parts = Vec::new();
            let mut start = 0;
            for _ in 0..rng.below(5) {
                let part = oracle_new_mesh();
                let count = rng.below(surfaces.len() - start + 1);
                (*part).submodel_surfaces = [start as c_int, (start + count) as c_int];
                start += count;
                parts.push(part.cast_const());
            }
            (*model).submodel_surfaces = [0, start as c_int];
            (*model).brush.submodel_count = parts.len() as c_int;
            (*model).brush.submodels = parts.as_ptr();

            // The numbers don't matter, so all lists are the same.
            let list = vertices.as_ptr();
            let mut some = || rng.below(3) != 0;
            let mesh = &mut (*model).mesh;
            mesh.vertex_count = vertex_count as c_int;
            mesh.triangle_count = elements.len() as c_int;
            mesh.elements = elements.as_ptr();
            if some() {
                mesh.short_elements = short_elements.as_ptr();
            }
            mesh.vertices = list.cast();
            for tangents in &mut mesh.tangents {
                *tangents = if some() { list.cast() } else { ptr::null() };
            }
            mesh.normals = if some() { list.cast() } else { ptr::null() };
            mesh.texcoords = if some() { list.cast() } else { ptr::null() };
            mesh.light_texcoords = if some() { list.cast() } else { ptr::null() };
            mesh.colors = if some() { list } else { ptr::null() };
            for bones in &mut mesh.skeletal {
                *bones = if some() { list.cast() } else { ptr::null() };
            }
            Self {
                model,
                parts,
                _surfaces: surfaces,
                _textures: textures,
                _elements: elements,
                _short_elements: short_elements,
                _vertices: vertices,
            }
        }
    }

    fn free(self) {
        // SAFETY: the lists belong to this, and nothing uses the model afterwards.
        unsafe {
            (*self.model).mesh = std::mem::zeroed();
            (*self.model).surfaces = ptr::null();
            oracle_free_mesh(self.model);
            for part in self.parts {
                oracle_free_mesh(part.cast_mut());
            }
        }
    }
}

#[test]
fn collision_meshes_match() {
    let _guard = lock();
    let mut meshes = [0; 2];
    for seed in 0..800 {
        let map = Map::new(seed);
        // SAFETY: the map is complete.
        unsafe {
            oracle_load_geometry(map.model, false, false);
            if seed % 3 == 0 && !map.parts.is_empty() {
                // Parts of a map use the memory pool of the map.
                let part = map.parts[0].cast_mut();
                (*part).pool = ptr::null_mut();
                (*part).brush.parent = map.model;
                (*part).surfaces = (*map.model).surfaces;
                (*part).mesh.elements = (*map.model).mesh.elements;
                (*part).mesh.vertices = (*map.model).mesh.vertices;
                let run = |create: unsafe extern "C" fn(*mut Model),
                           free: unsafe extern "C" fn(*mut ShadowMesh)| {
                    create(part);
                    let mesh = (*part).brush.collision_mesh.cast_mut().cast();
                    oracle_print_shadow_mesh(mesh);
                    free(mesh);
                    printed()
                };
                let c = run(c_Mod_CreateCollisionMesh, c_Mod_ShadowMesh_Free);
                assert!(c.contains("\npool 1, "));
                assert_eq!(c, run(Mod_CreateCollisionMesh, Mod_ShadowMesh_Free));
                (*part).surfaces = ptr::null();
                (*part).mesh = std::mem::zeroed();
                map.free();
                continue;
            }
            let run = |create: unsafe extern "C" fn(*mut Model),
                       free: unsafe extern "C" fn(*mut ShadowMesh)| {
                create(map.model);
                let mesh = (*map.model).brush.collision_mesh.cast_mut().cast();
                oracle_print_shadow_mesh(mesh);
                free(mesh);
                printed()
            };
            let c = run(c_Mod_CreateCollisionMesh, c_Mod_ShadowMesh_Free);
            let rust = run(Mod_CreateCollisionMesh, Mod_ShadowMesh_Free);
            assert_eq!(c, rust, "seed {seed}");
            meshes[usize::from(c.contains(" 0 of 0 triangles"))] += 1;
        }
        map.free();
    }
    assert!(meshes.iter().all(|&count| count > 20), "{meshes:?}");
}

#[test]
fn sky_and_water_match() {
    let _guard = lock();
    let mut found = [false; 4];
    for seed in 0..500 {
        let map = Map::new(seed);
        // SAFETY: the map is complete.
        unsafe {
            if (*map.model).surface_count > 0 && seed % 4 == 0 {
                (*(*map.model).surfaces.cast_mut()).texture = ptr::null();
            }
            let run = |set: unsafe extern "C" fn(*mut Model)| {
                set(map.model);
                (*map.model).draw_background.map(|x| x.map(|x| x as usize))
            };
            let c = run(c_Mod_SetDrawSkyAndWater);
            assert_eq!(c, run(Mod_SetDrawSkyAndWater), "seed {seed}");
            found[usize::from(c[0].is_some()) + 2 * usize::from(c[1].is_some())] = true;
        }
        map.free();
    }
    assert_eq!(found, [true; 4]);
}

#[test]
fn sorted_surfaces_match() {
    let _guard = lock();
    for seed in 0..800 {
        let map = Map::new(seed);
        // SAFETY: the map is complete.
        unsafe {
            let count = (*map.model).surface_count as usize;
            let run = |sort: unsafe extern "C" fn(*mut Model)| {
                oracle_load_geometry(map.model, false, seed % 10 == 0);
                let blocks = oracle_allocations();
                sort(map.model);
                let list = (*map.model).sorted_surfaces.cast_mut();
                assert_eq!(oracle_allocations() - blocks, c_int::from(!list.is_null()));
                if list.is_null() {
                    return Vec::new();
                }
                let sorted = std::slice::from_raw_parts_mut(list, count);
                let result = sorted.to_vec();
                // The second time, the list is there.
                sorted.fill(-1);
                sort(map.model);
                assert_eq!((*map.model).sorted_surfaces, list);
                assert_eq!(sorted, result);
                dp_oracle::wad::_Mem_Free(list.cast(), c"".as_ptr(), 0);
                (*map.model).sorted_surfaces = ptr::null();
                result
            };
            let c = run(c_Mod_MakeSortedSurfaces);
            assert_eq!(c.is_empty(), count == 0 || seed % 10 == 0);
            assert_eq!(c, run(Mod_MakeSortedSurfaces), "seed {seed}");
        }
        map.free();
    }
}

#[test]
fn buffers_match() {
    let _guard = lock();
    // SAFETY: this has the lock.
    unsafe { oracle_quiet_buffers(false) };
    let mut all = String::new();
    for seed in 0..800 {
        let map = Map::new(seed);
        // SAFETY: the map is complete, and has buffers from here only.
        unsafe {
            if seed % 20 == 0 {
                (*map.model).mesh.vertex_count = 0;
            }
            if seed % 20 == 2 {
                (*map.model).mesh.vertices = ptr::null();
            }
            let run = |build: unsafe extern "C" fn()| {
                // The lists of a mesh can be corrected, so each version has its own.
                let old = (*map.model).mesh.short_elements;
                let count = (*map.model).mesh.triangle_count as usize;
                let mut own = if old.is_null() {
                    Vec::new()
                } else {
                    std::slice::from_raw_parts(old, count).to_vec()
                };
                if !old.is_null() {
                    (*map.model).mesh.short_elements = own.as_mut_ptr();
                }
                oracle_load_geometry(map.model, seed % 2 == 0, seed % 10 == 1);
                let blocks = oracle_allocations();
                // The second time, the buffers are there.
                for _ in 0..2 {
                    build();
                    oracle_print_mesh_buffers(map.model);
                }
                assert_eq!(oracle_allocations(), blocks);
                oracle_free_mesh_buffers(map.model);
                let mesh = &mut (*map.model).mesh;
                mesh.short_elements = old;
                mesh.buffers = std::mem::zeroed();
                mesh.element_buffer = std::mem::zeroed();
                mesh.short_element_buffer = std::mem::zeroed();
                (mesh.last_buffer, mesh.last_offset) = (ptr::null(), 0);
                (own, printed())
            };
            let c = run(c_Mod_BuildVBOs);
            assert_eq!(c, run(Mod_BuildVBOs), "seed {seed}");
            all += &c.1;
        }
        map.free();
    }
    for text in ["is incorrect", "bytes, 1 1 0 0 1\n", "bytes, 1 1 0 0 0\n"] {
        assert!(all.contains(text), "{text}");
    }
}

/// How many blocks and bytes each of the two pools has.
fn pools() -> [(usize, usize); 2] {
    [0, 1].map(|pool| {
        let mut bytes = 0;
        // SAFETY: this only counts them.
        let blocks = unsafe { oracle_program_memory(pool, &mut bytes, false) };
        (blocks, bytes)
    })
}

#[test]
fn finished_shadow_meshes_have_the_same_memory() {
    let _guard = lock();
    let places = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    // SAFETY: there is more room than this needs, and the vertices exist.
    unsafe {
        oracle_load_geometry(ptr::null_mut(), false, false);
        let run = |version: &ShadowMeshes| {
            let mesh = (version.begin)(oracle_loader_pool(1), 300, 100);
            (version.add)(mesh, places.as_ptr(), 1, &[0, 1, 2]);
            (version.finish)(mesh, false);
            let used = pools();
            (version.free)(mesh);
            assert_eq!(pools(), [(0, 0); 2]);
            printed();
            used
        };
        let c = run(&C);
        assert_eq!((c[0].0, c[1].0), (0, 4));
        assert_eq!(c, run(&RUST));
    }
}

#[test]
fn memory_comes_from_the_same_pools() {
    let _guard = lock();
    let mut surfaces = 0;
    for seed in 0..100 {
        let [map, parent] = [seed, 1000].map(Map::new);
        // SAFETY: both maps are complete, and these pools exist.
        unsafe {
            (*map.model).pool = oracle_loader_pool(1);
            (*map.model).brush.parent = parent.model;
            (*parent.model).pool = oracle_loader_pool(0);
            oracle_load_geometry(parent.model, false, false);
            let run = |sort: unsafe extern "C" fn(*mut Model),
                       create: unsafe extern "C" fn(*mut Model),
                       free: unsafe extern "C" fn(*mut ShadowMesh)| {
                // The order is in the pool of the model that is loaded.
                sort(map.model);
                let list = (*map.model).sorted_surfaces.cast_mut();
                let sorted = pools();
                dp_oracle::wad::_Mem_Free(list.cast(), c"".as_ptr(), 0);
                (*map.model).sorted_surfaces = ptr::null();
                // The mesh is in the pool of the model, if it has one.
                create(map.model);
                let [other, own] = pools();
                free((*map.model).brush.collision_mesh.cast_mut().cast());
                assert_eq!(pools(), [(0, 0); 2]);
                printed();
                (sorted, other, own.0 > 0)
            };
            let c = run(
                c_Mod_MakeSortedSurfaces,
                c_Mod_CreateCollisionMesh,
                c_Mod_ShadowMesh_Free,
            );
            let count = (*map.model).surface_count as usize;
            let list = (usize::from(count > 0), count * size_of::<c_int>());
            assert_eq!(c, ([list, (0, 0)], (0, 0), true));
            let rust = run(
                Mod_MakeSortedSurfaces,
                Mod_CreateCollisionMesh,
                Mod_ShadowMesh_Free,
            );
            assert_eq!(c, rust, "seed {seed}");
            surfaces += count;
        }
        map.free();
        parent.free();
    }
    assert!(surfaces > 100);
}
