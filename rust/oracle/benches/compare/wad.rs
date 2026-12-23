use std::ffi::{CStr, CString, c_char};

use dp_ffi::wad::*;
use dp_oracle::{console, files::with_files, wad::*};

use crate::Bench;

pub fn run(bench: &Bench) {
    // 200 textures of 64x64 pixels, all with the same contents.
    let mut texture = vec![0; 40 + 4096 + 1024 + 256 + 64 + 2 + 768];
    let numbers = [64, 64, 40, 4136, 5160, 5416_i32];
    for (to, number) in texture[16..40].chunks_exact_mut(4).zip(numbers) {
        to.copy_from_slice(&number.to_le_bytes());
    }
    for (i, pixel) in texture[40..].iter_mut().enumerate() {
        *pixel = (i * 7) as u8;
    }
    let mut table = Vec::new();
    for i in 0..200 {
        for number in [12, texture.len() as i32, texture.len() as i32, 0] {
            table.extend(number.to_le_bytes());
        }
        let mut name = format!("texture{i}").into_bytes();
        name.resize(16, 0);
        table.extend(name);
    }
    let [pictures, textures] = [b"WAD2", b"WAD3"].map(|id| {
        let start = 12 + texture.len() as i32;
        let header = [&id[..], &200_i32.to_le_bytes(), &start.to_le_bytes()].concat();
        [header, texture.clone(), table.clone()].concat()
    });
    let files: [(&CStr, _); 2] = [
        (c"gfx.wad", Some(&pictures[..])),
        (c"bench.wad", Some(&textures[..])),
    ];
    let last = CString::new("texture199").unwrap();
    let last: *mut c_char = last.as_ptr().cast_mut();
    let wad = c"bench.wad".as_ptr().cast_mut();
    with_files(&files, || {
        let mut size = 0;
        let mut rust_size = 0;
        bench.compare(
            "W_GetLumpName last of 200",
            // SAFETY: a C string.
            &mut || unsafe { _ = c_W_GetLumpName(last, &mut size) },
            // SAFETY: as above.
            &mut || unsafe { _ = W_GetLumpName(last, &mut rust_size) },
        );
        bench.compare(
            "W_LoadTextureWadFile 200",
            // SAFETY: as above, and nothing is in use when it is unloaded.
            &mut || unsafe {
                c_W_LoadTextureWadFile(wad, 1);
                c_W_UnloadAll();
                console();
            },
            // SAFETY: as above.
            &mut || unsafe {
                W_LoadTextureWadFile(wad, 1);
                W_UnloadAll();
                console();
            },
        );
        // SAFETY: as above.
        unsafe {
            c_W_LoadTextureWadFile(wad, 1);
            W_LoadTextureWadFile(wad, 1);
        }
        bench.compare(
            "W_GetTextureBGRA 64x64",
            // SAFETY: a C string, and the image is only freed.
            &mut || unsafe { _Mem_Free(c_W_GetTextureBGRA(last).cast(), c"".as_ptr(), 0) },
            // SAFETY: as above.
            &mut || unsafe { _Mem_Free(W_GetTextureBGRA(last).cast(), c"".as_ptr(), 0) },
        );
        // SAFETY: nothing is in use.
        unsafe {
            c_W_UnloadAll();
            W_UnloadAll();
        }
    });
}
