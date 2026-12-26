//! `image.c` against its Rust replacement.

use std::ffi::{CStr, CString, c_char, c_int, c_uint, c_void};
use std::ptr::{null_mut, without_provenance_mut};
use std::sync::{Mutex, MutexGuard, PoisonError};

use dp_ffi::image::*;
use dp_image::pixels::Pixel;
use dp_image::tga;
use dp_oracle::com_ents4::oracle_allocations;
use dp_oracle::files::with_files;
use dp_oracle::sv_save::oracle_try_command;
use dp_oracle::wad::{self, _Mem_Free, c_W_UnloadAll};
use dp_oracle::{Rng, console, image::*, palette};

/// The size of the last image, the palettes and the game are the same for all threads.
static GLOBAL: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    GLOBAL.lock().unwrap_or_else(PoisonError::into_inner)
}

fn set_images(fix: c_int, log: c_int, loading: c_int, names: &CStr) {
    // SAFETY: a C string, and the caller has the lock.
    unsafe { oracle_prepare_images(fix, log, loading, names.as_ptr()) };
}

/// Gives both versions the same random palettes.
fn set_palettes(rng: &mut Rng) {
    // SAFETY: the caller has the lock, and all of them are writable tables with this size.
    unsafe {
        for tables in [
            [
                &raw const palette::c_palette_bgra_transparent,
                (&raw const dp_ffi::palette::palette_bgra_transparent).cast(),
            ],
            [
                &raw const palette::c_palette_bgra_font,
                (&raw const dp_ffi::palette::palette_bgra_font).cast(),
            ],
            [
                &raw const palette::c_palette_bgra_embeddedpic,
                (&raw const dp_ffi::palette::palette_bgra_embeddedpic).cast(),
            ],
            [
                &raw const palette::c_q2palette_bgra_complete,
                (&raw const dp_ffi::palette::q2palette_bgra_complete).cast(),
            ],
        ] {
            let colors: [u32; 256] = std::array::from_fn(|_| rng.bits() as u32);
            for table in tables {
                table.cast_mut().write(colors);
            }
        }
    }
}

/// The sizes that both versions have stored.
fn sizes() -> [[c_int; 2]; 2] {
    // SAFETY: the caller has the lock.
    let c = unsafe { [c_image_width, c_image_height] };
    [c, [image_width.get(), image_height.get()]]
}

/// Forgets the size of the last image.
fn reset_sizes() {
    // SAFETY: the caller has the lock.
    unsafe {
        (c_image_width, c_image_height) = (5, 5);
        (wad::image_width, wad::image_height) = (5, 5);
    }
}

/// Copies an image that a function has returned, and frees it.
fn take(image: *mut Pixel, [width, height]: [c_int; 2]) -> Option<Vec<Pixel>> {
    if image.is_null() {
        return None;
    }
    // SAFETY: it has this size, and isn't used again.
    unsafe {
        let pixels = std::slice::from_raw_parts(image, (width * height) as usize).to_vec();
        _Mem_Free(image.cast(), c"".as_ptr(), 0);
        Some(pixels)
    }
}

/// The start of a TGA file, as bytes that can be changed.
fn tga_header(width: u16, height: u16) -> Vec<u8> {
    tga::header(width, height, false).to_vec()
}

/// An image of any kind that the format has. Some have an unusual start or are cut off.
fn tga_file(rng: &mut Rng) -> Vec<u8> {
    let (width, height) = (1 + rng.below(20), 1 + rng.below(12));
    let mut file = tga_header(width as u16, height as u16);
    file[0] = [0, 0, 5][rng.below(3)];
    file[2] = [1, 2, 3, 9, 10, 11][rng.below(6)];
    file[8..12].copy_from_slice(&rng.bytes(4));
    let direct = file[2] & 7 == 2;
    let bytes = if direct { 3 + rng.below(2) } else { 1 };
    file[16] = 8 * bytes as u8;
    file[17] = [0, 8, 0x20, 0x28][rng.below(4)];
    let mut palette = 0;
    if file[2] & 7 == 1 || rng.below(8) == 0 {
        let count = [256, 1 + rng.below(256)][rng.below(2)];
        let part = 3 + rng.below(2);
        file[1] = 1;
        file[5..7].copy_from_slice(&(count as u16).to_le_bytes());
        file[7] = 8 * part as u8;
        palette = part * count;
    }
    match rng.below(40) {
        0 => file[2] = [0, 4, 12, 32, 33][rng.below(5)],
        1 => file[16] = [8, 15, 16, 24, 32][rng.below(5)],
        2 => file[17] = rng.bits() as u8,
        3 => file[12..16].copy_from_slice(&[0, 0, 1, 0]),
        4 => file[12..16].copy_from_slice(&[1, 0, 1, 128]),
        5 => (file[1], file[5], file[6]) = (1, 1, 1),
        6 => (file[1], file[3]) = (1, 1),
        7 => (file[1], file[7]) = (1, 16),
        _ => {}
    }
    file.extend(rng.bytes(file[0] as usize + palette));
    if file[2] & 8 == 0 {
        file.extend(rng.bytes(width * height * bytes));
    } else {
        for _ in 0..height {
            let mut left = width;
            while left > 0 {
                let mut count = 1 + rng.below(left);
                left -= count;
                if rng.below(150) == 0 {
                    count += 1;
                }
                let equal = rng.below(2) == 0;
                file.push((count - 1) as u8 | if equal { 128 } else { 0 });
                file.extend(rng.bytes(if equal { bytes } else { count * bytes }));
            }
        }
    }
    if rng.below(10) == 0 {
        let first = 18 + file[0] as usize + palette;
        file.truncate(first + rng.below(file.len() - first + 1));
    }
    file
}

