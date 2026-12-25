//! The functions for dynamic meshes of `model_shared.c` against their Rust replacement: the same
//! numbers of vertices, and the same mesh, materials, messages and buffers.

use std::ffi::{CString, c_char, c_int};
use std::mem::{offset_of, size_of};
use std::ptr;
use std::sync::{Mutex, MutexGuard, PoisonError};

use dp_ffi::gl_rmain_framedata::R_BufferData_NewFrame;
use dp_ffi::model::{Mesh, Model, Surface, Texture};
use dp_ffi::model_shared_mesh::*;
use dp_oracle::gl_rmain_framedata::{c_R_BufferData_NewFrame, oracle_quiet_buffers};
use dp_oracle::{Rng, console, model_shared_mesh::*};

type AddVertex = unsafe extern "C" fn(
    *mut Model,
    *mut Surface,
    f32,
    f32,
    f32,
    f32,
    f32,
    f32,
    f32,
    f32,
    f32,
    f32,
    f32,
    f32,
    f32,
    f32,
) -> c_int;

/// A version of the functions.
struct Version {
    new_frame: unsafe extern "C" fn(),
    reset: unsafe extern "C" fn(*mut Model),
    material: unsafe extern "C" fn(*mut Model, *const c_char, c_int, c_int, c_int) -> *mut Texture,
    surface: unsafe extern "C" fn(*mut Model, *mut Texture, bool) -> *mut Surface,
    vertex: AddVertex,
    triangle: unsafe extern "C" fn(*mut Model, *mut Surface, c_int, c_int, c_int),
    validate: unsafe extern "C" fn(*mut Model),
    finalize: unsafe extern "C" fn(*mut Model),
}

const C: Version = Version {
    new_frame: c_R_BufferData_NewFrame,
    reset: c_Mod_Mesh_Reset,
    material: c_Mod_Mesh_GetTexture,
    surface: c_Mod_Mesh_AddSurface,
    vertex: c_Mod_Mesh_IndexForVertex,
    triangle: c_Mod_Mesh_AddTriangle,
    validate: c_Mod_Mesh_Validate,
    finalize: c_Mod_Mesh_Finalize,
};
const RUST: Version = Version {
    new_frame: R_BufferData_NewFrame,
    reset: Mod_Mesh_Reset,
    material: Mod_Mesh_GetTexture,
    surface: Mod_Mesh_AddSurface,
    vertex: Mod_Mesh_IndexForVertex,
    triangle: Mod_Mesh_AddTriangle,
    validate: Mod_Mesh_Validate,
    finalize: Mod_Mesh_Finalize,
};

/// All threads use the same buffers and settings.
fn lock() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(PoisonError::into_inner)
}

#[test]
fn layouts_match() {
    let mesh = |offset| offset_of!(Model, mesh) + offset;
    let hints = offset_of!(Texture, hints);
    let rust = [
        size_of::<Texture>(),
        size_of::<Surface>(),
        offset_of!(Surface, included),
        offset_of!(Texture, custom_blend),
        hints,
        hints + 4,
        hints + 8,
        offset_of!(Model, submodel_surfaces),
        offset_of!(Model, sorted_surfaces),
        offset_of!(Model, max_textures),
        offset_of!(Model, max_surfaces),
        offset_of!(Model, draw_background),
        offset_of!(Model, draw_background) + size_of::<usize>(),
        mesh(0),
        offset_of!(Mesh, texcoords),
        offset_of!(Mesh, colors),
        offset_of!(Mesh, element_buffer),
        offset_of!(Mesh, short_elements),
        offset_of!(Mesh, buffers),
        offset_of!(Mesh, last_offset),
        offset_of!(Mesh, table_size),
        offset_of!(Mesh, table),
        offset_of!(Mesh, max_vertices),
        offset_of!(Mesh, max_triangles),
        SKY as usize,
        WATER as usize,
    ];
    let mut c = [0; 64];
    // SAFETY: there is room for all of them.
    let count = unsafe { oracle_mesh_layout(c.as_mut_ptr()) };
    assert_eq!(c[..count], rust);
}

/// A number that often is one of a few, so that many vertices are the same.
fn number(rng: &mut Rng) -> f32 {
    match rng.below(30) {
        0 => f32::NAN,
        1 => (rng.signed() * 1e6) as f32,
        2 => rng.signed() as f32,
        3 => -0.0,
        n => (n % 4) as f32 - 1.0,
    }
}

