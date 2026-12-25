use std::hint::black_box;

use dp_ffi::gl_rmain_framedata::R_BufferData_NewFrame;
use dp_ffi::model_shared_mesh::*;
use dp_oracle::gl_rmain_framedata::{c_R_BufferData_NewFrame, oracle_quiet_buffers};
use dp_oracle::model_shared_mesh::*;

use crate::Bench;

/// Draws 500 letters, as the console does: each finds its material, and has four vertices and two
/// triangles.
macro_rules! draw {
    ($model:ident, $texture:ident, $surface:ident, $vertex:ident, $triangle:ident) => {
        for i in 0..500 {
            let texture = $texture($model, c"gfx/conchars".as_ptr(), 0, 0x11, 0x2000);
            let surface = $surface($model, texture, true);
            let (x, y) = ((i % 80) as f32 * 8.0, (i / 80) as f32 * 8.0);
            let corners = [(x, y), (x + 8.0, y), (x + 8.0, y + 8.0), (x, y + 8.0)];
            let [a, b, c, d] = corners.map(|(x, y)| {
                $vertex(
                    $model, surface, x, y, 10.0, 0.0, 0.0, -1.0, x, y, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0,
                )
            });
            $triangle($model, surface, a, b, c);
            $triangle($model, surface, a, c, d);
        }
        black_box($model);
    };
}

pub fn run(bench: &Bench) {
    // SAFETY: nothing else uses the models and buffers, and materials and surfaces are used at
    // once.
    unsafe {
        oracle_quiet_buffers(true);
        oracle_set_mesh(false, 1, true);
        let (c, rust) = (oracle_new_mesh(), oracle_new_mesh());
        bench.compare(
            "Mod_Mesh, 500 letters",
            &mut || {
                c_Mod_Mesh_Reset(c);
                draw!(
                    c,
                    c_Mod_Mesh_GetTexture,
                    c_Mod_Mesh_AddSurface,
                    c_Mod_Mesh_IndexForVertex,
                    c_Mod_Mesh_AddTriangle
                );
            },
            &mut || {
                Mod_Mesh_Reset(rust);
                draw!(
                    rust,
                    Mod_Mesh_GetTexture,
                    Mod_Mesh_AddSurface,
                    Mod_Mesh_IndexForVertex,
                    Mod_Mesh_AddTriangle
                );
            },
        );
        bench.compare(
            "Mod_Mesh_Finalize, 500 letters",
            &mut || {
                c_R_BufferData_NewFrame();
                c_Mod_Mesh_Finalize(c);
            },
            &mut || {
                R_BufferData_NewFrame();
                Mod_Mesh_Finalize(rust);
            },
        );
        oracle_free_mesh(c);
        oracle_free_mesh(rust);
    }
    dp_oracle::console();
}