/// An image with groups of equal pixels. Some are too long, and some files too short.
fn pcx_file(rng: &mut Rng) -> Vec<u8> {
    let (width, height) = (1 + rng.below(30), 1 + rng.below(12));
    let start = rng.below(3) as u16;
    let mut file = vec![10, 5, 1, 8];
    for number in [
        start,
        start,
        start + width as u16 - 1,
        start + height as u16 - 1,
    ] {
        file.extend(number.to_le_bytes());
    }
    file.extend(rng.bytes(128 - 12));
    match rng.below(20) {
        0 => file[rng.below(4)] ^= 2,
        1 => file[8..10].copy_from_slice(&[0, 0]),
        2 => file[8..10].copy_from_slice(&[255, 255]),
        _ => {}
    }
    for _ in 0..height {
        let mut left = width;
        while left > 0 {
            let count = rng.below(left.min(63) + 1);
            left -= count;
            if count != 1 || rng.below(2) == 0 {
                let more = usize::from(rng.below(100) == 0 && count < 63);
                file.push(0xc0 | (count + more) as u8);
                file.push(rng.bits() as u8);
            } else {
                file.push(rng.below(0xc0) as u8);
            }
        }
    }
    if rng.below(5) == 0 {
        file.truncate(128 + rng.below(file.len() - 128 + 1));
    }
    file.extend(rng.bytes(768));
    if rng.below(20) == 0 {
        file.truncate(rng.below(1000));
    }
    file
}

/// A texture of Quake 2.
fn wal_file(rng: &mut Rng) -> Vec<u8> {
    let (width, height) = (1 + rng.below(20), 1 + rng.below(12));
    let mut file = rng.bytes(100);
    let space = 4 * rng.below(3);
    let mut set = |place: usize, number: i32| {
        file[place..place + 4].copy_from_slice(&number.to_le_bytes());
    };
    set(32, width as i32);
    set(36, height as i32);
    set(40, 100 + space as i32);
    match rng.below(20) {
        0 => set(32, [0, -1, 32769][rng.below(3)]),
        1 => set(36, [0, -1, 32769][rng.below(3)]),
        2 => set(40, 101 + space as i32),
        _ => {}
    }
    file.extend(rng.bytes(space + width * height));
    if rng.below(20) == 0 {
        file.truncate(rng.below(file.len()));
    }
    file
}

/// A picture of Quake.
fn lmp_file(rng: &mut Rng) -> Vec<u8> {
    let sizes = [1 + rng.below(20) as i32, 1 + rng.below(12) as i32];
    let mut file = sizes.map(i32::to_le_bytes).concat();
    let more = rng.below(3);
    file.extend(rng.bytes((sizes[0] * sizes[1]) as usize + more));
    match rng.below(20) {
        0 => file[3] = 127,
        1 => file[4..8].copy_from_slice(&[0; 4]),
        2 => file.truncate(rng.below(file.len())),
        3 => file[4..8].copy_from_slice(&[1, 128, 0, 0]),
        _ => {}
    }
    file
}

/// What the test's versions of other formats read, see `load_other_image`.
fn other_file(rng: &mut Rng) -> Vec<u8> {
    if rng.below(20) == 0 {
        return vec![0; rng.below(4)];
    }
    let mut file = vec![
        1 + rng.below(4) as u8,
        1 + rng.below(3) as u8,
        rng.below(3) as u8,
        rng.below(10) as u8,
    ];
    let length = 1 + rng.below(40);
    file.extend(rng.bytes(length));
    file
}

/// Makes some pixels invisible.
fn hide(rng: &mut Rng, image: &mut [Pixel]) {
    let part = rng.below(12);
    for pixel in image {
        if rng.below(10) < part {
            pixel[3] = 0;
        }
    }
}

fn image(rng: &mut Rng, count: usize) -> Vec<Pixel> {
    (0..count)
        .map(|_| (rng.bits() as u32).to_ne_bytes())
        .collect()
}