/// What happens in some frames, as text.
///
/// # Safety
///
/// The caller must have the lock.
unsafe fn frames(version: &Version, seed: u64) -> String {
    let rng = &mut Rng(seed);
    let mut out = String::new();
    let vertex_limit = [40, 300, 3000][rng.below(3)];
    let mut bones = vec![0_u8; 1_200_000];
    for bone in &mut bones {
        *bone = rng.below(256) as u8;
    }
    // SAFETY: the pointers to materials and surfaces are only used until the next call, and all
    // vertices are ones that this returned.
    unsafe {
        let others = oracle_mesh_textures();
        let model = oracle_new_mesh();
        let blocks = oracle_mesh_blocks();
        for _ in 0..1 + rng.below(6) {
            let is_paranoid = rng.below(2) == 0;
            oracle_set_mesh(is_paranoid, rng.below(3) as c_int - 1, rng.below(2) == 0);
            (version.new_frame)();
            (version.reset)(model);
            // Each frame has this one.
            (version.material)(model, c"first".as_ptr(), 0, 0, 0);
            let surface_limit = [3, 20, 60][rng.below(3)];
            for _ in 0..rng.below(surface_limit) {
                let texture = if rng.below(4) == 0 {
                    others.add(rng.below(4))
                } else {
                    let name = CString::new(match rng.below(12) {
                        0 => String::new(),
                        1 => "a".repeat(62 + rng.below(4)),
                        n => format!("gfx/{n}"),
                    });
                    let name = name.unwrap();
                    let draw = rng.below(7) as c_int | [0, 0x100, 0x200][rng.below(3)];
                    let flags = [rng.below(3) as c_int, 0x80 << rng.below(20)];
                    (version.material)(model, name.as_ptr(), draw, flags[0], flags[1])
                };
                let surface = (version.surface)(model, texture, rng.below(2) == 0);
                let mut vertices = Vec::new();
                for _ in 0..rng.below(vertex_limit) {
                    // Most differ in only one number.
                    let mut v = [1.0; 14];
                    v[rng.below(14)] = number(rng);
                    v[rng.below(14)] = number(rng);
                    v[rng.below(3)] = number(rng);
                    vertices.push((version.vertex)(
                        model, surface, v[0], v[1], v[2], v[3], v[4], v[5], v[6], v[7], v[8], v[9],
                        v[10], v[11], v[12], v[13],
                    ));
                }
                out += &format!("vertices {vertices:?}\n");
                if !vertices.is_empty() {
                    for _ in 0..rng.below(vertex_limit) {
                        let [a, b, c] = [0; 3].map(|_| vertices[rng.below(vertices.len())]);
                        (version.triangle)(model, surface, a, b, c);
                    }
                }
            }
            let elements = 3 * (*model).mesh.triangle_count as usize;
            if elements > 0 && rng.below(3) == 0 {
                for _ in 0..3 {
                    // Often one right before or behind those of a surface.
                    let surfaces = (*model).surface_count as usize;
                    let surface = &*(*model).surfaces.add(rng.below(surfaces));
                    let vertex = match rng.below(3) {
                        0 => rng.below(1000) as c_int - 500,
                        1 => surface.first_vertex - 1,
                        _ => surface.first_vertex + surface.vertex_count,
                    };
                    let element = match surface.triangle_count {
                        0 => rng.below(elements),
                        n => 3 * surface.first_triangle as usize + rng.below(3 * n as usize),
                    };
                    oracle_break_mesh(model, element as c_int, vertex);
                }
                // This repairs them, and so does `finalize` with the setting.
                if !is_paranoid {
                    (version.validate)(model);
                }
            }
            if rng.below(4) == 0 {
                let weights = [ptr::null_mut(), bones.as_mut_ptr()][rng.below(2)];
                oracle_set_mesh_bones(model, bones.as_mut_ptr().add(400_000), weights);
            } else {
                oracle_set_mesh_bones(model, ptr::null_mut(), ptr::null_mut());
            }
            // A scene can be drawn more than once.
            for _ in 0..1 + rng.below(2) {
                (version.finalize)(model);
            }
            oracle_print_mesh(model, others);
            oracle_print_mesh_buffers(model);
            out += &String::from_utf8(console()).unwrap();
        }
        out += &format!("{} blocks\n", oracle_mesh_blocks() - blocks);
        oracle_free_mesh(model);
    }
    out
}

/// Compares two texts and shows only where they differ.
fn assert_same(c: &str, rust: &str, seed: u64) {
    for (line, (c, rust)) in c.lines().zip(rust.lines()).enumerate() {
        assert_eq!(c, rust, "seed {seed}, line {line}");
    }
    assert_eq!(c.len(), rust.len());
}

