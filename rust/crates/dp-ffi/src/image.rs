//! Replaces `image.c`; declared in `image.h`.
//!
//! Images that are given to C code belong to the pool for temporary memory, and are freed there.
//! Until then, [`Pixels`] owns them.

use core::cell::{Cell, UnsafeCell};
use core::ffi::{CStr, c_char, c_int, c_uint, c_void};
use core::mem::ManuallyDrop;
use core::ptr::{self, NonNull};
use core::slice;
use std::ffi::CString;

use dp_image::built_in::{self, BuiltIn};
use dp_image::indexed::{self, Picture, Wal};
use dp_image::palette::Bgra;
use dp_image::pixels::{self, Pixel, Source, Turn};
use dp_image::resize::{self, Half};
use dp_image::{edges, pcx, tga};

use crate::engine::{self, Con_DPrintf, Con_Print, Con_Printf, Setting};
use crate::file::{Contents, tempmempool};
use crate::raw;

/// A number that C code can read and change.
#[repr(transparent)]
pub struct Number(UnsafeCell<c_int>);

// SAFETY: only the main thread loads images.
unsafe impl Sync for Number {}

impl Number {
    fn set(&self, value: c_int) {
        // SAFETY: always valid, and see above.
        unsafe { *self.0.get() = value };
    }

    /// Its value.
    pub fn get(&self) -> c_int {
        // SAFETY: as above.
        unsafe { *self.0.get() }
    }
}

/// The width of the image that was loaded last.
#[unsafe(no_mangle)]
pub static image_width: Number = Number(UnsafeCell::new(0));
/// The height of the image that was loaded last.
#[unsafe(no_mangle)]
pub static image_height: Number = Number(UnsafeCell::new(0));

fn set_size(width: c_int, height: c_int) {
    image_width.set(width);
    image_height.set(height);
}

/// `fssearch_t`: the files that match a pattern.
#[repr(C)]
struct Found {
    count: c_int,
    names: *mut *mut c_char,
    buffer: *mut c_char,
}

/// Reads an image from a file in memory, stores its size in [`image_width`] and [`image_height`],
/// and returns it, or null. The last one is how many times its size should be halved, and what is
/// left of that.
type Load = unsafe extern "C" fn(file: *const u8, size: c_int, level: *mut c_int) -> *mut Pixel;

unsafe extern "C" {
    fn PNG_LoadImage_BGRA(file: *const u8, size: c_int, level: *mut c_int) -> *mut Pixel;
    fn JPEG_LoadImage_BGRA(file: *const u8, size: c_int, level: *mut c_int) -> *mut Pixel;
    /// Finds a picture in `gfx.wad`, which stays there. The size isn't always set if this returns
    /// null.
    fn W_GetLumpName(name: *const c_char, size: *mut i64) -> *const u8;
    /// Creates a texture for the renderer. The last one is for images without their own colors.
    fn R_LoadTexture2D(
        pool: *mut c_void,
        name: *const c_char,
        width: c_int,
        height: c_int,
        data: *const u8,
        kind: c_int,
        flags: c_int,
        level: c_int,
        palette: *const c_void,
    ) -> *mut c_void;
    /// How many times the size of such a texture should be halved.
    fn R_PicmipForFlags(flags: c_int) -> c_int;
    /// Tells the server that this client still exists.
    fn CL_KeepaliveMessage(read_messages: bool);
    /// Writes to a file of its own, in the manner of `printf`.
    fn Log_Printf(file: *const c_char, format: *const c_char, ...);
    /// Replaces what other systems don't allow in names of files.
    fn FS_SanitizePath(path: *mut c_char);
    /// Where a file is, or null if it doesn't exist.
    fn FS_FileExists(path: *const c_char) -> *const c_char;
    /// What is behind the last point of a name, or an empty text.
    fn FS_FileExtension(path: *const c_char) -> *const c_char;
    fn FS_StripExtension(path: *const c_char, out: *mut c_char, size: usize);
    fn FS_WriteFile(path: *const c_char, data: *const c_void, size: i64) -> bool;
    /// Writes several blocks to one file.
    fn FS_WriteFileInBlocks(
        path: *const c_char,
        data: *const *const c_void,
        sizes: *const i64,
        count: usize,
    ) -> bool;
    /// Finds files, or returns null if there are none.
    fn FS_Search(
        pattern: *const c_char,
        ignore_case: c_int,
        quiet: c_int,
        archive: *const c_char,
    ) -> *mut Found;
    fn FS_FreeSearch(search: *mut Found);
    /// The number of words of a command, with its name.
    fn Bridge_ArgumentCount(command: *mut c_void) -> c_int;
    fn Bridge_Argument(command: *mut c_void, number: c_int) -> *const c_char;

    /// Which game this is.
    static gamemode: c_int;
    static palette_bgra_transparent: [Bgra; 256];
    static palette_bgra_font: [Bgra; 256];
    static palette_bgra_embeddedpic: [Bgra; 256];
    static q2palette_bgra_complete: [Bgra; 256];
    static developer_texturelogging: Setting;
    static developer_loading: Setting;
    /// Whether to give invisible pixels a color. If this is 2, the result is saved.
    static r_fixtrans_auto: Setting;
}

/// `GAME_TENEBRAE` and `GAME_DELUXEQUAKE`, which have their own places for images.
const TENEBRAE: c_int = 13;
const DELUXE_QUAKE: c_int = 17;

/// `TEXTYPE_BGRA` and `TEXTYPE_SRGB_BGRA`.
const TEXTURE: c_int = 3;
const TEXTURE_SRGB: c_int = 12;