#[test]
fn tga_files_match() {
    let _lock = lock();
    let mut rng = Rng(1001);
    set_images(0, 0, 0, c"");
    let (mut loaded, mut messages) = (0, 0);
    for case in 0..30_000 {
        let file = tga_file(&mut rng);
        let size = file.len() as c_int;
        // SAFETY: the file has this size.
        let c = unsafe { c_LoadTGA_BGRA(file.as_ptr(), size, null_mut()) };
        let c = (take(c, sizes()[0]), console());
        // SAFETY: as above.
        let rust = unsafe { LoadTGA_BGRA(file.as_ptr(), size, null_mut()) };
        let rust = (take(rust, sizes()[1]), console());
        assert!(
            rust == c,
            "case {case}: {:?}",
            String::from_utf8_lossy(&c.1)
        );
        assert_eq!(sizes()[0], sizes()[1]);
        loaded += usize::from(c.0.is_some());
        messages += usize::from(!c.1.is_empty());
    }
    assert!((20_000..29_900).contains(&loaded), "{loaded}");
    assert!((2_000..15_000).contains(&messages), "{messages}");
    for size in [0, 5, 18] {
        // SAFETY: as above.
        unsafe {
            assert!(c_LoadTGA_BGRA([0; 18].as_ptr(), size, null_mut()).is_null());
            assert!(LoadTGA_BGRA([0; 18].as_ptr(), size, null_mut()).is_null());
        }
    }
}

const NAMES: [&str; 27] = [
    "a",
    "a.tga",
    "a.jpg",
    "a.wal",
    "a.x",
    "maps/b*c",
    "maps/b*c.pcx",
    "textures/d",
    "TEXTURES/d.png",
    "gfx/conchars",
    "GFX/conchars.lmp",
    "gfx/CONCHARS",
    "gfx/e",
    "locale/e",
    "gfx/f/g.lmp",
    "gfx/prydoncursor001",
    "ui/mousepointer.tga",
    "gfx/crosshair6",
    "gfx/crosshair5.tga",
    "white",
    "*white",
    "$whiteimage",
    "gfx/colorcontrol/ditherpattern",
    "back\\slash",
    "",
    "/",
    "directory/a_name_that_is_so_long/that_it_does_not_fit/into_the_space_that_the_engine_has/for_the_names_of_files/and_its_ends.tga",
];

const FORMATS: [&str; 6] = ["tga", "png", "jpg", "pcx", "wal", "lmp"];

/// Some files for an image, at places where it may be found.
fn image_files(rng: &mut Rng, name: &str) -> Vec<(CString, Vec<u8>)> {
    let name = name.replace('*', "#").replace('\\', "/");
    let name = match name.rsplit_once('.') {
        Some((start, format)) if FORMATS.contains(&format) => start.to_owned(),
        _ => name,
    };
    let mut files = Vec::new();
    for _ in 0..rng.below(4) {
        let directory = ["", "", "override/", "textures/", "texturemaps/"][rng.below(5)];
        let format = FORMATS[rng.below(6)];
        let mut add = |rng: &mut Rng, end: &str| {
            let file = match format {
                "tga" => tga_file(rng),
                "pcx" => pcx_file(rng),
                "wal" => wal_file(rng),
                "lmp" => lmp_file(rng),
                _ => other_file(rng),
            };
            let mut path = format!("{directory}{name}{end}.{format}");
            path.truncate(127);
            files.push((CString::new(path).unwrap(), file));
        };
        add(rng, "");
        if format == "jpg" && rng.below(3) > 0 {
            add(rng, "_alpha");
            // They have the same size more often than by chance.
            if rng.below(3) > 0 {
                let size = files[files.len() - 2].1.get(..3).map(<[u8]>::to_vec);
                let alpha = &mut files.last_mut().unwrap().1;
                if let Some((size, alpha)) = size.zip(alpha.get_mut(..3)) {
                    alpha.copy_from_slice(&size);
                }
            }
        }
    }
    if rng.below(3) == 0 {
        files.push((c"gfx.wad".to_owned(), wad_file(rng)));
    }
    files
}

/// An archive with some pictures of Quake.
fn wad_file(rng: &mut Rng) -> Vec<u8> {
    let names: [&[u8]; 4] = [b"conchars", b"e", b"f/g", b"crosshair6"];
    let (mut data, mut table) = (Vec::new(), Vec::new());
    for name in names {
        let picture = match name {
            b"conchars" => {
                let size = [128 * 128, 128 * 128, 1000][rng.below(3)];
                // With another name, it is a picture.
                let size_of_picture = [9, 7_i32].map(i32::to_le_bytes).concat();
                [size_of_picture, rng.bytes(size - 8)].concat()
            }
            _ => lmp_file(rng),
        };
        let size = picture.len() as i32;
        for number in [12 + data.len() as i32, size, size, 0] {
            table.extend(number.to_le_bytes());
        }
        table.extend(name);
        table.resize(table.len().next_multiple_of(32), 0);
        data.extend(picture);
    }
    let start = 12 + data.len() as i32;
    let header = [&b"WAD2"[..], &4_i32.to_le_bytes(), &start.to_le_bytes()].concat();
    [header, data, table].concat()
}

/// The files as [`with_files`] wants them.
fn list(files: &[(CString, Vec<u8>)]) -> Vec<(&CStr, Option<&[u8]>)> {
    let files = files.iter();
    files
        .map(|(name, file)| (&name[..], Some(&file[..])))
        .collect()
}