#[test]
fn meshes_match() {
    let _guard = lock();
    let mut all = String::new();
    // SAFETY: this has the lock.
    unsafe {
        oracle_quiet_buffers(true);
        for seed in 0..150 {
            let c = frames(&C, seed);
            assert_same(&c, &frames(&RUST, seed), seed);
            all += &c;
        }
    }
    // All of this has to happen in the test.
    for text in [
        "corrupt surface",
        "sky 1",
        "water 1",
        "no sky 1, no water 1",
        "sky 1, water 1",
        "nan",
        " of 1, 1, sorted",
        ", texture 3 of 1",
        "0 of 0 vertices",
    ] {
        assert!(all.contains(text), "{text}");
    }
}

/// More materials than there is room for at first, and more vertices than 16 bits can count.
#[test]
fn large_meshes_match() {
    let _guard = lock();
    let run = |version: &Version| {
        // SAFETY: as in `frames`.
        unsafe {
            oracle_quiet_buffers(true);
            oracle_set_mesh(true, 0, true);
            let model = oracle_new_mesh();
            for _ in 0..2 {
                (version.new_frame)();
                (version.reset)(model);
                for i in 0..2500 {
                    let name = CString::new(format!("textures/{i}")).unwrap();
                    let texture = (version.material)(model, name.as_ptr(), 0, 0, 0);
                    let surface = (version.surface)(model, texture, false);
                    let corners = [0, 1, 2].map(|corner| {
                        let [x, y] = [i as f32, corner as f32];
                        (version.vertex)(
                            model, surface, x, y, -x, 0.0, 0.0, 1.0, y, x, 0.0, 0.0, 1.0, 1.0, 1.0,
                            1.0,
                        )
                    });
                    (version.triangle)(model, surface, corners[0], corners[1], corners[2]);
                }
                let surface = (version.surface)(model, oracle_mesh_textures(), false);
                for i in 0..70_000 {
                    let [x, y] = [(i % 300) as f32, (i / 300) as f32];
                    let vertex = (version.vertex)(
                        model, surface, x, y, 0.0, 0.0, 0.0, 1.0, x, y, 0.0, 0.0, 1.0, 1.0, 1.0,
                        1.0,
                    );
                    (version.triangle)(model, surface, vertex, vertex, 7500 + i / 2);
                }
                (version.finalize)(model);
                oracle_print_mesh(model, oracle_mesh_textures());
                oracle_print_mesh_buffers(model);
            }
            oracle_free_mesh(model);
        }
        String::from_utf8(console()).unwrap()
    };
    let c = run(&C);
    assert!(c.contains("2500 of 4096 textures, 2501 of "));
    assert!(c.contains("77500 of "));
    assert_same(&c, &run(&RUST), 0);
}

/// Surfaces keep their materials when there are many.
#[test]
fn surfaces_keep_their_materials() {
    let _guard = lock();
    // SAFETY: as in `frames`.
    unsafe {
        oracle_set_mesh(false, 0, true);
        let (model, others) = (oracle_new_mesh(), oracle_mesh_textures());
        Mod_Mesh_AddSurface(model, others.add(2), false);
        for i in 0..1025 {
            let name = CString::new(i.to_string()).unwrap();
            let texture = Mod_Mesh_GetTexture(model, name.as_ptr(), 0, 0, 0);
            Mod_Mesh_AddSurface(model, texture, false);
        }
        let surfaces = (*model).surfaces;
        assert_eq!((*surfaces).texture, others.add(2).cast_const());
        for i in 0..1025 {
            let texture = (*surfaces.add(i + 1)).texture;
            assert_eq!(texture, (*model).texture_list.add(i));
        }
        oracle_free_mesh(model);
    }
    console();
}

/// Numbers that are too large to say where the search starts still give the same vertices.
#[test]
fn huge_numbers_are_found_again() {
    let _guard = lock();
    // SAFETY: as in `frames`.
    unsafe {
        for version in [&C, &RUST] {
            let model = oracle_new_mesh();
            let surface = (version.surface)(model, oracle_mesh_textures(), false);
            let numbers = [
                1e30,
                -1e30,
                f32::INFINITY,
                f32::NEG_INFINITY,
                f32::MAX,
                1e30,
            ];
            let found = numbers.map(|x| {
                (version.vertex)(
                    model, surface, x, 0.0, 0.0, x, 0.0, 0.0, x, x, x, x, x, x, x, x,
                )
            });
            assert_eq!(found, [0, 1, 2, 3, 4, 0]);
            oracle_free_mesh(model);
        }
    }
}
