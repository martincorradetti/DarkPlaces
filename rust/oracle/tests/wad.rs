//! `wad.c` against its Rust replacement, with complete and damaged files.

use std::ffi::{CStr, CString, c_int};
use std::ptr::null_mut;
use std::sync::{Mutex, MutexGuard, PoisonError};

use dp_ffi::com_msg::{MSG_InitReadBuffer, Message};
use dp_ffi::wad::*;
use dp_oracle::com_ents4::oracle_allocations;
use dp_oracle::com_msg::oracle_message_state;
use dp_oracle::{Rng, console, files::with_files, wad::*};

/// The loaded files are the same for all threads.
static FILES: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    FILES.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Names of entries. Some only differ in case, and all fit with a zero at the end.
const NAMES: [&[u8]; 10] = [
    b"conchars",
    b"CONCHARS",
    b"m_main",
    b"{fence",
    b"{FENCE",
    b"wall1",
    b"\xc4rger",
    b"[@Z`az{",
    b"exactly15letter",
    b"",
];

fn random_name(rng: &mut Rng) -> &'static [u8] {
    NAMES[rng.below(NAMES.len())]
}

/// An entry for the list.
#[derive(Clone, Copy, Debug)]
struct Entry {
    position: i32,
    stored: i32,
    size: i32,
    name: [u8; 16],
}

impl Entry {
    fn new(name: &[u8], position: usize, size: usize) -> Self {
        let mut full = [0; 16];
        full[..name.len()].copy_from_slice(name);
        // Whatever is behind the end of the name doesn't count.
        if name.len() < 14 {
            full[14] = b'X';
        }
        Self {
            position: position as i32,
            stored: size as i32,
            size: size as i32,
            name: full,
        }
    }

    fn bytes(self) -> Vec<u8> {
        let numbers = [self.position, self.stored, self.size, 0x4400];
        [numbers.map(i32::to_le_bytes).as_flattened(), &self.name].concat()
    }
}

fn header(id: &[u8; 4], count: i32, table: i32) -> Vec<u8> {
    [&id[..], &count.to_le_bytes(), &table.to_le_bytes()].concat()
}

/// A file with the entries at the end.
fn build(id: &[u8; 4], data: &[u8], entries: &[Entry]) -> Vec<u8> {
    let mut file = header(id, entries.len() as i32, 12 + data.len() as i32);
    file.extend(data);
    for entry in entries {
        file.extend(entry.bytes());
    }
    file
}

/// A texture as in Half-Life, with four sizes and a palette.
fn texture(rng: &mut Rng, name: &[u8], width: i32, height: i32) -> Vec<u8> {
    let mut texture = Entry::new(name, 0, 0).name.to_vec();
    let mut position = 40;
    let mut numbers = vec![width, height];
    for divisor in [1, 2, 4, 8] {
        numbers.push(position);
        position += width / divisor * height / divisor;
    }
    texture.extend(numbers.iter().flat_map(|n| n.to_le_bytes()));
    let mut pixels = rng.bytes(position as usize - 40 + 2 + 768);
    for pixel in pixels.iter_mut().step_by(7) {
        *pixel = 255;
    }
    texture.extend(pixels);
    texture
}

const SIZES: [i32; 9] = [0, 1, 7, 8, 13, 16, 24, 64, 100];

/// An image, or `None` if there is none, and its size.
type Taken = (Option<Vec<u32>>, [c_int; 2]);

/// The image that a function returned.
///
/// # Safety
///
/// `image` must be the last one that was loaded, and is freed.
unsafe fn take(image: *mut u32) -> Taken {
    // SAFETY: the caller guarantees this.
    unsafe {
        let size = [image_width, image_height];
        if image.is_null() {
            return (None, size);
        }
        let pixels = std::slice::from_raw_parts(image, (size[0] * size[1]) as usize).to_vec();
        _Mem_Free(image.cast(), c"".as_ptr(), 0);
        (Some(pixels), size)
    }
}

fn unload() {
    // SAFETY: the caller has the lock, and nothing is in use.
    unsafe {
        c_W_UnloadAll();
        W_UnloadAll();
        assert_eq!(oracle_open_files(), 0);
    }
}

