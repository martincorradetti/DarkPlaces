use std::ffi::{CStr, c_void};

use dp_ffi::model_sprite::*;
use dp_oracle::{console, model_sprite::*};

use crate::Bench;

/// A sprite with ten pictures of 64x64 pixels.
fn file(version: i32) -> Vec<u8> {
    let ints = |values: &[i32]| -> Vec<u8> {
        values
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect()
    };
    let mut file = b"IDSP".to_vec();
    file.extend(ints(&[version, 2, 0, 0, 0, 10, 0, 0]));
    let bytes = if version == 32 { 4 } else { 1 };
    for picture in 0..10 {
        file.extend(ints(&[0, -32, 32, 64, 64]));
        file.extend((0..64 * 64 * bytes).map(|i| (i * 7 + picture) as u8));
    }
    file
}

/// A sprite of Quake 2 with ten pictures.
fn quake2_file() -> Vec<u8> {
    let mut file = b"IDS2\x02\0\0\0\x0a\0\0\0".to_vec();
    for picture in 0..10 {
        file.extend([64, 0, 0, 0, 64, 0, 0, 0, 32, 0, 0, 0, 32, 0, 0, 0]);
        let mut name = format!("sprites/bench_{picture}.pcx").into_bytes();
        name.resize(64, 0);
        file.extend(name);
    }
    file
}

pub fn run(bench: &Bench) {
    // SAFETY: only one benchmark runs at a time.
    let size = unsafe {
        set_palette(&std::array::from_fn(|i| i as u32 * 0x0101_0101));
        oracle_model_size()
    };
    let mut model = vec![0_u64; size.div_ceil(8)];
    let model = model.as_mut_ptr().cast();
    let load = |function: Load, name: &CStr, file: &[u8]| {
        // SAFETY: there is a whole model, and the file has one byte more than it says.
        unsafe {
            let buffer = file.as_ptr().cast_mut().cast::<c_void>();
            let end = buffer.byte_add(file.len() - 1);
            assert!(!oracle_load_sprite(
                function,
                model,
                name.as_ptr(),
                buffer,
                end
            ));
            oracle_describe_sprite(model);
        }
        console();
    };
    for (what, version, dedicated) in [
        ("Mod_IDSP_Load, 256 colors", 1, false),
        ("Mod_IDSP_Load, 32 bits", 32, false),
        ("Mod_IDSP_Load, server", 1, true),
    ] {
        let mut file = file(version);
        file.push(0);
        // SAFETY: as above.
        unsafe { oracle_set_sprites(0, 0, dedicated, 0) };
        bench.compare(
            what,
            &mut || load(c_Mod_IDSP_Load, c"bench.spr", &file),
            &mut || load(Mod_IDSP_Load, c"bench.spr", &file),
        );
    }
    let mut file = quake2_file();
    file.push(0);
    // SAFETY: as above.
    unsafe { oracle_set_sprites(0, 0, false, 8) };
    bench.compare(
        "Mod_IDS2_Load",
        &mut || load(c_Mod_IDS2_Load, c"bench.sp2", &file),
        &mut || load(Mod_IDS2_Load, c"bench.sp2", &file),
    );
}