fn print(text: impl ToString) {
    if let Ok(text) = CString::new(text.to_string()) {
        // SAFETY: a C string.
        unsafe { Con_Print(text.as_ptr()) };
    }
}

/// The pixels of an image, which C code can free.
struct Pixels {
    data: NonNull<Pixel>,
    count: usize,
}

impl Pixels {
    /// Memory for an image that isn't empty, with zeros. `None` if this is more than 2 GB.
    fn new(width: usize, height: usize) -> Option<Self> {
        let count = width.checked_mul(height)?;
        let size = count.checked_mul(size_of::<Pixel>())?;
        if count == 0 || size > c_int::MAX as usize {
            return None;
        }
        // SAFETY: the pool always exists, and its memory is cleared.
        let data = unsafe { engine::allocate(tempmempool, size, c"image.rs", line!()) };
        let data = NonNull::new(data.cast())?;
        Some(Self { data, count })
    }

    /// The same for an image from a file, which can have a message about it.
    fn for_file(width: c_int, height: c_int, format: &str) -> Option<Self> {
        let pixels = Self::new(raw::length(width), raw::length(height));
        if pixels.is_none() {
            print(format_args!(
                "Load{format}: not enough memory for {width} by {height} image\n"
            ));
        }
        pixels
    }

    /// Takes what C code has allocated.
    ///
    /// # Safety
    ///
    /// If `data` isn't null, it must have this size and come from [`engine::allocate`] or C. Only
    /// the result may use it afterwards.
    unsafe fn from_raw(data: *mut Pixel, count: usize) -> Option<Self> {
        NonNull::new(data).map(|data| Self { data, count })
    }

    /// Gives it to C code.
    fn into_raw(self) -> *mut Pixel {
        ManuallyDrop::new(self).data.as_ptr()
    }

    fn get(&mut self) -> &mut [Pixel] {
        // SAFETY: it has this size, and nothing else uses it.
        unsafe { slice::from_raw_parts_mut(self.data.as_ptr(), self.count) }
    }
}

impl Drop for Pixels {
    fn drop(&mut self) {
        // SAFETY: it isn't used again.
        unsafe { engine::free(self.data.as_ptr().cast(), c"image.rs", line!()) };
    }
}

fn into_raw(pixels: Option<Pixels>) -> *mut Pixel {
    pixels.map_or(ptr::null_mut(), Pixels::into_raw)
}

/// Borrows an image that something else may change while this exists, but not at the same time.
///
/// # Safety
///
/// Unless `data` is null, it must be readable and writable for `count` values, except if only
/// reading functions get the result. It must not be used otherwise meanwhile.
unsafe fn cells<'a, T>(data: *const T, count: usize) -> &'a [Cell<T>] {
    // SAFETY: a cell is like its content, and the caller guarantees the rest.
    unsafe { raw::slice(data.cast(), count) }
}

/// How many pixels an image has.
fn pixel_count(width: c_int, height: c_int) -> usize {
    raw::length(width) * raw::length(height)
}

/// The colors of a palette as they are in an image.
fn colors(palette: &[Bgra; 256]) -> &[Pixel; 256] {
    // SAFETY: the same size, and there are no rules for bytes.
    unsafe { &*ptr::from_ref(palette).cast() }
}

/// Copies an image and turns it, with other parts for each pixel.
///
/// The new pixels have `outputs` bytes. For each of them, `indices` says which byte of the old pixel
/// it is, or the value itself if the highest bit is set.
///
/// # Safety
///
/// `inpixels` must be readable for `width * height * inputs` bytes, `outpixels` writable for
/// `width * height * outputs`, and `indices` must have `outputs` numbers. The images must not
/// overlap.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Image_CopyMux(
    outpixels: *mut u8,
    inpixels: *const u8,
    width: c_int,
    height: c_int,
    flip_x: bool,
    flip_y: bool,
    flip_diagonal: bool,
    outputs: c_int,
    inputs: c_int,
    indices: *mut c_int,
) {
    let count = pixel_count(width, height);
    let (outputs, inputs) = (raw::length(outputs), raw::length(inputs));
    // SAFETY: the caller guarantees all of them.
    let (out, input, indices) = unsafe {
        (
            raw::slice_mut(outpixels, count * outputs),
            raw::slice(inpixels, count * inputs),
            raw::slice(indices, outputs),
        )
    };
    let source = |&index: &c_int| match usize::try_from(index) {
        Ok(part) => Source::Part(part),
        Err(_) => Source::Value(index as u8),
    };
    let sources: Vec<_> = indices.iter().map(source).collect();
    let turn = Turn {
        flip_x,
        flip_y,
        flip_diagonal,
    };
    pixels::rearrange(out, input, raw::length(width), turn, inputs, &sources);
}

/// Changes the brightness of an image with three bytes for each pixel, and a table for each of them.
///
/// # Safety
///
/// `input` must be readable and `out` writable for `pixels` pixels. They can be the same, but not
/// overlap otherwise. The tables must have 256 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Image_GammaRemapRGB(
    input: *const u8,
    out: *mut u8,
    pixels: c_int,
    red: *const u8,
    green: *const u8,
    blue: *const u8,
) {
    let count = raw::length(pixels);
    // SAFETY: the caller guarantees all of them.
    unsafe {
        let tables = [&*red.cast(), &*green.cast(), &*blue.cast()];
        pixels::remap(cells(input.cast(), count), cells(out.cast(), count), tables);
    }
}