#[test]
fn pictures_match() {
    let _lock = lock();
    unload();
    let mut rng = Rng(51);
    let (mut found, mut cut, mut outside) = (0, 0, 0);
    for case in 0..5_000 {
        let data = rng.bytes(rng.0 as usize % 500);
        let end = 12 + data.len();
        let entries: Vec<_> = (0..rng.below(12))
            .map(|_| {
                let position = 12 + rng.below(data.len() + 1);
                let size = rng.below(end - position + 1);
                let mut entry = Entry::new(random_name(&mut rng), position, size);
                match rng.below(12) {
                    // Any size is possible. C returns it, and doesn't read there.
                    0 => entry.size = rng.bits() as i32,
                    1 => entry.position = rng.bits() as i32 >> rng.below(20),
                    2 => entry.stored = rng.bits() as i32,
                    _ => {}
                }
                entry
            })
            .collect();
        let mut file = build(b"WAD2", &data, &entries);
        match rng.below(20) {
            0 => file[3] = b'3',
            1 => file.truncate(rng.below(4)),
            // A negative number of entries is like none.
            2 => file[4..8].copy_from_slice(&(-1_i32).to_le_bytes()),
            _ => {}
        }
        let file = (rng.below(20) > 0).then_some(&file[..]);
        with_files(&[(c"gfx.wad", file)], || {
            for step in 0..15 {
                let name = random_name(&mut rng);
                let long = [name, b"\0rest"].concat();
                let name = CStr::from_bytes_until_nul(&long).unwrap();
                let mut sizes = [-77; 2];
                // SAFETY: C strings, and a file with a complete list.
                let [c, rust] = unsafe {
                    let c = c_W_GetLumpName(name.as_ptr(), &mut sizes[0]);
                    let printed = console();
                    let rust = W_GetLumpName(name.as_ptr(), &mut sizes[1]);
                    assert_eq!(console(), printed, "case {case} step {step}");
                    // The size isn't always wanted.
                    assert_eq!(W_GetLumpName(name.as_ptr(), null_mut()), rust);
                    console();
                    [c, rust]
                };
                if c.is_null() {
                    assert!(rust.is_null(), "case {case} {name:?}");
                    assert_eq!(sizes, [-77; 2]);
                    continue;
                }
                let file = file.unwrap();
                // Which entry it has to be, by its place in the file.
                let clean = |name: &[u8]| name.to_ascii_lowercase();
                let entry = entries
                    .iter()
                    .find(|e| {
                        let end = e.name.iter().position(|&c| c == 0).unwrap();
                        clean(&e.name[..end]) == clean(name.to_bytes())
                    })
                    .unwrap();
                assert_eq!(sizes[0], i64::from(entry.size));
                let position = usize::try_from(entry.position).ok();
                let Some(rest) = position.and_then(|p| file.get(p..)) else {
                    assert!(rust.is_null(), "case {case} {name:?}");
                    outside += 1;
                    continue;
                };
                let left = rest.len() as i64;
                assert_eq!(sizes[1], sizes[0].min(left), "case {case} {name:?}");
                found += 1;
                cut += usize::from(sizes[0] > left);
                let size = usize::try_from(sizes[1]).unwrap_or(0);
                // SAFETY: Rust guarantees this size.
                let read = unsafe { std::slice::from_raw_parts(rust, size) };
                if sizes[0] == sizes[1] && position.unwrap() + size <= end {
                    // SAFETY: inside of the file.
                    let c = unsafe { std::slice::from_raw_parts(c, size) };
                    assert_eq!(read, c);
                }
                assert_eq!(read, &rest[..size]);
            }
        });
        unload();
    }
    unload();
    assert!(
        found > 20_000 && cut > 300 && outside > 300,
        "{found} {cut} {outside}"
    );
}