/// Forgets what was in `gfx.wad`.
fn unload() {
    // SAFETY: nothing uses it anymore.
    unsafe {
        c_W_UnloadAll();
        dp_ffi::wad::W_UnloadAll();
    }
}

fn set_game(game: c_int) {
    // SAFETY: the caller has the lock.
    unsafe {
        c_gamemode = game;
        gamemode = game;
    }
}

/// How much more memory is in use than before.
fn leaked(before: c_int) -> c_int {
    // SAFETY: no conditions.
    unsafe { oracle_allocations() - before }
}

#[test]
fn searches_for_images_match() {
    let _lock = lock();
    let mut rng = Rng(1002);
    let (mut found, mut fixed, mut opacity) = (0, 0, 0);
    for case in 0..40_000 {
        let name = NAMES[rng.below(NAMES.len())];
        let files = image_files(&mut rng, name);
        let filename = CString::new(name).unwrap();
        set_palettes(&mut rng);
        set_game([0, 6, 13, 17][rng.below(4)]);
        let settings = [rng.below(3), rng.below(4) / 3, rng.below(3) / 2];
        let [fix, log, loading] = settings.map(|setting| setting as c_int);
        let [complain, edges, linear] = [(); 3].map(|()| rng.below(2) == 0);
        let start = rng.below(4) as c_int;
        let has_level = rng.below(4) > 0;
        let run = |load: unsafe extern "C" fn(_, _, _, _, _) -> *mut Pixel, version: usize| {
            // SAFETY: no conditions.
            let before = unsafe { oracle_allocations() };
            let mut level = start;
            let level_place = if has_level { &mut level } else { null_mut() };
            set_images(fix, log, loading, c"");
            reset_sizes();
            // SAFETY: a C string and a number. The first one is only for the characters.
            let image = unsafe {
                srand(case);
                load(filename.as_ptr(), complain, edges, linear, level_place)
            };
            let image = take(image, sizes()[version]);
            unload();
            (image, sizes()[version], level, console(), leaked(before))
        };
        with_files(&list(&files), || {
            let c = run(c_loadimagepixelsbgra, 0);
            let rust = run(loadimagepixelsbgra, 1);
            let printed = String::from_utf8_lossy(&c.3);
            assert!(
                (&rust.0, rust.1, rust.2) == (&c.0, c.1, c.2),
                "case {case}, {name}: {printed}"
            );
            assert_eq!(String::from_utf8_lossy(&rust.3), printed, "case {case}");
            // C keeps some memory for each image whose pixels it checks.
            let checked = edges && fix > 0 && c.4 == 1;
            assert!(rust.4 == 0 && (c.4 == 0 || checked), "case {case}: {}", c.4);
            found += usize::from(c.0.is_some());
            fixed += usize::from(printed.contains("had to fix"));
            opacity += usize::from(printed.contains("_alpha.jpg quietly\njpeg"));
        });
        unload();
    }
    set_game(0);
    assert!((15_000..35_000).contains(&found), "{found}");
    assert!(fixed > 300 && opacity > 300, "{fixed} {opacity}");
}

#[test]
fn textures_and_sizes_match() {
    let _lock = lock();
    let mut rng = Rng(1003);
    let (mut textures, mut known) = (0, 0);
    for case in 0..10_000 {
        let name = NAMES[rng.below(NAMES.len())];
        let files = image_files(&mut rng, name);
        let filename = CString::new(name).unwrap();
        let flags = rng.below(64) as c_int;
        let srgb = rng.below(2) == 0;
        set_images(0, 0, 0, c"");
        with_files(&list(&files), || {
            // SAFETY: a C string. The test only prints which pool it is.
            unsafe {
                let pool = without_provenance_mut(8);
                srand(1);
                let c = c_loadtextureimage(pool, filename.as_ptr(), true, flags, false, srgb);
                let printed = console();
                set_images(0, 0, 0, c"");
                let before = oracle_allocations();
                srand(1);
                let rust = loadtextureimage(pool, filename.as_ptr(), true, flags, false, srgb);
                assert_eq!(rust, c);
                assert_eq!(console(), printed, "case {case}, {name}");
                assert_eq!(leaked(before), 0);
                textures += usize::from(!c.is_null());

                let mut sizes = [[7; 2]; 2];
                let [c, rust] = &mut sizes;
                let [width, height] = c.each_mut().map(std::ptr::from_mut);
                let c = c_Image_GetStockPicSize(filename.as_ptr(), width, height);
                let printed = console();
                let [width, height] = rust.each_mut().map(std::ptr::from_mut);
                let before = oracle_allocations();
                let rust = Image_GetStockPicSize(filename.as_ptr(), width, height);
                assert_eq!((rust, sizes[1]), (c, sizes[0]), "case {case}, {name}");
                assert_eq!(console(), printed);
                assert_eq!(leaked(before), 0);
                known += usize::from(c);
            }
        });
        unload();
    }
    assert!((3_000..9_000).contains(&textures), "{textures}");
    assert!((500..5_000).contains(&known), "{known}");
}