/// Gives an image with places in a palette its colors.
///
/// # Safety
///
/// `input` must be readable and `out` writable for `pixels` pixels, and they must not overlap.
/// The palette must have 256 colors.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Image_Copy8bitBGRA(
    input: *const u8,
    out: *mut u8,
    pixels: c_int,
    palette: *const c_uint,
) {
    let count = raw::length(pixels);
    // SAFETY: the caller guarantees all of them.
    unsafe {
        let input = raw::slice(input, count);
        indexed::color(
            input,
            raw::slice_mut(out.cast(), count),
            colors(&*palette.cast()),
        );
    }
}

fn load_pcx(file: &[u8]) -> Option<Pixels> {
    let image = pcx::Image::new(file).filter(|image| {
        set_size(image.width, image.height);
        image.is_valid(32768)
    });
    let Some(image) = image else {
        print("Bad pcx file\n");
        return None;
    };
    let mut pixels = Pixels::for_file(image.width, image.height, "PCX")?;
    image.read(pixels.get());
    Some(pixels)
}

/// Reads the picture of a player from QuakeWorld (PCX), and cuts it or fills it up. Returns whether
/// that is possible. Otherwise, a part of it can be there already.
///
/// # Safety
///
/// `file` must be readable for `size` bytes, and `out` writable for `width * height`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn LoadPCX_QWSkin(
    file: *const u8,
    size: c_int,
    out: *mut u8,
    width: c_int,
    height: c_int,
) -> bool {
    // SAFETY: the caller guarantees both.
    let (file, out) = unsafe {
        (
            raw::slice(file, raw::length(size)),
            raw::slice_mut(out, pixel_count(width, height)),
        )
    };
    let Some(image) = pcx::Image::new(file) else {
        return false;
    };
    set_size(width, height);
    image.is_valid(4096) && image.read_cut(out, raw::length(width))
}

/// Reads the palette at the end of a file in the PCX format. Returns whether there is enough.
///
/// # Safety
///
/// `file` must be readable for `size` bytes, and `out` writable for 768.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn LoadPCX_PaletteOnly(file: *const u8, size: c_int, out: *mut u8) -> bool {
    // SAFETY: the caller guarantees both.
    unsafe {
        let palette = raw::slice(file, raw::length(size)).last_chunk::<768>();
        palette.is_some_and(|&palette| {
            out.cast::<[u8; 768]>().write(palette);
            true
        })
    }
}

fn load_tga(file: &[u8]) -> Option<Pixels> {
    let header = tga::Header::read(file)?;
    let (width, height) = (header.width.into(), header.height.into());
    set_size(width, height);
    let image = header.image(file).map_err(print).ok()?;
    let mut pixels = Pixels::for_file(width, height, "TGA")?;
    if !image.read(pixels.get()) {
        print("LoadTGA: corrupt file\n");
    }
    Some(pixels)
}

/// Reads an image in the TGA format, stores its size in [`image_width`] and [`image_height`], and
/// returns it, or null. The caller has to free it.
///
/// # Safety
///
/// `file` must be readable for `size` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn LoadTGA_BGRA(
    file: *const u8,
    size: c_int,
    _level: *mut c_int,
) -> *mut Pixel {
    // SAFETY: the caller guarantees this.
    into_raw(load_tga(unsafe { raw::slice(file, raw::length(size)) }))
}

fn load_wal(file: &[u8]) -> Option<Pixels> {
    let Some(header) = Wal::read(file) else {
        print("LoadWAL: invalid WAL file\n");
        return None;
    };
    let Wal { width, height, .. } = header;
    set_size(width, height);
    if !header.is_valid() {
        print(format_args!("LoadWAL: invalid size {width}x{height}\n"));
        return None;
    }
    let Some(input) = header.pixels(file) else {
        print("LoadWAL: invalid WAL file\n");
        return None;
    };
    let mut pixels = Pixels::for_file(width, height, "WAL")?;
    // SAFETY: the engine only changes it while no images are loaded.
    let palette = unsafe { &q2palette_bgra_complete };
    indexed::color(input, pixels.get(), colors(palette));
    Some(pixels)
}

/// Reads what a texture of Quake 2 says about itself. All but the first two can be null. If the
/// file is too short, this returns `false` with some values that are always the same.
///
/// # Safety
///
/// `file` must be readable for `size` bytes, `name` writable for 32, and the numbers must be valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn LoadWAL_GetMetadata(
    file: *const u8,
    size: c_int,
    width: *mut c_int,
    height: *mut c_int,
    flags: *mut c_int,
    value: *mut c_int,
    contents: *mut c_int,
    name: *mut c_char,
) -> bool {
    // SAFETY: the caller guarantees this.
    let header = Wal::read(unsafe { raw::slice(file, raw::length(size)) });
    if header.is_none() {
        print("LoadWAL: invalid WAL file\n");
    }
    let numbers = header.map_or([16, 16, 0, 0, 0], |header| {
        [
            header.width,
            header.height,
            header.flags,
            header.value,
            header.contents,
        ]
    });
    let mut next = header.map_or([0; 32], |header| header.next);
    next[31] = 0;
    // SAFETY: the caller guarantees all that aren't null.
    unsafe {
        for (place, number) in [width, height, flags, value, contents]
            .into_iter()
            .zip(numbers)
        {
            if !place.is_null() {
                place.write(number);
            }
        }
        if !name.is_null() {
            name.cast::<[u8; 32]>().write(next);
        }
    }
    header.is_some()
}