#[test]
fn textures_match() {
    let _lock = lock();
    unload();
    let mut rng = Rng(52);
    let (mut images, mut corrupt, mut messages) = (0, 0, 0);
    for case in 0..3_000 {
        for _ in 0..1 + rng.below(3) {
            let mut data = Vec::new();
            let mut entries = Vec::new();
            for _ in 0..1 + rng.below(6) {
                let name = random_name(&mut rng);
                let [width, height] = [0; 2].map(|_| SIZES[rng.below(SIZES.len())]);
                let mut texture = texture(&mut rng, name, width, height);
                let mut entry = Entry::new(name, 12 + data.len(), texture.len());
                match rng.below(16) {
                    // Something wrong with one of the numbers in the texture.
                    0 => texture[16 + rng.below(24)] ^= 1 << rng.below(3),
                    1 => entry.position = -1,
                    2 => entry.position = 1_000_000,
                    // Not enough, for different reasons.
                    3 => entry.stored = 1_000_000,
                    4 => entry.size -= 1,
                    5 => entry.stored = rng.below(entry.stored as usize) as i32,
                    6 => entry.stored = 0,
                    _ => {}
                }
                // C would write out of bounds otherwise.
                entry.size = entry.size.min(entry.stored);
                data.extend(texture);
                entries.push(entry);
            }
            let mut file = build(b"WAD3", &data, &entries);
            match rng.below(16) {
                0 => file[rng.below(4)] ^= 1,
                1 => file.truncate(rng.below(12)),
                2 => file.truncate(12 + rng.below(file.len() - 12)),
                3 => {
                    let count = [0, -1, 65_537, 65_536, i32::MIN, i32::MAX][rng.below(6)];
                    file[4..8].copy_from_slice(&i32::to_le_bytes(count));
                }
                4 => {
                    let table = [-1, i32::MIN, i32::MAX, file.len() as i32 + 1][rng.below(4)];
                    file[8..12].copy_from_slice(&table.to_le_bytes());
                }
                _ => {}
            }
            let mut name = *b"smoke.wad\0";
            let path = CStr::from_bytes_until_nul(&name).unwrap().to_owned();
            let exists = rng.below(10) > 0;
            let complain = rng.below(2) as c_int;
            // The files stay open. So does their data, in this test.
            let file: &'static [u8] = file.leak();
            with_files(&[(&path, exists.then_some(file))], || {
                // SAFETY: a C string.
                unsafe {
                    let open = oracle_open_files();
                    c_W_LoadTextureWadFile(name.as_mut_ptr().cast(), complain);
                    let opened = oracle_open_files() - open;
                    let printed = console();
                    W_LoadTextureWadFile(name.as_mut_ptr().cast(), complain);
                    assert_eq!(oracle_open_files(), open + 2 * opened, "case {case}");
                    assert_eq!(console(), printed, "case {case}");
                    messages += usize::from(printed.windows(2).any(|p| p == b"^1"));
                }
            });
        }
        for step in 0..12 {
            let mut name = [random_name(&mut rng), b"\0more"].concat();
            // SAFETY: a C string, and each image is taken before the next one is made.
            unsafe {
                image_width = 77;
                image_height = 78;
                let c = take(c_W_GetTextureBGRA(name.as_mut_ptr().cast()));
                let printed = console();
                image_width = 77;
                image_height = 78;
                let before = oracle_allocations();
                let rust = take(W_GetTextureBGRA(name.as_mut_ptr().cast()));
                assert_eq!(console(), printed, "case {case} step {step}");
                assert_eq!(rust.1, c.1, "case {case} step {step}");
                assert!(rust.0 == c.0, "case {case} step {step}: pixels");
                assert_eq!(oracle_allocations(), before);
                images += usize::from(c.0.is_some());
                corrupt += usize::from(!printed.is_empty());
            }
        }
        if rng.below(3) > 0 {
            unload();
        }
    }
    unload();
    assert!(
        images > 5_000 && corrupt > 1_000 && messages > 1_000,
        "{images} {corrupt} {messages}"
    );
}

/// Converts a texture with one of the versions. Also returns the state of the buffer.
fn convert(
    function: unsafe extern "C" fn(*mut Buffer) -> *mut u32,
    texture: &mut [u8],
) -> (Taken, [c_int; 5]) {
    let mut buffer = std::mem::MaybeUninit::<Message>::uninit();
    let buffer = buffer.as_mut_ptr();
    let mut state = [0; 5];
    // SAFETY: the data exists until the end, and both structures are `sizebuf_t`.
    unsafe {
        MSG_InitReadBuffer(buffer, texture.as_mut_ptr(), texture.len() as c_int);
        let image = take(function(buffer.cast()));
        oracle_message_state(buffer, &mut state);
        (image, state)
    }
}

#[test]
fn converted_textures_match() {
    let _lock = lock();
    let mut rng = Rng(53);
    let mut images = 0;
    for case in 0..20_000 {
        let [mut width, height] = [0; 2].map(|_| SIZES[rng.below(SIZES.len())]);
        if rng.below(500) == 0 {
            width = [4095, 4096, 4097, 4104][rng.below(4)];
        }
        let name = random_name(&mut rng);
        let mut texture = texture(&mut rng, name, width, height);
        match rng.below(8) {
            // Exactly one byte too few, or a random part.
            0 => _ = texture.pop(),
            1 => texture.truncate(rng.below(60)),
            2 => {
                // Numbers for which C doesn't calculate with too large ones.
                let number = 16 + 4 * rng.below(6);
                let value = [-1, -8, 0, 39, 41, 4097, 5000, 32_768][rng.below(8)];
                texture[number..number + 4].copy_from_slice(&i32::to_le_bytes(value));
            }
            3 => texture.extend(rng.bytes(9)),
            _ => {}
        }
        let c = convert(c_W_ConvertWAD3TextureBGRA, &mut texture);
        let rust = convert(W_ConvertWAD3TextureBGRA, &mut texture);
        assert_eq!((rust.0.1, rust.1), (c.0.1, c.1), "case {case}");
        assert!(rust.0.0 == c.0.0, "case {case}: pixels");
        images += usize::from(c.0.0.is_some());
    }
    assert!(images > 8_000, "{images}");
}