#[test]
fn the_command_for_edges_matches() {
    let _lock = lock();
    let mut rng = Rng(1004);
    let mut written = 0;
    for case in 0..2_000 {
        let names: Vec<_> = (0..rng.below(4)).map(|i| format!("dir/file{i}")).collect();
        let mut files = Vec::new();
        for name in &names {
            if rng.below(10) == 0 {
                continue; // it stops there
            }
            let (width, height) = (1 + rng.below(20), 1 + rng.below(12));
            let mut pixels = image(&mut rng, width * height);
            hide(&mut rng, &mut pixels);
            let file = tga::write(width, height, &pixels);
            files.push((CString::new(format!("{name}.tga")).unwrap(), file));
        }
        let found: String = names.iter().map(|name| format!("{name}.tga\n")).collect();
        let found = CString::new(found).unwrap();
        let words = [c"fixtrans", c"dir/*", c"more"].map(CStr::as_ptr);
        let count = [2, 2, 2, 2, 2, 2, 1, 3][rng.below(8)];
        let run = |command: unsafe extern "C" fn(*mut c_void)| {
            set_images(0, 0, 0, &found);
            // SAFETY: a command with this many words. Nothing in it leaves early.
            unsafe { assert!(!oracle_try_command(command, count, words.as_ptr())) };
            console()
        };
        with_files(&list(&files), || {
            let c = run(c_Image_FixTransparentPixels_f);
            // SAFETY: no conditions.
            let open = unsafe { oracle_open_searches() };
            let printed = String::from_utf8_lossy(&c).into_owned();
            // SAFETY: as above.
            let before = unsafe { oracle_allocations() };
            let rust = run(Image_FixTransparentPixels_f);
            assert_eq!(String::from_utf8_lossy(&rust), printed, "case {case}");
            // SAFETY: as above.
            let still_open = unsafe { oracle_open_searches() };
            assert_eq!((leaked(before), still_open), (0, open));
            written += usize::from(printed.contains("pixels changed"));
        });
    }
    assert!(written > 300, "{written}");
}

#[test]
fn edges_match() {
    let mut rng = Rng(1005);
    let mut total = 0;
    for case in 0..20_000 {
        let (width, height) = (1 + rng.below(14), 1 + rng.below(14));
        let mut c = image(&mut rng, width * height);
        hide(&mut rng, &mut c);
        let mut rust = c.clone();
        let data = c.as_mut_ptr().cast();
        // SAFETY: the image has this size.
        let changed = unsafe { c_fixtransparentpixels(data, width as c_int, height as c_int) };
        assert_eq!(dp_image::edges::fix(&mut rust, width), changed as usize);
        assert_eq!(rust, c, "case {case}");
        total += changed;
    }
    assert!(total > 100_000, "{total}");
}

#[test]
fn pictures_of_players_match() {
    let _lock = lock();
    let mut rng = Rng(1006);
    let mut complete = 0;
    for case in 0..30_000 {
        let file = pcx_file(&mut rng);
        let size = file.len() as c_int;
        let (width, height) = (1 + rng.below(35), 1 + rng.below(15));
        let (w, h) = (width as c_int, height as c_int);
        let mut out = [vec![9; width * height + 1], vec![9; width * height + 1]];
        let mut colors = [[8; 768]; 2];
        // SAFETY: the file and the images have these sizes.
        unsafe {
            let c = c_LoadPCX_QWSkin(file.as_ptr(), size, out[0].as_mut_ptr(), w, h);
            let rust = LoadPCX_QWSkin(file.as_ptr(), size, out[1].as_mut_ptr(), w, h);
            assert_eq!(rust, c, "case {case}");
            assert_eq!(sizes()[1], sizes()[0]);
            complete += usize::from(c);
            let c = c_LoadPCX_PaletteOnly(file.as_ptr(), size, colors[0].as_mut_ptr());
            let rust = LoadPCX_PaletteOnly(file.as_ptr(), size, colors[1].as_mut_ptr());
            assert_eq!((rust, colors[1]), (c, colors[0]));
        }
        assert_eq!(out[1], out[0], "case {case}");
    }
    assert!((10_000..28_000).contains(&complete), "{complete}");
    assert!(console().is_empty());
}

#[test]
fn metadata_of_textures_matches() {
    let mut rng = Rng(1007);
    for case in 0..10_000 {
        let file = wal_file(&mut rng);
        let size = file.len() as c_int;
        let present = rng.bits();
        let run = |read: unsafe extern "C" fn(_, _, _, _, _, _, _, _) -> bool| {
            let mut numbers = [3; 5];
            let mut name = [4 as c_char; 33];
            let mut place = |i: usize| {
                let number = &raw mut numbers[i];
                if present >> i & 1 != 0 {
                    number
                } else {
                    null_mut()
                }
            };
            let places = [0, 1, 2, 3, 4].map(&mut place);
            let name_place = if present & 32 != 0 {
                name.as_mut_ptr()
            } else {
                null_mut()
            };
            let [a, b, c, d, e] = places;
            // SAFETY: the file has this size, and the others are valid or null.
            let result = unsafe { read(file.as_ptr(), size, a, b, c, d, e, name_place) };
            (result, numbers, name, console())
        };
        assert_eq!(
            run(LoadWAL_GetMetadata),
            run(c_LoadWAL_GetMetadata),
            "case {case}"
        );
    }
}