fn load_lmp(file: &[u8]) -> Option<Pixels> {
    let picture = Picture::read(file);
    if let Some(Picture { width, height }) = picture {
        set_size(width, height);
    }
    let input = picture.and_then(|picture| Some((picture, picture.pixels(file)?)));
    let Some((Picture { width, height }, input)) = input else {
        print("Bad lmp file\n");
        return None;
    };
    let mut pixels = Pixels::for_file(width, height, "LMP")?;
    // SAFETY: the engine only changes it while no images are loaded.
    let palette = unsafe { &palette_bgra_transparent };
    indexed::color(input, pixels.get(), colors(palette));
    Some(pixels)
}

/// Loads the characters for text from `gfx.wad`, which have no size in front of them.
fn load_characters(file: &[u8]) -> Option<Pixels> {
    set_size(128, 128);
    let Some(input) = file.get(..128 * 128) else {
        print("Bad lmp file\n");
        return None;
    };
    let mut pixels = Pixels::for_file(128, 128, "ConChars")?;
    // SAFETY: the engine only changes it while no images are loaded.
    let palette = unsafe { &palette_bgra_font };
    indexed::color(input, pixels.get(), colors(palette));
    Some(pixels)
}

/// Copies the name of an image without the end that tells its format.
///
/// # Safety
///
/// `input` must be a C string, and `out` writable for `size` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Image_StripImageExtension(
    input: *const c_char,
    out: *mut c_char,
    size: usize,
) {
    if size == 0 {
        return;
    }
    let formats = [&b"tga"[..], b"pcx", b"lmp", b"png", b"jpg", b"wal"];
    // SAFETY: the caller guarantees both.
    unsafe {
        if formats.contains(&raw::text(FS_FileExtension(input))) {
            FS_StripExtension(input, out, size);
        } else {
            let function = c"Image_StripImageExtension".as_ptr();
            engine::dp__strlcpy(out, input, size, function, line!());
        }
    }
}

/// Converts colors as in image files to amounts of light.
///
/// # Safety
///
/// `input` must be readable and `out` writable for `pixels` pixels. They can be the same, but not
/// overlap otherwise.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Image_MakeLinearColorsFromsRGB(
    out: *mut u8,
    input: *const u8,
    pixels: c_int,
) {
    let count = raw::length(pixels);
    // SAFETY: the caller guarantees both.
    unsafe { pixels::make_linear(cells(input.cast(), count), cells(out.cast(), count)) };
}

/// Converts the amounts of light in a lightmap to colors as in image files.
///
/// # Safety
///
/// As for [`Image_MakeLinearColorsFromsRGB`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Image_MakesRGBColorsFromLinear_Lightmap(
    out: *mut u8,
    input: *const u8,
    pixels: c_int,
) {
    let count = raw::length(pixels);
    // SAFETY: the caller guarantees both.
    unsafe { pixels::lightmap_to_srgb(cells(input.cast(), count), cells(out.cast(), count)) };
}

/// The formats of files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Format {
    Tga,
    Png,
    Jpeg,
    Pcx,
    Wal,
    Lmp,
}

impl Format {
    /// Reads an image, and stores its size in [`image_width`] and [`image_height`].
    fn load(self, file: &[u8], level: &mut c_int) -> Option<Pixels> {
        set_size(0, 0);
        match self {
            Self::Tga => load_tga(file),
            Self::Png => load_with(PNG_LoadImage_BGRA, file, level),
            Self::Jpeg => load_with(JPEG_LoadImage_BGRA, file, level),
            Self::Pcx => load_pcx(file),
            Self::Wal => load_wal(file),
            Self::Lmp => load_lmp(file),
        }
    }
}

fn load_with(load: Load, file: &[u8], level: &mut c_int) -> Option<Pixels> {
    let size = c_int::try_from(file.len()).unwrap_or(0);
    // SAFETY: the file has this size. The image belongs to the caller, and the numbers are its
    // size.
    unsafe {
        let data = load(file.as_ptr(), size, level);
        Pixels::from_raw(data, pixel_count(image_width.get(), image_height.get()))
    }
}

/// Where an image can be. The name is a format for `printf`.
type Place = (&'static CStr, Format);

const PLACES_TENEBRAE: &[Place] = &[
    (c"override/%s.tga", Format::Tga),
    (c"override/%s.png", Format::Png),
    (c"override/%s.jpg", Format::Jpeg),
    (c"override/%s.pcx", Format::Pcx),
    (c"%s.tga", Format::Tga),
    (c"%s.png", Format::Png),
    (c"%s.jpg", Format::Jpeg),
    (c"%s.pcx", Format::Pcx),
];

/// This game keeps some textures where the editor for maps doesn't find them.
const PLACES_DELUXE_QUAKE: &[Place] = &[
    (c"%s.tga", Format::Tga),
    (c"%s.jpg", Format::Jpeg),
    (c"texturemaps/%s.tga", Format::Tga),
    (c"texturemaps/%s.jpg", Format::Jpeg),
];

const PLACES_TEXTURES: &[Place] = &[
    (c"%s.tga", Format::Tga),
    (c"%s.png", Format::Png),
    (c"%s.jpg", Format::Jpeg),
    (c"%s.pcx", Format::Pcx),
    (c"%s.wal", Format::Wal),
];

const PLACES_PICTURES: &[Place] = &[
    (c"%s.tga", Format::Tga),
    (c"%s.png", Format::Png),
    (c"%s.jpg", Format::Jpeg),
    (c"%s.pcx", Format::Pcx),
    (c"%s.lmp", Format::Lmp),
];

const PLACES_OTHER: &[Place] = &[
    (c"override/%s.tga", Format::Tga),
    (c"override/%s.png", Format::Png),
    (c"override/%s.jpg", Format::Jpeg),
    (c"textures/%s.tga", Format::Tga),
    (c"textures/%s.png", Format::Png),
    (c"textures/%s.jpg", Format::Jpeg),
    (c"%s.tga", Format::Tga),
    (c"%s.png", Format::Png),
    (c"%s.jpg", Format::Jpeg),
    (c"%s.pcx", Format::Pcx),
    (c"%s.lmp", Format::Lmp),
];

/// The places to look for an image that is in this directory.
fn places(directory: &[u8]) -> &'static [Place] {
    // SAFETY: the game only changes while no images are loaded.
    match unsafe { gamemode } {
        TENEBRAE => return PLACES_TENEBRAE,
        DELUXE_QUAKE => return PLACES_DELUXE_QUAKE,
        _ => {}
    }
    match &directory.to_ascii_lowercase()[..] {
        b"textures" => PLACES_TEXTURES,
        // The second one is only for Blood Omnicide.
        b"gfx" | b"locale" => PLACES_PICTURES,
        _ => PLACES_OTHER,
    }
}

