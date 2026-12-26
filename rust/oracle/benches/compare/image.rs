use std::ptr::null_mut;

use dp_ffi::image::*;
use dp_image::pixels::Pixel;
use dp_image::tga;
use dp_oracle::files::with_files;
use dp_oracle::{Rng, console, image::*, wad::_Mem_Free};

use crate::Bench;

/// # Safety
///
/// The image must come from one of the functions here, and not be used again.
unsafe fn free(image: *mut Pixel) {
    // SAFETY: the caller guarantees this.
    unsafe { _Mem_Free(image.cast(), c"".as_ptr(), 0) };
}

/// Makes a file with groups of equal pixels out of one without them.
fn pack(file: &[u8], bytes: usize, width: usize) -> Vec<u8> {
    let mut packed = file[..18].to_vec();
    packed[2] |= 8;
    for row in file[18..].chunks_exact(bytes * width) {
        // Eight equal ones and eight different ones by turns.
        for (i, group) in row.chunks_exact(8 * bytes).enumerate() {
            if i % 2 == 0 {
                packed.push(0x87);
                packed.extend(&group[..bytes]);
            } else {
                packed.push(7);
                packed.extend(group);
            }
        }
    }
    packed
}

pub fn run(bench: &Bench) {
    const SIZE: usize = 256;
    const COUNT: i32 = (SIZE * SIZE) as i32;
    let size = SIZE as i32;
    let mut rng = Rng(5);
    let mut image: Vec<Pixel> = (0..SIZE * SIZE)
        .map(|_| (rng.bits() as u32).to_ne_bytes())
        .collect();
    // SAFETY: a C string.
    unsafe { oracle_prepare_images(1, 0, 0, c"".as_ptr()) };

    let alpha = tga::write(SIZE, SIZE, &image);
    image.iter_mut().for_each(|pixel| pixel[3] = 255);
    let opaque = tga::write(SIZE, SIZE, &image);
    let files = [
        ("LoadTGA_BGRA 32 bits", alpha.clone()),
        ("LoadTGA_BGRA 24 bits", opaque.clone()),
        ("LoadTGA_BGRA 32 bits packed", pack(&alpha, 4, SIZE)),
        ("LoadTGA_BGRA 24 bits packed", pack(&opaque, 3, SIZE)),
    ];
    for (name, file) in &files {
        let length = file.len() as i32;
        bench.compare(
            name,
            // SAFETY: the file has this size.
            &mut || unsafe { free(c_LoadTGA_BGRA(file.as_ptr(), length, null_mut())) },
            // SAFETY: as above.
            &mut || unsafe { free(LoadTGA_BGRA(file.as_ptr(), length, null_mut())) },
        );
    }
    // A picture for the menu, found in the last of the places.
    with_files(&[(c"a.tga", Some(&opaque))], || {
        let name = c"a".as_ptr();
        bench.compare(
            "loadimagepixelsbgra",
            // SAFETY: a C string.
            &mut || unsafe {
                free(c_loadimagepixelsbgra(name, false, false, true, null_mut()));
                console();
            },
            // SAFETY: as above.
            &mut || unsafe {
                free(loadimagepixelsbgra(name, false, false, true, null_mut()));
                console();
            },
        );
    });

    let input: *const u8 = image.as_ptr().cast();
    let mut c = vec![0_u8; 4 * SIZE * SIZE];
    let mut rust = c.clone();
    let (c, rust) = (c.as_mut_ptr(), rust.as_mut_ptr());
    for (name, flip, diagonal, outputs, mut parts) in [
        ("Image_CopyMux 4 to 4", false, false, 4, [2, 1, 0, 3]),
        ("Image_CopyMux 4 to 3", false, false, 3, [2, 1, 0, 0]),
        ("Image_CopyMux values", false, false, 4, [2, 1, 0, i32::MIN]),
        ("Image_CopyMux turned", true, true, 4, [0, 1, 2, 3]),
    ] {
        let mut same = parts;
        bench.compare(
            name,
            // SAFETY: the images have these sizes, for all of them.
            &mut || unsafe {
                let parts = parts.as_mut_ptr();
                c_Image_CopyMux(
                    c, input, size, size, flip, flip, diagonal, outputs, 4, parts,
                );
            },
            // SAFETY: as above.
            &mut || unsafe {
                let parts = same.as_mut_ptr();
                Image_CopyMux(
                    rust, input, size, size, flip, flip, diagonal, outputs, 4, parts,
                );
            },
        );
    }
    let colors: Vec<u32> = (0..256).map(|i| i * 0x01_02_03_04).collect();
    bench.compare(
        "Image_Copy8bitBGRA",
        // SAFETY: the images and the palette have these sizes.
        &mut || unsafe { c_Image_Copy8bitBGRA(input, c, COUNT, colors.as_ptr()) },
        // SAFETY: as above.
        &mut || unsafe { Image_Copy8bitBGRA(input, rust, COUNT, colors.as_ptr()) },
    );
    bench.compare(
        "Image_MakeLinearColorsFromsRGB",
        // SAFETY: the images have this size.
        &mut || unsafe { c_Image_MakeLinearColorsFromsRGB(c, input, COUNT) },
        // SAFETY: as above.
        &mut || unsafe { Image_MakeLinearColorsFromsRGB(rust, input, COUNT) },
    );
    for (name, quality) in [
        ("Image_Resample32 smooth", 1),
        ("Image_Resample32 sharp", 0),
    ] {
        bench.compare(
            name,
            // SAFETY: the images have at least these sizes, for all of them.
            &mut || unsafe {
                c_Image_Resample32(input.cast(), 200, 200, 1, c.cast(), size, size, 1, quality);
            },
            // SAFETY: as above.
            &mut || unsafe {
                Image_Resample32(
                    input.cast(),
                    200,
                    200,
                    1,
                    rust.cast(),
                    size,
                    size,
                    1,
                    quality,
                );
            },
        );
    }
    for (name, wanted) in [
        ("Image_MipReduce32 both", [1, 1]),
        ("Image_MipReduce32 width", [1, size]),
        ("Image_MipReduce32 height", [size, 1]),
    ] {
        let [w, h] = wanted;
        bench.compare(
            name,
            // SAFETY: as above, and the numbers are valid.
            &mut || unsafe {
                let [mut width, mut height, mut depth] = [size, size, 1];
                c_Image_MipReduce32(input, c, &mut width, &mut height, &mut depth, w, h, 1);
            },
            // SAFETY: as above.
            &mut || unsafe {
                let [mut width, mut height, mut depth] = [size, size, 1];
                Image_MipReduce32(input, rust, &mut width, &mut height, &mut depth, w, h, 1);
            },
        );
    }
    bench.compare(
        "Image_HeightmapToNormalmap_BGRA",
        // SAFETY: the images have this size.
        &mut || unsafe { c_Image_HeightmapToNormalmap_BGRA(input, c, size, size, 0, 4.0) },
        // SAFETY: as above.
        &mut || unsafe { Image_HeightmapToNormalmap_BGRA(input, rust, size, size, 0, 4.0) },
    );
    let name = c"a.tga".as_ptr();
    bench.compare(
        "Image_WriteTGABGRA",
        // SAFETY: a C string, and the image has this size.
        &mut || unsafe {
            c_Image_WriteTGABGRA(name, size, size, input);
            console();
        },
        // SAFETY: as above.
        &mut || unsafe {
            Image_WriteTGABGRA(name, size, size, input);
            console();
        },
    );
    // Visible in the middle, as for a fence.
    let mut fence = image;
    for (i, pixel) in fence.iter_mut().enumerate() {
        pixel[3] = if (i % 16).abs_diff(8) < 3 || (i / SIZE % 16).abs_diff(8) < 3 {
            255
        } else {
            0
        };
    }
    let mut same = fence.clone();
    let run = |fix: unsafe extern "C" fn(*mut u8, i32, i32) -> i32, image: &mut [Pixel]| {
        // SAFETY: the image has this size.
        unsafe { fix(image.as_mut_ptr().cast(), size, size) };
    };
    unsafe extern "C" fn fix(image: *mut u8, width: i32, height: i32) -> i32 {
        let count = (width * height) as usize;
        // SAFETY: only called above.
        let image = unsafe { std::slice::from_raw_parts_mut(image.cast(), count) };
        dp_image::edges::fix(image, width as usize) as i32
    }
    bench.compare(
        "fixtransparentpixels",
        &mut || run(c_fixtransparentpixels, &mut fence),
        &mut || run(fix, &mut same),
    );
}
