//! Replaces `wad.c`; declared in `wad.h`.
//!
//! `gfx.wad` stays in memory once it was needed. Texture files stay open, and only
//! their lists of entries are in memory.

use core::cell::UnsafeCell;
use core::ffi::{c_char, c_int};
use core::ptr;

use dp_image::palette::Bgra;
use dp_image::wad::{self, Entry, Header, Name, Pictures, TextureHeader};

use crate::engine;
use crate::file::{Contents, OpenFile, tempmempool};
use crate::raw::{Bytes, slice};

unsafe extern "C" {
    /// The size of the last image that was loaded.
    static mut image_width: c_int;
    static mut image_height: c_int;
}

/// `sizebuf_t`, a file or message in memory.
#[repr(C)]
pub struct Buffer {
    may_overflow: bool,
    overflowed: bool,
    data: *mut u8,
    capacity: c_int,
    size: c_int,
    position: c_int,
    bad_read: bool,
}

/// A file with textures.
struct Textures {
    file: OpenFile,
    entries: Vec<Entry>,
}

/// The files that were loaded.
struct Loaded {
    pictures: Option<Pictures>,
    textures: Vec<Textures>,
}

struct State(UnsafeCell<Loaded>);

// SAFETY: only the main thread loads images, and none of the functions here calls
// something that comes back to them.
unsafe impl Sync for State {}

static STATE: State = State(UnsafeCell::new(Loaded {
    pictures: None,
    textures: Vec::new(),
}));

/// A name from C, prepared for a search.
///
/// # Safety
///
/// `name` must be a C string, or have at least 16 characters.
unsafe fn clean(name: *const c_char) -> Name {
    // SAFETY: the caller guarantees this. The function reads no further.
    wad::clean(unsafe { Bytes::new(name) }.take(size_of::<Name>()))
}

/// Closes all files, so that they are loaded again when they are needed.
///
/// # Safety
///
/// Only the main thread may call this. Nothing from [`W_GetLumpName`] may be in use.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn W_UnloadAll() {
    // SAFETY: the caller guarantees this.
    let loaded = unsafe { &mut *STATE.0.get() };
    loaded.pictures = None;
    loaded.textures = Vec::new();
}

/// Finds a picture in `gfx.wad`, and loads this file first if necessary. Returns null
/// if there is none. The picture belongs to this file, and is valid until
/// [`W_UnloadAll`].
///
/// # Safety
///
/// Only the main thread may call this. `name` must be a C string, and
/// `returnfilesize` writable or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn W_GetLumpName(name: *const c_char, returnfilesize: *mut i64) -> *const u8 {
    // SAFETY: the caller guarantees this.
    unsafe {
        let name = clean(name);
        let pictures = &mut (*STATE.0.get()).pictures;
        if pictures.is_none() {
            *pictures = load_pictures();
        }
        let Some((data, size)) = pictures.as_ref().and_then(|file| file.find(&name)) else {
            return ptr::null();
        };
        if !returnfilesize.is_null() {
            *returnfilesize = size;
        }
        data.as_ptr()
    }
}

fn load_pictures() -> Option<Pictures> {
    // SAFETY: a C string.
    let file = unsafe { Contents::load(c"gfx.wad".as_ptr()) }?;
    let pictures = Pictures::new(file.bytes().to_vec());
    if pictures.is_none() {
        // SAFETY: a C string.
        unsafe { engine::Con_Print(c"gfx.wad doesn't have WAD2 id\n".as_ptr()) };
    }
    pictures
}

/// Opens a file with textures from Half-Life. All files that were opened are searched,
/// in the same order.
///
/// # Safety
///
/// Only the main thread may call this. `filename` must be a C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn W_LoadTextureWadFile(filename: *mut c_char, complain: c_int) {
    // SAFETY: the caller guarantees this.
    let Some(file) = (unsafe { OpenFile::open(filename) }) else {
        if complain != 0 {
            // SAFETY: the format fits the argument.
            unsafe {
                engine::Con_Printf(
                    c"^1W_LoadTextureWadFile: couldn't find %s\n".as_ptr(),
                    filename,
                );
            }
        }
        return;
    };
    // SAFETY: the caller guarantees both.
    unsafe {
        if let Some(textures) = open_textures(file, filename) {
            (*STATE.0.get()).textures.push(textures);
        }
    }
}