/// `MAX_QPATH`, the space for the name of a file.
const PATH: usize = 128;

/// The name of a file.
struct Name([c_char; PATH]);

impl Name {
    /// Puts a name in a format for `printf` with one `%s`. If it is too long, the engine cuts it and
    /// prints a warning.
    fn new(format: &CStr, name: &CStr) -> Self {
        let mut buffer = [0; PATH];
        // SAFETY: the buffer has this size, and the format only needs a string.
        unsafe { engine::dpsnprintf(buffer.as_mut_ptr(), PATH, format.as_ptr(), name.as_ptr()) };
        Self(buffer)
    }

    /// A name without the end that tells the format of an image.
    fn without_format(name: &CStr) -> Self {
        let mut buffer = [0; PATH];
        // SAFETY: the buffer has this size.
        unsafe { Image_StripImageExtension(name.as_ptr(), buffer.as_mut_ptr(), PATH) };
        Self(buffer)
    }

    fn text(&self) -> &CStr {
        // SAFETY: everything that writes to it also terminates it.
        unsafe { CStr::from_ptr(self.0.as_ptr()) }
    }
}

/// What to do with an image after loading it.
#[derive(Clone, Copy, Debug)]
struct Options {
    /// Print a message if there is none.
    complain: bool,
    /// Give invisible pixels a color, if the user wants that.
    fix_edges: bool,
    /// Convert colors to amounts of light.
    linear: bool,
}

/// Loads an image of any format. The last one is how many times to halve its size, which only some
/// formats do, and what is left of that.
fn load(filename: &CStr, options: Options, level: &mut c_int) -> Option<Pixels> {
    // SAFETY: the engine doesn't change settings meanwhile, and the format fits the argument.
    unsafe {
        if developer_texturelogging.integer != 0 {
            Log_Printf(
                c"textures.log".as_ptr(),
                c"%s\n".as_ptr(),
                filename.as_ptr(),
            );
        }
    }
    // Images can be replaced by others with another format.
    let mut name = Name::without_format(filename);
    for character in &mut name.0 {
        // Tools have problems with the other one.
        if *character == b'*' as c_char {
            *character = b'#' as c_char;
        }
    }
    let name = name.text();
    let slash = name.to_bytes().iter().position(|&byte| byte == b'/');
    let directory = &name.to_bytes()[..slash.unwrap_or(0)];
    let places = places(directory);

    let mut path = Name([0; PATH]);
    for &(place, format) in places {
        path = Name::new(place, name);
        // SAFETY: a C string that only gets shorter.
        let exists = unsafe {
            FS_SanitizePath(path.0.as_mut_ptr());
            !FS_FileExists(path.text().as_ptr()).is_null()
        };
        if !exists {
            continue;
        }
        if let Some(pixels) = load_file(path.text(), place, format, name, options, level) {
            return Some(pixels);
        }
    }
    if directory.eq_ignore_ascii_case(b"gfx") {
        let lump = name
            .to_bytes_with_nul()
            .get(slash.map_or(0, |slash| slash + 1)..);
        let lump = lump.and_then(|lump| CStr::from_bytes_with_nul(lump).ok());
        if let Some(pixels) = lump.and_then(|lump| load_lump(lump, path.text())) {
            return Some(pixels);
        }
    }
    if let Some(pixels) = load_built_in(name) {
        return Some(pixels);
    }

    if options.complain {
        // SAFETY: the formats fit the arguments.
        unsafe { Con_Printf(c"^1Couldn't load %s using ".as_ptr(), filename.as_ptr()) };
        for (i, (place, _)) in places.iter().enumerate() {
            // Only for the warning if it is too long.
            Name::new(place, name);
            let format = match i {
                0 => c"\"%s\"",
                _ if i + 1 < places.len() => c", \"%s\"",
                _ => c" or \"%s\".\n",
            };
            // SAFETY: as above.
            unsafe { Con_Printf(format.as_ptr(), place.as_ptr()) };
        }
    }
    // All of this can take a while.
    // SAFETY: no conditions.
    unsafe { CL_KeepaliveMessage(false) };
    None
}

