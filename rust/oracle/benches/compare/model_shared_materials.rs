use std::ffi::CString;
use std::ptr;

use dp_ffi::model::Texture;
use dp_ffi::model_shared_materials::*;
use dp_oracle::console;
use dp_oracle::files::with_files;
use dp_oracle::image::oracle_prepare_images;
use dp_oracle::model_shared_materials::*;
use dp_oracle::prvm_edict_loader::oracle_loader_pool;

use crate::Bench;

/// As many materials as a large game has.
const COUNT: usize = 2000;

/// Reading a large file with materials, and using those in it.
pub fn run(bench: &Bench) {
    let material = |i| {
        format!(
            "textures/base/wall_{i}\n{{\n\tqer_editorimage textures/base/wall_{i}.tga\n\t\
             surfaceparm nomarks\n\tcull none\n\tdpglossintensitymod 1.5\n\t{{\n\t\t\
             map textures/base/wall_{i}.tga\n\t\trgbgen identity\n\t\ttcmod scroll 0.1 {i}\n\t}}\n\t\
             {{\n\t\tmap $lightmap\n\t\tblendfunc GL_DST_COLOR GL_ZERO\n\t\ttcgen lightmap\n\t}}\n}}\n"
        )
    };
    let text: String = (0..COUNT).map(material).collect();
    let files = [(c"scripts/base.shader", Some(text.as_bytes()))];
    let names: Vec<_> = (0..COUNT)
        .map(|i| CString::new(format!("textures/base/wall_{i}")).unwrap())
        .collect();
    // SAFETY: only this thread uses the materials, and a texture is valid when it's only zeros.
    unsafe {
        oracle_prepare_images(0, 0, 0, c"scripts/base.shader\n".as_ptr());
        oracle_set_materials(ptr::null_mut(), 0, 1.0, 0, 0, 0, false);
        let texture =
            Box::into_raw(Box::new(std::mem::MaybeUninit::<Texture>::zeroed())).cast::<Texture>();
        let pool = oracle_loader_pool(1);
        with_files(&files, || {
            bench.compare(
                "Mod_LoadQ3Shaders, 2000 materials",
                &mut || {
                    c_Mod_FreeQ3Shaders();
                    c_Mod_LoadQ3Shaders();
                    console();
                },
                &mut || {
                    Mod_FreeQ3Shaders();
                    Mod_LoadQ3Shaders();
                    console();
                },
            );
            macro_rules! load {
                ($load:ident, $unload:ident) => {
                    &mut || {
                        for name in &names {
                            $load(
                                pool,
                                name.as_ptr(),
                                texture,
                                name.as_ptr(),
                                true,
                                true,
                                0,
                                0,
                            );
                            $unload(texture, false);
                        }
                        console();
                    }
                };
            }
            bench.compare(
                "Mod_LoadTextureFromQ3Shader, 2000",
                load!(c_Mod_LoadTextureFromQ3Shader, c_Mod_UnloadCustomMaterial),
                load!(Mod_LoadTextureFromQ3Shader, Mod_UnloadCustomMaterial),
            );
            c_Mod_FreeQ3Shaders();
            Mod_FreeQ3Shaders();
        });
        drop(Box::from_raw(
            texture.cast::<std::mem::MaybeUninit<Texture>>(),
        ));
    }
}