#[test]
fn names_match() {
    let mut rng = Rng(1008);
    let words = [
        "tga", "pcx", "TGA", "jpeg", "jpg", "a", ".", ".", "/", "\\", ":", "wal",
    ];
    for _ in 0..50_000 {
        let name: String = (0..rng.below(7)).map(|_| words[rng.below(12)]).collect();
        let name = CString::new(name).unwrap();
        let size = rng.below(20);
        let mut out = [[5 as c_char; 20]; 2];
        // SAFETY: C strings, and there is enough space.
        unsafe {
            c_Image_StripImageExtension(name.as_ptr(), out[0].as_mut_ptr(), size);
            Image_StripImageExtension(name.as_ptr(), out[1].as_mut_ptr(), size);
        }
        assert_eq!(out[1], out[0], "{name:?} in {size}");
    }
    console();
}

#[test]
fn copies_match() {
    let mut rng = Rng(1009);
    for case in 0..30_000 {
        let (width, height) = (rng.below(20), rng.below(12));
        let (w, h) = (width as c_int, height as c_int);
        let (inputs, outputs) = (1 + rng.below(4), 1 + rng.below(4));
        let input = rng.bytes(width * height * inputs);
        let mut indices = [0; 4].map(|_: c_int| rng.below(inputs) as c_int);
        if rng.below(3) == 0 {
            indices[rng.below(4)] = i32::MIN | rng.below(256) as c_int;
        }
        let [x, y, diagonal] = [(); 3].map(|()| rng.below(2) == 0);
        let (parts, new_parts) = (inputs as c_int, outputs as c_int);
        let mut out = [(); 2].map(|()| vec![3; width * height * outputs + 1]);
        let [c, rust] = out.each_mut().map(|out| out.as_mut_ptr());
        let (input, places) = (input.as_ptr(), indices.as_mut_ptr());
        // SAFETY: the images have these sizes.
        unsafe {
            c_Image_CopyMux(c, input, w, h, x, y, diagonal, new_parts, parts, places);
            Image_CopyMux(rust, input, w, h, x, y, diagonal, new_parts, parts, places);
        }
        assert_eq!(out[1], out[0], "case {case}");
    }
}

#[test]
fn changes_of_colors_match() {
    let mut rng = Rng(1010);
    type Change = unsafe extern "C" fn(*mut u8, *const u8, c_int);
    let changes: [[Change; 2]; 2] = [
        [
            c_Image_MakeLinearColorsFromsRGB,
            Image_MakeLinearColorsFromsRGB,
        ],
        [
            c_Image_MakesRGBColorsFromLinear_Lightmap,
            Image_MakesRGBColorsFromLinear_Lightmap,
        ],
    ];
    // Each possible value once.
    let all: Vec<u8> = (0..=255).flat_map(|i| [i; 4]).collect();
    for case in 0..5_000 {
        let count = if case == 0 { 256 } else { rng.below(50) };
        let input = if case == 0 {
            all.clone()
        } else {
            rng.bytes(4 * count)
        };
        let n = count as c_int;
        for versions in changes {
            let results = versions.map(|change| {
                let (mut out, mut same) = (vec![1; 4 * count + 1], input.clone());
                // SAFETY: the images have this size.
                unsafe {
                    change(out.as_mut_ptr(), input.as_ptr(), n);
                    let place = same.as_mut_ptr();
                    change(place, place, n);
                }
                assert_eq!(same, out[..4 * count]);
                out
            });
            assert_eq!(results[1], results[0]);
        }

        let tables: [Vec<u8>; 3] = [(); 3].map(|()| rng.bytes(256));
        let [r, g, b] = tables.each_ref().map(|table| table.as_ptr());
        let mut out = [(); 4].map(|()| input.clone());
        let [c, rust, c_same, rust_same] = out.each_mut().map(|out| out.as_mut_ptr());
        // SAFETY: there is one byte more for each pixel, and the tables have their size.
        unsafe {
            c_Image_GammaRemapRGB(input.as_ptr(), c, n, r, g, b);
            Image_GammaRemapRGB(input.as_ptr(), rust, n, r, g, b);
            c_Image_GammaRemapRGB(c_same, c_same, n, r, g, b);
            Image_GammaRemapRGB(rust_same, rust_same, n, r, g, b);
        }
        assert!(out.iter().all(|image| *image == out[0]));

        let colors: Vec<c_uint> = (0..256).map(|_| rng.bits() as u32).collect();
        let mut out = [(); 2].map(|()| vec![[0; 4]; count + 1]);
        let [c, rust] = out.each_mut().map(|out| out.as_mut_ptr().cast());
        // SAFETY: the images and the palette have these sizes.
        unsafe {
            c_Image_Copy8bitBGRA(input.as_ptr(), c, n, colors.as_ptr());
            Image_Copy8bitBGRA(input.as_ptr(), rust, n, colors.as_ptr());
        }
        assert_eq!(out[1], out[0]);
    }
}