/// Loads a file that exists, and does what else is wanted with the image. `name` is its name
/// without the format.
fn load_file(
    path: &CStr,
    place: &CStr,
    format: Format,
    name: &CStr,
    options: Options,
    level: &mut c_int,
) -> Option<Pixels> {
    // SAFETY: a C string.
    let file = unsafe { Contents::load_quietly(path.as_ptr()) }?;
    let mut new_level = *level;
    let image = format.load(file.bytes(), &mut new_level);
    drop(file);
    let Some(mut image) = image else {
        // SAFETY: the format fits the argument.
        unsafe {
            Con_DPrintf(
                c"Error loading image %s (file loaded but decode failed)\n".as_ptr(),
                path.as_ptr(),
            );
        }
        return None;
    };
    let (width, height) = (image_width.get(), image_height.get());
    if format == Format::Jpeg {
        load_opacity(&mut image, place, name, *level, new_level);
        set_size(width, height);
    }
    // SAFETY: the format fits the arguments.
    unsafe {
        if developer_loading.integer != 0 {
            let format = c"loaded image %s (%dx%d)\n".as_ptr();
            Con_DPrintf(format, path.as_ptr(), width, height);
        }
    }
    *level = new_level;
    // SAFETY: as in `load`.
    let fix = unsafe { r_fixtrans_auto.integer };
    if options.fix_edges && fix != 0 {
        fix_edges(&mut image, width, height, path, fix >= 2);
    }
    if options.linear {
        let pixels = Cell::from_mut(image.get()).as_slice_of_cells();
        pixels::make_linear(pixels, pixels);
    }
    Some(image)
}

/// Images in the JPEG format have no opacity, so it can be in a second one, as the amount of blue.
/// This changes [`image_width`] and [`image_height`].
fn load_opacity(image: &mut Pixels, place: &CStr, name: &CStr, level: c_int, image_level: c_int) {
    let size = [image_width.get(), image_height.get()];
    let mut alpha_name = name.to_bytes().to_vec();
    alpha_name.extend(b"_alpha");
    let Ok(alpha_name) = CString::new(alpha_name) else {
        return;
    };
    let path = Name::new(place, &alpha_name);
    // SAFETY: a C string.
    let Some(file) = (unsafe { Contents::load_quietly(path.text().as_ptr()) }) else {
        return;
    };
    let mut alpha_level = level;
    let alpha = Format::Jpeg.load(file.bytes(), &mut alpha_level);
    let same = alpha_level == image_level && [image_width.get(), image_height.get()] == size;
    if let Some(mut alpha) = alpha.filter(|_| same) {
        for (pixel, [opacity, ..]) in image.get().iter_mut().zip(alpha.get()) {
            pixel[3] = *opacity;
        }
    } else {
        // SAFETY: the format fits the argument.
        unsafe {
            Con_Printf(
                c"loadimagepixelsrgba: corrupt or invalid alpha image %s_alpha\n".as_ptr(),
                name.as_ptr(),
            );
        }
    }
}

/// Gives invisible pixels a color. If that changes anything, this prints a message, and can also
/// save the result.
fn fix_edges(image: &mut Pixels, width: c_int, height: c_int, path: &CStr, save: bool) {
    let changed = edges::fix(image.get(), raw::length(width));
    if changed == 0 {
        return;
    }
    // SAFETY: the formats fit the arguments.
    unsafe {
        let format = c"- had to fix %s (%d pixels changed)\n".as_ptr();
        Con_Printf(format, path.as_ptr(), changed as c_int);
        if save {
            let out = Name::new(c"fixtrans/%s.tga", Name::without_format(path).text());
            write_tga(out.text(), width, height, image.get());
            Con_Printf(c"- %s written.\n".as_ptr(), out.text().as_ptr());
        }
    }
}

/// Loads a picture from `gfx.wad`. The path is only for a message.
fn load_lump(name: &CStr, path: &CStr) -> Option<Pixels> {
    let mut size = 0;
    // SAFETY: a C string, and the file stays in memory while this uses it.
    let lump = unsafe {
        let data = W_GetLumpName(name.as_ptr(), &mut size);
        if data.is_null() {
            return None;
        }
        raw::slice(data, usize::try_from(size).unwrap_or(0))
    };
    // SAFETY: the format fits the argument, for both.
    unsafe {
        if developer_loading.integer != 0 {
            let format = c"loading gfx.wad lump \"%s\"\n".as_ptr();
            Con_Printf(format, name.as_ptr());
        }
    }
    let image = if name == c"conchars" {
        load_characters(lump)
    } else {
        load_lmp(lump)
    };
    if image.is_none() {
        // SAFETY: as above.
        unsafe {
            Con_DPrintf(
                c"Error loading image %s (file loaded but decode failed)\n".as_ptr(),
                path.as_ptr(),
            );
        }
    }
    image
}

/// Makes an image that is a part of the engine.
fn load_built_in(name: &CStr) -> Option<Pixels> {
    let image = BuiltIn::find(name.to_bytes())?;
    let [width, height] = image.size();
    let mut pixels = Pixels::new(width, height)?;
    set_size(width as c_int, height as c_int);
    // SAFETY: the engine only changes it while no images are loaded.
    let palette = unsafe { &palette_bgra_embeddedpic };
    image.make(pixels.get(), colors(palette), || {
        // SAFETY: no conditions.
        let number = unsafe { engine::rand() };
        (f64::from(number) + 0.5) / (f64::from(engine::RAND_MAX) + 1.0)
    });
    Some(pixels)
}

/// Loads an image of any format, stores its size in [`image_width`] and [`image_height`], and
/// returns it, or null. The caller has to free it.
///
/// # Safety
///
/// Only the main thread may call this. `filename` must be a C string, and `level` valid or null.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn loadimagepixelsbgra(
    filename: *const c_char,
    complain: bool,
    fix_edges: bool,
    linear: bool,
    level: *mut c_int,
) -> *mut Pixel {
    let options = Options {
        complain,
        fix_edges,
        linear,
    };
    let mut unused = 0;
    // SAFETY: the caller guarantees both.
    unsafe {
        let level = level.as_mut().unwrap_or(&mut unused);
        into_raw(load(CStr::from_ptr(filename), options, level))
    }
}