/// Files that C would read or write out of bounds for. Nothing here may do that, and
/// everything that is returned has to be readable.
#[test]
fn damaged_files_are_safe() {
    let _lock = lock();
    unload();
    let mut rng = Rng(54);
    let mut found = 0;
    let mut check = |rng: &mut Rng, pictures: &[u8], textures: &[u8]| {
        let files = [(c"gfx.wad", Some(pictures)), (c"smoke.wad", Some(textures))];
        with_files(&files, || {
            // SAFETY: C strings, and everything is unloaded before the files are gone.
            unsafe {
                W_LoadTextureWadFile(c"smoke.wad".as_ptr().cast_mut(), 1);
                for _ in 0..4 {
                    let name = CString::new(random_name(rng)).unwrap();
                    let mut size = 0;
                    let data = W_GetLumpName(name.as_ptr(), &mut size);
                    if !data.is_null() {
                        let size = usize::try_from(size).unwrap_or(0);
                        let data = std::slice::from_raw_parts(data, size);
                        assert!(size == 0 || pictures.windows(size).any(|part| part == data));
                        found += 1;
                    }
                    let image = W_GetTextureBGRA(name.as_ptr().cast_mut());
                    found += usize::from(take(image).0.is_some());
                }
                W_UnloadAll();
                assert_eq!(oracle_open_files(), 0);
            }
        });
        console();
    };
    for _ in 0..20_000 {
        let mut entries = Vec::new();
        let mut data = Vec::new();
        for _ in 0..3 {
            let name = random_name(&mut rng);
            let texture = texture(&mut rng, name, 8, 8);
            entries.push(Entry::new(name, 12 + data.len(), texture.len()));
            data.extend(texture);
        }
        let mut files = [b"WAD2", b"WAD3"].map(|id| build(id, &data, &entries));
        for file in &mut files {
            let table = file.len() - 3 * 32;
            for _ in 0..rng.below(4) {
                // In the header, the list or one of the textures.
                let place = match rng.below(3) {
                    0 => 4 + 4 * rng.below(2),
                    1 => table + 4 * rng.below(3 * 8),
                    _ => 12 + 850 * rng.below(3) + 4 * rng.below(12),
                };
                let value = match rng.below(4) {
                    0 => rng.bits() as i32,
                    1 => rng.below(file.len() + 40) as i32,
                    2 => [i32::MIN, -1, 0, 1, i32::MAX][rng.below(5)],
                    _ => {
                        i32::from_le_bytes(*file[place..].first_chunk().unwrap())
                            ^ (1 << rng.below(32))
                    }
                };
                file[place..place + 4].copy_from_slice(&value.to_le_bytes());
            }
            if rng.below(4) == 0 {
                file.truncate(rng.below(file.len()));
            }
        }
        check(&mut rng, &files[0], &files[1]);
    }
    assert!(found > 20_000, "{found}");
}

/// In C it depends on what is in memory after them.
#[test]
fn names_without_an_end_are_not_found() {
    let _lock = lock();
    unload();
    let mut rng = Rng(55);
    let name = b"sixteen_letters_";
    let data = texture(&mut rng, name, 8, 8);
    let entry = Entry::new(name, 12, data.len());
    let [pictures, textures] = [b"WAD2", b"WAD3"].map(|id| build(id, &data, &[entry]));
    let files = [
        (c"gfx.wad", Some(&pictures[..])),
        (c"smoke.wad", Some(&textures[..])),
    ];
    with_files(&files, || {
        // SAFETY: C strings, and everything is unloaded before the files are gone.
        unsafe {
            W_LoadTextureWadFile(c"smoke.wad".as_ptr().cast_mut(), 1);
            for name in [
                c"sixteen_letters_",
                c"sixteen_letters_and",
                c"sixteen_letters",
            ] {
                assert!(W_GetLumpName(name.as_ptr(), null_mut()).is_null());
                assert!(W_GetTextureBGRA(name.as_ptr().cast_mut()).is_null());
            }
        }
        unload();
    });
}