/// Reads the list of entries. Prints a message if something is wrong.
///
/// # Safety
///
/// `filename` must be a C string.
unsafe fn open_textures(mut file: OpenFile, filename: *const c_char) -> Option<Textures> {
    let fail = |message| {
        // SAFETY: only C strings without a format.
        unsafe { engine::Con_Print(message) };
        None
    };

    let mut start = [0; Header::SIZE];
    if !file.read_exact(&mut start) {
        return fail(c"^1W_LoadTextureWadFile: unable to read wad header\n".as_ptr());
    }
    if !start.starts_with(b"WAD3") {
        // SAFETY: the format fits the argument.
        unsafe {
            engine::Con_Printf(
                c"^1W_LoadTextureWadFile: Wad file %s doesn't have WAD3 id\n".as_ptr(),
                filename,
            );
        }
        return None;
    }
    let Header { count, table } = Header::read(&start)?;
    if !(1..=65_536).contains(&count) {
        // SAFETY: the format fits the argument.
        unsafe {
            engine::Con_Printf(
                c"^1W_LoadTextureWadFile: invalid number of lumps (%i)\n".as_ptr(),
                count,
            );
        }
        return None;
    }
    if !file.seek(table.into()) {
        return fail(c"^1W_LoadTextureWadFile: unable to seek to lump table\n".as_ptr());
    }
    let mut table = vec![0; count as usize * Entry::SIZE];
    if !file.read_exact(&mut table) {
        return fail(c"^1W_LoadTextureWadFile: unable to read lump table\n".as_ptr());
    }
    Some(Textures {
        file,
        entries: Entry::read_all(&table),
    })
}

/// Makes an image out of a texture from Half-Life, and stores its size in
/// `image_width` and `image_height`. The result has to be freed by the caller. It is
/// null if the texture is damaged; the stored size is meaningless then.
fn convert(texture: &[u8]) -> *mut Bgra {
    let header = TextureHeader::read(texture);
    // SAFETY: only the main thread loads images.
    unsafe {
        image_width = header.width;
        image_height = header.height;
    }
    let Some(image) = header.image(texture).filter(|image| !image.is_empty()) else {
        return ptr::null_mut();
    };
    // SAFETY: there is one element for each pixel, and the memory is suitably aligned.
    unsafe {
        let size = image.len() * size_of::<Bgra>();
        let out: *mut Bgra = engine::allocate(tempmempool, size, c"wad.rs", line!()).cast();
        for (i, color) in image.colors().enumerate() {
            out.add(i).write(color);
        }
        out
    }
}

/// Makes an image out of a texture from Half-Life, as [`convert`] does.
///
/// # Safety
///
/// Only the main thread may call this. `sb` must be a complete buffer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn W_ConvertWAD3TextureBGRA(sb: *mut Buffer) -> *mut Bgra {
    // SAFETY: the caller guarantees this.
    unsafe {
        let length = usize::try_from((*sb).size).unwrap_or(0);
        // Where C stops: it reads 16 single bytes, and then numbers while there are any.
        (*sb).position = if length < 16 {
            length as c_int
        } else {
            (length & !3).min(TextureHeader::SIZE) as c_int
        };
        (*sb).bad_read = length < TextureHeader::SIZE;
        convert(slice((*sb).data, length))
    }
}

/// Finds a texture in the files from [`W_LoadTextureWadFile`], and makes an image out
/// of it, as [`convert`] does.
///
/// # Safety
///
/// Only the main thread may call this. `name` must be a C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn W_GetTextureBGRA(name: *mut c_char) -> *mut Bgra {
    // SAFETY: the caller guarantees this.
    let (name, loaded) = unsafe { (clean(name), &mut *STATE.0.get()) };
    let found = loaded.textures.iter_mut().find_map(|textures| {
        let entry = *wad::find(&textures.entries, &name)?;
        Some((&mut textures.file, entry))
    });
    let Some((file, entry)) = found else {
        // SAFETY: only the main thread loads images.
        unsafe {
            image_width = 0;
            image_height = 0;
        }
        return ptr::null_mut();
    };
    match read_texture(file, entry) {
        // This doesn't count as an image, so its size isn't stored.
        Some(texture) if texture.is_empty() => ptr::null_mut(),
        Some(texture) => convert(&texture),
        None => {
            // SAFETY: a C string.
            unsafe { engine::Con_Print(c"W_GetTexture: corrupt WAD3 file\n".as_ptr()) };
            ptr::null_mut()
        }
    }
}

/// Reads an entry of a file. `None` if it isn't completely in there.
fn read_texture(file: &mut OpenFile, entry: Entry) -> Option<Vec<u8>> {
    if !file.seek(entry.position.into()) {
        return None;
    }
    // This doesn't believe the entry before it asks for memory. As in C, an impossible
    // size is fine if it is too large or negative.
    let left = file.size() - i64::from(entry.position);
    let stored = usize::try_from(entry.stored).ok()?;
    if i64::from(entry.stored) > left || (entry.size as u32) < stored as u32 {
        return None;
    }
    let mut texture = vec![0; stored];
    file.read_exact(&mut texture).then_some(texture)
}