/// Finds out how large a picture of Quake is, even if it is replaced by a larger one. Returns
/// whether there is one.
///
/// # Safety
///
/// Only the main thread may call this. `filename` must be a C string, and the others valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Image_GetStockPicSize(
    filename: *const c_char,
    width: *mut c_int,
    height: *mut c_int,
) -> bool {
    // SAFETY: the caller guarantees this.
    let Some(size) = stock_size(unsafe { CStr::from_ptr(filename) }) else {
        return false;
    };
    // SAFETY: the caller guarantees both.
    unsafe {
        width.write(size.width);
        height.write(size.height);
    }
    true
}

fn stock_size(name: &CStr) -> Option<Picture> {
    let characters = c"gfx/conchars".to_bytes();
    if name.to_bytes().eq_ignore_ascii_case(characters) {
        return Some(Picture {
            width: 128,
            height: 128,
        });
    }
    let path = Name::new(c"%s.lmp", name);
    // SAFETY: a C string.
    let file = unsafe { Contents::load_quietly(path.text().as_ptr()) };
    let read = |file: &[u8]| Picture::read(file).filter(Picture::is_valid);
    if let Some(size) = file.and_then(|file| read(file.bytes())) {
        return Some(size);
    }
    let directory = name.to_bytes().first_chunk::<4>()?;
    if !directory.eq_ignore_ascii_case(b"gfx/") {
        return None;
    }
    let mut size = 0;
    // SAFETY: the name is longer than this, and the file stays in memory while this uses it.
    let lump = unsafe {
        let data = W_GetLumpName(name.as_ptr().add(4), &mut size);
        if data.is_null() {
            return None;
        }
        raw::slice(data, usize::try_from(size).unwrap_or(0))
    };
    read(lump)
}

/// Loads an image of any format, and makes a texture for the renderer. Returns null if there is
/// none.
///
/// # Safety
///
/// As for [`loadimagepixelsbgra`], and `pool` must be a pool for textures.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn loadtextureimage(
    pool: *mut c_void,
    filename: *const c_char,
    complain: bool,
    flags: c_int,
    fix_edges: bool,
    srgb: bool,
) -> *mut c_void {
    let options = Options {
        complain,
        fix_edges,
        linear: false,
    };
    // SAFETY: the caller guarantees the name and the pool, and the image has this size. It isn't
    // owned during the call, because that can end with `longjmp`.
    unsafe {
        let mut level = R_PicmipForFlags(flags);
        let Some(pixels) = load(CStr::from_ptr(filename), options, &mut level) else {
            return ptr::null_mut();
        };
        let (count, data) = (pixels.count, pixels.into_raw());
        let texture = R_LoadTexture2D(
            pool,
            filename,
            image_width.get(),
            image_height.get(),
            data.cast(),
            if srgb { TEXTURE_SRGB } else { TEXTURE },
            flags,
            level,
            ptr::null(),
        );
        drop(Pixels::from_raw(data, count));
        texture
    }
}

/// The files that match a pattern.
struct Search(NonNull<Found>);

impl Search {
    /// # Safety
    ///
    /// `pattern` must be a C string.
    unsafe fn new(pattern: *const c_char) -> Option<Self> {
        // SAFETY: the caller guarantees this.
        NonNull::new(unsafe { FS_Search(pattern, 1, 1, ptr::null()) }).map(Self)
    }

    fn names(&self) -> impl Iterator<Item = &CStr> {
        // SAFETY: there are this many C strings, which nothing changes.
        unsafe {
            let found = self.0.as_ref();
            let names = raw::slice(found.names, raw::length(found.count));
            names.iter().map(|&name| CStr::from_ptr(name))
        }
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        // SAFETY: it isn't used again.
        unsafe { FS_FreeSearch(self.0.as_ptr()) };
    }
}

/// The command `fixtrans`: gives invisible pixels of images a color, and saves the results. If an
/// image can't be loaded, it stops.
///
/// # Safety
///
/// Only the main thread may call this. `command` must be the source of the command.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Image_FixTransparentPixels_f(command: *mut c_void) {
    // SAFETY: the caller guarantees this, and the format fits the argument.
    let search = unsafe {
        if Bridge_ArgumentCount(command) != 2 {
            let format = c"Usage: %s imagefile\n".as_ptr();
            Con_Printf(format, Bridge_Argument(command, 0));
            return;
        }
        Search::new(Bridge_Argument(command, 1))
    };
    let Some(search) = search else { return };
    let options = Options {
        complain: true,
        fix_edges: false,
        linear: false,
    };
    for name in search.names() {
        // SAFETY: the format fits the argument.
        unsafe { Con_Printf(c"Processing %s... ".as_ptr(), name.as_ptr()) };
        let out = Name::new(c"fixtrans/%s.tga", Name::without_format(name).text());
        let Some(mut image) = load(name, options, &mut 0) else {
            return;
        };
        let (width, height) = (image_width.get(), image_height.get());
        let changed = edges::fix(image.get(), raw::length(width));
        if changed == 0 {
            print("unchanged.\n");
            continue;
        }
        write_tga(out.text(), width, height, image.get());
        // SAFETY: the format fits the arguments.
        unsafe {
            let format = c"%s written (%d pixels changed).\n".as_ptr();
            Con_Printf(format, out.text().as_ptr(), changed as c_int);
        }
    }
}