#[test]
fn new_sizes_match() {
    let mut rng = Rng(1011);
    for case in 0..20_000 {
        let most = if case % 50 == 0 { 300 } else { 24 };
        let mut size = || 1 + rng.below(most);
        let ([w, h], [new_w, new_h]) = ([size(), size().max(2)], [size(), size()]);
        let input = image(&mut rng, w * h);
        let quality = rng.below(2) as c_int;
        let depth = 1 + (rng.below(50) / 49) as c_int;
        let mut out = [(); 2].map(|()| vec![[6; 4]; new_w * new_h + 1]);
        let [c, rust] = out.each_mut().map(|out| out.as_mut_ptr().cast());
        let input = input.as_ptr().cast();
        let [w, h, new_w, new_h] = [w, h, new_w, new_h].map(|size| size as c_int);
        // SAFETY: the images have these sizes.
        unsafe {
            c_Image_Resample32(input, w, h, depth, c, new_w, new_h, 1, quality);
            let printed = console();
            Image_Resample32(input, w, h, depth, rust, new_w, new_h, 1, quality);
            assert_eq!(console(), printed);
        }
        let first = out[0].iter().zip(&out[1]).position(|(c, rust)| c != rust);
        assert_eq!(
            first, None,
            "case {case}: {w}x{h} to {new_w}x{new_h}, {quality}"
        );
    }
}

#[test]
fn halves_match() {
    let mut rng = Rng(1012);
    for case in 0..30_000 {
        let size = [1 + rng.below(20) as c_int, 1 + rng.below(20) as c_int];
        let depth = 1 + (rng.below(20) / 19) as c_int;
        let wanted = [(); 3].map(|()| 1 + rng.below(12) as c_int);
        let wanted_depth = if rng.below(20) == 0 { wanted[2] } else { 1 };
        let input = image(&mut rng, (size[0] * size[1]) as usize);
        let in_place = rng.below(2) == 0;
        let run = |halve: unsafe extern "C" fn(_, _, _, _, _, _, _, _)| {
            let [mut width, mut height, mut depth] = [size[0], size[1], depth];
            let (mut image, mut out) = (input.clone(), vec![[2; 4]; input.len()]);
            let place = image.as_mut_ptr();
            let target = if in_place { place } else { out.as_mut_ptr() };
            // SAFETY: the images have these sizes.
            unsafe {
                halve(
                    place.cast_const().cast(),
                    target.cast::<u8>(),
                    &raw mut width,
                    &raw mut height,
                    &raw mut depth,
                    wanted[0],
                    wanted[1],
                    wanted_depth,
                );
            }
            (image, out, [width, height, depth], console())
        };
        assert!(
            run(Image_MipReduce32) == run(c_Image_MipReduce32),
            "case {case}: {size:?}"
        );
    }
}

#[test]
fn directions_match() {
    let mut rng = Rng(1013);
    for case in 0..20_000 {
        let (width, height) = (1 + rng.below(20), 1 + rng.below(12));
        let mut input = image(&mut rng, width * height);
        if case % 3 == 0 {
            // Flat parts, too.
            input
                .iter_mut()
                .for_each(|pixel| *pixel = [pixel[0] / 128 * 9; 4]);
        }
        let scale = [4.0, 1.0, 0.01, 1000.0, -2.0, (rng.signed() * 20.0) as f32][rng.below(6)];
        let mut out = [(); 2].map(|()| vec![[5; 4]; width * height + 1]);
        let [c, rust] = out.each_mut().map(|out| out.as_mut_ptr().cast());
        let (input, w, h) = (input.as_ptr().cast(), width as c_int, height as c_int);
        // SAFETY: the images have these sizes.
        unsafe {
            c_Image_HeightmapToNormalmap_BGRA(input, c, w, h, 0, scale);
            Image_HeightmapToNormalmap_BGRA(input, rust, w, h, 0, scale);
        }
        assert_eq!(out[1], out[0], "case {case}, {scale}");
    }
}

#[test]
fn written_files_match() {
    let mut rng = Rng(1014);
    for _ in 0..10_000 {
        let (width, height) = (1 + rng.below(20), 1 + rng.below(12));
        let mut pixels = image(&mut rng, width * height);
        if rng.below(2) == 0 {
            pixels.iter_mut().for_each(|pixel| pixel[3] = 255);
            if rng.below(4) == 0 {
                pixels[rng.below(width * height)][3] = 254;
            }
        }
        let (w, h) = (width as c_int, height as c_int);
        let name = [c"image.tga", c"x"][rng.below(2)].as_ptr();
        let data = pixels.as_ptr().cast();
        // SAFETY: C strings, and the image has this size.
        unsafe {
            let c = c_Image_WriteTGABGRA(name, w, h, data);
            let printed = console();
            assert_eq!(Image_WriteTGABGRA(name, w, h, data), c);
            assert_eq!(console(), printed);
            let c = c_Image_WriteTGABGR_preflipped(name, w, h, data);
            let printed = console();
            assert_eq!(Image_WriteTGABGR_preflipped(name, w, h, data), c);
            assert_eq!(console(), printed);
        }
    }
}

