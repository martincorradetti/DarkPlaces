use std::hint::black_box;
use std::ptr;

use dp_ffi::model_shared_geometry::*;
use dp_oracle::gl_rmain_framedata::oracle_quiet_buffers;
use dp_oracle::model_shared_geometry::*;
use dp_oracle::model_shared_mesh::{oracle_free_mesh, oracle_new_mesh};

use crate::Bench;

/// The width of a hilly square, in vertices.
const WIDTH: usize = 101;

/// All functions that a large part of a map needs: 10,201 vertices and 20,000 triangles.
pub fn run(bench: &Bench) {
    let all = || (0..WIDTH * WIDTH).map(|i| [(i % WIDTH) as f32, (i / WIDTH) as f32]);
    let hill = |[x, y]: [f32; 2]| [x * 16.0, y * 16.0, (x * 0.3).sin() * (y * 0.2).cos() * 90.0];
    let places: Vec<_> = all().map(hill).collect();
    let texcoords: Vec<_> = all().map(|[x, y]| [x * 0.25, y * 0.25]).collect();
    let mut elements = Vec::new();
    for y in 0..WIDTH - 1 {
        for x in 0..WIDTH - 1 {
            let i = (y * WIDTH + x) as i32;
            let below = i + WIDTH as i32;
            elements.extend([[i, i + 1, below], [i + 1, below + 1, below]]);
        }
    }
    // Shadow meshes are made of vertices that differ in more than their places.
    let flat = elements.as_flattened();
    let single: Vec<_> = flat.iter().map(|&i| places[i as usize]).collect();
    let own: Vec<_> = (0..flat.len() as i32 / 3)
        .map(|i| [3 * i, 3 * i + 1, 3 * i + 2])
        .collect();

    let (vertex_count, count) = (places.len() as i32, elements.len() as i32);
    let (places, texcoords) = (places.as_ptr(), texcoords.as_ptr());
    let list = elements.as_ptr();
    let mut out = [(); 3].map(|()| vec![[0.0_f32; 3]; WIDTH * WIDTH]);
    let [normals, tangents, bitangents] = out.each_mut().map(Vec::as_mut_ptr);
    let mut kept = vec![[0; 3]; elements.len()];
    let kept = kept.as_mut_ptr();
    // SAFETY: all lists have as many vertices and triangles as this says.
    unsafe {
        bench.compare(
            "Mod_BuildNormals, 20000 triangles",
            &mut || c_Mod_BuildNormals(0, vertex_count, count, places, list, normals, true),
            &mut || Mod_BuildNormals(0, vertex_count, count, places, list, normals, true),
        );
        macro_rules! tangents {
            ($build:ident) => {
                &mut || {
                    $build(
                        0,
                        vertex_count,
                        count,
                        places,
                        texcoords,
                        normals,
                        list,
                        tangents,
                        bitangents,
                        true,
                    )
                }
            };
        }
        bench.compare(
            "Mod_BuildTextureVectors, 20000",
            tangents!(c_Mod_BuildTextureVectorsFromNormals),
            tangents!(Mod_BuildTextureVectorsFromNormals),
        );
        bench.compare(
            "Mod_RemoveDegenerateTriangles",
            &mut || {
                black_box(c_Mod_RemoveDegenerateTriangles(count, list, kept, places));
            },
            &mut || {
                black_box(Mod_RemoveDegenerateTriangles(count, list, kept, places));
            },
        );
        oracle_load_geometry(ptr::null_mut(), false, false);
        oracle_quiet_buffers(true);
        let pool = oracle_pool();
        macro_rules! shadow_mesh {
            ($begin:ident, $add:ident, $finish:ident, $free:ident) => {
                &mut || {
                    let mesh = $begin(pool, count * 3, count);
                    $add(mesh, single.as_ptr(), count, own.as_ptr());
                    $free($finish(mesh, true));
                    dp_oracle::console();
                }
            };
        }
        bench.compare(
            "Mod_ShadowMesh, 20000 triangles",
            shadow_mesh!(
                c_Mod_ShadowMesh_Begin,
                c_Mod_ShadowMesh_AddMesh,
                c_Mod_ShadowMesh_Finish,
                c_Mod_ShadowMesh_Free
            ),
            shadow_mesh!(
                Mod_ShadowMesh_Begin,
                Mod_ShadowMesh_AddMesh,
                Mod_ShadowMesh_Finish,
                Mod_ShadowMesh_Free
            ),
        );

        let model = oracle_new_mesh();
        let mesh = &raw mut (*model).mesh;
        (*mesh).vertex_count = vertex_count;
        (*mesh).triangle_count = count;
        (*mesh).elements = list;
        (*mesh).vertices = places;
        (*mesh).tangents = [tangents.cast_const(), bitangents];
        (*mesh).normals = normals;
        (*mesh).texcoords = texcoords;
        oracle_load_geometry(model, false, false);
        let clear = || {
            oracle_free_mesh_buffers(model);
            (*mesh).buffers = std::mem::zeroed();
            (*mesh).element_buffer = std::mem::zeroed();
        };
        bench.compare(
            "Mod_BuildVBOs, 10201 vertices",
            &mut || {
                c_Mod_BuildVBOs();
                clear();
            },
            &mut || {
                Mod_BuildVBOs();
                clear();
            },
        );
        *mesh = std::mem::zeroed();
        oracle_free_mesh(model);
    }
    dp_oracle::console();
}