/// Writes an image with three bytes for each pixel, the last row first, to a file in the TGA
/// format. Returns whether that is possible.
///
/// # Safety
///
/// `filename` must be a C string, and `data` readable for `width * height` pixels.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Image_WriteTGABGR_preflipped(
    filename: *const c_char,
    width: c_int,
    height: c_int,
    data: *const u8,
) -> bool {
    let header = tga::header(width as u16, height as u16, false);
    let blocks = [header.as_ptr().cast(), data.cast()];
    let sizes = [header.len() as i64, 3 * pixel_count(width, height) as i64];
    // SAFETY: the caller guarantees the name and the image, and the blocks have these sizes.
    unsafe { FS_WriteFileInBlocks(filename, blocks.as_ptr(), sizes.as_ptr(), blocks.len()) }
}

fn write_tga(path: &CStr, width: c_int, height: c_int, pixels: &[Pixel]) -> bool {
    let file = tga::write(raw::length(width), raw::length(height), pixels);
    // SAFETY: a C string, and the file has this size.
    unsafe { FS_WriteFile(path.as_ptr(), file.as_ptr().cast(), file.len() as i64) }
}

/// Writes an image to a file in the TGA format. Returns whether that is possible.
///
/// # Safety
///
/// `filename` must be a C string, and `data` readable for `width * height` pixels.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Image_WriteTGABGRA(
    filename: *const c_char,
    width: c_int,
    height: c_int,
    data: *const u8,
) -> bool {
    // SAFETY: the caller guarantees both.
    unsafe {
        let pixels = raw::slice(data.cast(), pixel_count(width, height));
        write_tga(CStr::from_ptr(filename), width, height, pixels)
    }
}

/// Resizes an image, with colors between those of the old pixels unless `quality` is 0. Only images
/// with a depth of 1 are supported.
///
/// # Safety
///
/// `input` must be readable for the old number of pixels, `out` writable for the new one, and they
/// must not overlap.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Image_Resample32(
    input: *const c_void,
    width: c_int,
    height: c_int,
    depth: c_int,
    out: *mut c_void,
    new_width: c_int,
    new_height: c_int,
    new_depth: c_int,
    quality: c_int,
) {
    if depth != 1 || new_depth != 1 {
        print("Image_Resample: 3D resampling not supported\n");
        return;
    }
    // SAFETY: the caller guarantees both.
    let (input, out) = unsafe {
        (
            raw::slice(input.cast(), pixel_count(width, height)),
            raw::slice_mut(out.cast(), pixel_count(new_width, new_height)),
        )
    };
    if input.is_empty() || out.is_empty() {
        return;
    }
    let size = [width, height].map(raw::length);
    let new = [new_width, new_height].map(raw::length);
    if quality != 0 {
        resize::smooth(input, size, out, new);
    } else {
        resize::sharp(input, size, out, new);
    }
}

/// Halves the sizes of an image that are larger than wanted, and stores the new ones. Only images
/// with a depth of 1 are supported.
///
/// # Safety
///
/// The sizes must be valid, `input` readable for the old number of pixels, and `out` writable for
/// the new one. Both can be the same, but not overlap otherwise.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Image_MipReduce32(
    input: *const u8,
    out: *mut u8,
    width: *mut c_int,
    height: *mut c_int,
    depth: *mut c_int,
    wanted_width: c_int,
    wanted_height: c_int,
    wanted_depth: c_int,
) {
    let halve = |size: c_int, wanted| if size > wanted { size >> 1 } else { size };
    // SAFETY: the caller guarantees all of them.
    unsafe {
        let old = [*width, *height];
        let new = [halve(old[0], wanted_width), halve(old[1], wanted_height)];
        (*width, *height) = (new[0], new[1]);
        if *depth != 1 || wanted_depth != 1 {
            print("Image_Resample: 3D resampling not supported\n");
            *depth = halve(*depth, wanted_depth);
            return;
        }
        let half = match (old[0] > wanted_width, old[1] > wanted_height) {
            (true, true) => Half::Both,
            (true, false) => Half::Width,
            (false, true) => Half::Height,
            (false, false) => {
                print("Image_MipReduce: desired size already achieved\n");
                return;
            }
        };
        let input = cells(input.cast(), pixel_count(old[0], old[1]));
        let out = cells(out.cast(), pixel_count(new[0], new[1]));
        resize::halve(input, raw::length(old[0]), out, half);
    }
}

/// Makes an image with the direction of the surface at each pixel, if brighter pixels are higher.
///
/// # Safety
///
/// `input` must be readable and `out` writable for `width * height` pixels, and they must not
/// overlap.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Image_HeightmapToNormalmap_BGRA(
    input: *const u8,
    out: *mut u8,
    width: c_int,
    height: c_int,
    _clamp: c_int,
    scale: f32,
) {
    let count = pixel_count(width, height);
    // SAFETY: the caller guarantees both.
    unsafe {
        let input = raw::slice(input.cast(), count);
        let out = raw::slice_mut(out.cast(), count);
        pixels::directions(input, out, raw::length(width), scale);
    }
}

/// Makes the image that shows that there is none, and stores its size in [`image_width`] and
/// [`image_height`]. The caller has to free it.
#[unsafe(no_mangle)]
pub extern "C" fn Image_GenerateNoTexture() -> *mut Pixel {
    const SIZE: usize = built_in::MISSING;
    set_size(SIZE as c_int, SIZE as c_int);
    let mut pixels = Pixels::new(SIZE, SIZE);
    if let Some(pixels) = &mut pixels {
        built_in::make_missing(pixels.get());
    }
    into_raw(pixels)
}