#[test]
fn the_image_for_missing_ones_matches() {
    let _lock = lock();
    // SAFETY: no conditions.
    let c = take(unsafe { c_Image_GenerateNoTexture() }, [16; 2]);
    assert_eq!(take(Image_GenerateNoTexture(), [16; 2]), c);
    assert_eq!(sizes(), [[16; 2]; 2]);
}

#[test]
fn the_largest_sizes_match() {
    let _lock = lock();
    set_images(0, 0, 0, c"");
    let mut loaded = 0;
    for size in [4095_usize, 4096, 4097, 32767, 32768, 32769] {
        for [width, height] in [[size, 1], [1, size]] {
            let pixels: Vec<u8> = (0..size).map(|i| (i % 191) as u8).collect();
            let mut tga = tga_header(width as u16, height as u16);
            (tga[2], tga[16]) = (3, 8);
            tga.extend(&pixels);
            let mut pcx = vec![10, 5, 1, 8, 0, 0, 0, 0];
            pcx.extend(((width - 1) as u16).to_le_bytes());
            pcx.extend(((height - 1) as u16).to_le_bytes());
            pcx.resize(128, 0);
            pcx.extend(&pixels);
            pcx.extend([7; 768]);
            let numbers = [width, height].map(|number| (number as i32).to_le_bytes());
            let mut lmp = numbers.concat();
            lmp.extend(&pixels);
            let mut wal = vec![0; 100];
            wal[32..40].copy_from_slice(&numbers.concat());
            wal[40] = 100;
            wal.extend(&pixels);

            let (length, w, h) = (pcx.len() as c_int, width as c_int, height as c_int);
            let mut skins = [(); 2].map(|()| vec![9; size]);
            let [c, rust] = skins.each_mut().map(|skin| skin.as_mut_ptr());
            // SAFETY: the file and the pictures have these sizes.
            unsafe {
                let c = c_LoadPCX_QWSkin(pcx.as_ptr(), length, c, w, h);
                assert_eq!(c, size <= 4096);
                assert_eq!(LoadPCX_QWSkin(pcx.as_ptr(), length, rust, w, h), c);
            }
            assert_eq!(skins[1], skins[0]);

            for (path, file) in [
                (c"b.tga", tga),
                (c"b.pcx", pcx),
                (c"b.lmp", lmp),
                (c"textures/b.wal", wal),
            ] {
                with_files(&[(path, Some(&file[..]))], || {
                    let run = |load: unsafe extern "C" fn(_, _, _, _, _) -> *mut Pixel, version| {
                        set_images(0, 0, 0, c"");
                        reset_sizes();
                        // SAFETY: a C string.
                        let image = unsafe { load(path.as_ptr(), false, false, false, null_mut()) };
                        let sizes = || sizes()[version];
                        (take(image, sizes()), sizes(), console())
                    };
                    let c = run(c_loadimagepixelsbgra, 0);
                    assert!(
                        run(loadimagepixelsbgra, 1) == c,
                        "{path:?}, {width}x{height}"
                    );
                    assert_eq!(c.0.is_some(), size <= 32768);
                    loaded += usize::from(c.0.is_some());
                });
            }
        }
    }
    assert_eq!(loaded, 40);
}

#[test]
fn large_steps_match() {
    let mut rng = Rng(1015);
    for case in 0..1_500 {
        let mut sizes = [2 + rng.below(8000), 2 + rng.below(3)];
        let mut new = [1 + rng.below(700), 1 + rng.below(4)];
        if rng.below(2) == 0 {
            sizes.reverse();
            new.reverse();
        }
        let ([w, h], [new_w, new_h]) = (sizes, new);
        let input = image(&mut rng, w * h);
        let quality = rng.below(4).min(1) as c_int;
        let mut out = [(); 2].map(|()| vec![[6; 4]; new_w * new_h + 1]);
        let [c, rust] = out.each_mut().map(|out| out.as_mut_ptr().cast());
        let input = input.as_ptr().cast();
        let [w, h, new_w, new_h] = [w, h, new_w, new_h].map(|size| size as c_int);
        // SAFETY: the images have these sizes.
        unsafe {
            c_Image_Resample32(input, w, h, 1, c, new_w, new_h, 1, quality);
            Image_Resample32(input, w, h, 1, rust, new_w, new_h, 1, quality);
        }
        assert!(
            out[0] == out[1],
            "case {case}: {w}x{h} to {new_w}x{new_h}, {quality}"
        );
    }
}
