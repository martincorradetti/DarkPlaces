//! Replacement for the part of `fs.c` about open files: reading, writing, whole files and
//! compressed data. Archives and directories are still in C.
//!
//! A file owns its handle, its name and the state of zlib, which end with it. Most of the logic is in
//! `dp-file`, without `unsafe`.

#![cfg_attr(feature = "oracle", allow(non_snake_case))]

use core::ffi::{CStr, c_char, c_int, c_uint, c_ulong, c_void};
use core::mem::{ManuallyDrop, offset_of};
use core::ptr::{self, NonNull};

use dp_file::{BUFFER, Compressed, Device, From, Inflater, Problem, Progress, Source, Stream};

use crate::engine::{self, Con_DPrintf, Con_Printf, Setting};
use crate::file::tempmempool;
use crate::pool::{Pool, PoolBox, PoolBytes, PoolText};
use crate::raw;

const FILE: &CStr = c"fs_files.rs";

/// `MAX_OSPATH`, the space for a path. The oracle compares the layouts with the header.
const MAX_OSPATH: usize = if cfg!(windows) {
    260
} else if cfg!(target_os = "linux") {
    4096
} else {
    1024
};
/// `MAX_QPATH`, the space for a path in the game.
const MAX_QPATH: usize = 128;

/// `EOF`.
const EOF: c_int = -1;

/// What the operating system calls a file. On Windows, this is a file of the C library.
type Descriptor = c_int;

unsafe extern "C" {
    static fs_mempool: *mut c_void;
    static developer_loadfile: Setting;

    /// Opens a file. The mode is as for `fopen`. Returns -1 and maybe prints a message if this isn't
    /// possible.
    fn FS_SysOpenFD(path: *const c_char, mode: *const c_char, nonblocking: bool) -> Descriptor;
    /// Opens a file for reading that can be in an archive.
    #[cfg_attr(feature = "oracle", link_name = "oracle_open_virtual_file")]
    fn FS_OpenVirtualFile(path: *const c_char, quiet: bool) -> *mut c_void;
    /// Opens a file in the directory for new files.
    #[cfg_attr(feature = "oracle", link_name = "oracle_open_real_file")]
    fn FS_OpenRealFile(path: *const c_char, mode: *const c_char, quiet: bool) -> *mut c_void;

    // These are at the start of the replaced part. Most only call zlib, which can be a library that
    // is loaded while the engine runs.
    fn FS_DuplicateHandle(path: *const c_char, handle: Descriptor) -> Descriptor;
    fn FS_ZlibLoaded() -> bool;
    fn FS_InflateInit(stream: *mut ZStream) -> c_int;
    fn FS_InflateMore(stream: *mut ZStream, flush: c_int) -> c_int;
    fn FS_InflateReset(stream: *mut ZStream) -> c_int;
    fn FS_InflateEnd(stream: *mut ZStream) -> c_int;
    fn FS_DeflateInit(stream: *mut ZStream, level: c_int) -> c_int;
    fn FS_DeflateMore(stream: *mut ZStream, flush: c_int) -> c_int;
    fn FS_DeflateEnd(stream: *mut ZStream) -> c_int;

    fn remove(path: *const c_char) -> c_int;
    #[cfg(windows)]
    fn _lseeki64(handle: Descriptor, offset: i64, whence: c_int) -> i64;
    #[cfg(windows)]
    fn _read(handle: Descriptor, out: *mut c_void, count: c_uint) -> c_int;
    #[cfg(windows)]
    fn _write(handle: Descriptor, data: *const c_void, count: c_uint) -> c_int;
    #[cfg(windows)]
    fn _close(handle: Descriptor) -> c_int;
    #[cfg(all(not(windows), target_os = "linux"))]
    #[link_name = "lseek64"]
    fn lseek(handle: Descriptor, offset: i64, whence: c_int) -> i64;
    #[cfg(all(not(windows), not(target_os = "linux")))]
    fn lseek(handle: Descriptor, offset: i64, whence: c_int) -> i64;
    #[cfg(not(windows))]
    fn read(handle: Descriptor, out: *mut c_void, count: usize) -> isize;
    #[cfg(not(windows))]
    fn write(handle: Descriptor, data: *const c_void, count: usize) -> isize;
    #[cfg(not(windows))]
    fn close(handle: Descriptor) -> c_int;
}

#[cfg(windows)]
use {_close as close, _lseeki64 as lseek};

/// Reads once, up to so many bytes.
///
/// # Safety
///
/// `out` must be writable for `count` bytes.
unsafe fn read_once(handle: Descriptor, out: *mut u8, count: usize) -> isize {
    // SAFETY: the caller guarantees this. Bad handles only fail.
    unsafe {
        #[cfg(windows)]
        return _read(handle, out.cast(), count.min(c_int::MAX as usize) as c_uint) as isize;
        #[cfg(not(windows))]
        return read(handle, out.cast(), count.min(isize::MAX as usize));
    }
}

fn write_once(handle: Descriptor, data: &[u8]) -> isize {
    // SAFETY: the data has this size. Bad handles only fail.
    unsafe {
        #[cfg(windows)]
        return _write(
            handle,
            data.as_ptr().cast(),
            data.len().min(c_int::MAX as usize) as c_uint,
        ) as isize;
        #[cfg(not(windows))]
        return write(handle, data.as_ptr().cast(), data.len());
    }
}

/// An open file of the operating system, which is closed with this. -1 for data in memory.
#[repr(transparent)]
struct Handle(Descriptor);

impl Handle {
    fn new(handle: Descriptor) -> Option<Self> {
        (handle != -1).then_some(Self(handle))
    }

    fn seek(&mut self, offset: i64, from: From) -> i64 {
        // SAFETY: bad handles only fail.
        unsafe { lseek(self.0, offset, from as c_int) }
    }

    /// Reads until the buffer is full or the file ends. Returns -1 after an error, even if there was
    /// something before.
    fn read(&mut self, out: &mut [u8]) -> i64 {
        let mut done = 0;
        loop {
            let rest = &mut out[done..];
            // SAFETY: the rest has this size.
            let count = unsafe { read_once(self.0, rest.as_mut_ptr(), rest.len()) };
            let Ok(count) = usize::try_from(count) else {
                return -1;
            };
            done += count.min(rest.len());
            if count == 0 || done == out.len() {
                return done as i64;
            }
        }
    }

    fn write(&mut self, data: &[u8]) -> i64 {
        let mut done = 0;
        while done < data.len() {
            match usize::try_from(write_once(self.0, &data[done..])) {
                Ok(count @ 1..) => done += count,
                _ => return -1,
            }
        }
        done as i64
    }

    /// Closes it now. Returns whether there was no error.
    fn close(mut self) -> bool {
        // SAFETY: nothing uses it afterwards.
        unsafe { close(core::mem::replace(&mut self.0, -1)) == 0 }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        if self.0 != -1 {
            // SAFETY: nothing uses it afterwards.
            unsafe { close(self.0) };
        }
    }
}

/// `z_stream` of zlib.
#[repr(C)]
pub struct ZStream {
    next_in: *const u8,
    avail_in: c_uint,
    total_in: c_ulong,
    next_out: *mut u8,
    avail_out: c_uint,
    total_out: c_ulong,
    message: *const c_char,
    state: *mut c_void,
    /// These three are null, so that zlib uses the memory of the C library.
    zalloc: *mut c_void,
    zfree: *mut c_void,
    opaque: *mut c_void,
    data_type: c_int,
    adler: c_ulong,
    reserved: c_ulong,
}

const Z_NO_FLUSH: c_int = 0;
const Z_SYNC_FLUSH: c_int = 2;
const Z_FINISH: c_int = 4;
const Z_OK: c_int = 0;
const Z_STREAM_END: c_int = 1;
const Z_STREAM_ERROR: c_int = -2;
const Z_DATA_ERROR: c_int = -3;
const Z_MEM_ERROR: c_int = -4;
const Z_BUF_ERROR: c_int = -5;

impl ZStream {
    const fn new() -> Self {
        Self {
            next_in: ptr::null(),
            avail_in: 0,
            total_in: 0,
            next_out: ptr::null_mut(),
            avail_out: 0,
            total_out: 0,
            message: ptr::null(),
            state: ptr::null_mut(),
            zalloc: ptr::null_mut(),
            zfree: ptr::null_mut(),
            opaque: ptr::null_mut(),
            data_type: 0,
            adler: 0,
            reserved: 0,
        }
    }

    /// Lets a function of zlib work with this data. Returns its result and how far it came.
    fn run(
        &mut self,
        function: unsafe extern "C" fn(*mut Self, c_int) -> c_int,
        input: &[u8],
        out: &mut [u8],
        flush: c_int,
    ) -> (c_int, Progress) {
        let [used, made] =
            [input.len(), out.len()].map(|x| c_uint::try_from(x).unwrap_or(c_uint::MAX));
        self.next_in = input.as_ptr();
        self.avail_in = used;
        self.next_out = out.as_mut_ptr();
        self.avail_out = made;
        // SAFETY: the data has these sizes. The stream has been started, or zlib finds out that it
        // hasn't.
        let result = unsafe { function(self, flush) };
        let progress = Progress {
            used: (used - self.avail_in) as usize,
            made: (made - self.avail_out) as usize,
        };
        (result, progress)
    }
}

/// Decompresses data. zlib remembers where the stream is, so this must not move once it has been
/// started, not even to `drop`: zlib wouldn't free its memory.
struct Zlib {
    stream: ZStream,
    started: bool,
}

impl Zlib {
    const fn new() -> Self {
        Self {
            stream: ZStream::new(),
            started: false,
        }
    }

    /// Returns whether zlib could start. Otherwise there will be only errors.
    ///
    /// # Safety
    ///
    /// This must not move anymore until it is dropped.
    unsafe fn start(&mut self) -> bool {
        // SAFETY: the stream is new, and the caller guarantees that it stays there.
        self.started = self.started || unsafe { FS_InflateInit(&mut self.stream) } == Z_OK;
        self.started
    }
}

impl Inflater for Zlib {
    fn inflate(&mut self, input: &[u8], out: &mut [u8]) -> Option<Progress> {
        if !self.started {
            return None;
        }
        let (result, progress) = self.stream.run(FS_InflateMore, input, out, Z_SYNC_FLUSH);
        matches!(result, Z_OK | Z_STREAM_END).then_some(progress)
    }

    fn reset(&mut self) {
        if self.started {
            // SAFETY: the stream has been started.
            unsafe { FS_InflateReset(&mut self.stream) };
        }
    }
}

impl Drop for Zlib {
    fn drop(&mut self) {
        if self.started {
            // SAFETY: the stream has been started, and isn't used afterwards.
            unsafe { FS_InflateEnd(&mut self.stream) };
        }
    }
}

/// An open file, `qfile_t`.
#[repr(C)]
pub struct File {
    /// C code writes to it directly, so this is the first.
    handle: Handle,
    /// The name in the operating system. `None` for files in archives and data in memory.
    name: Option<PoolText>,
    /// Whether to delete the file at the end.
    remove: bool,
    stream: Stream<'static, PoolBox<Compressed<Zlib>>>,
}

/// The file for the stream, and its name for messages.
struct Named<'a>(&'a mut Handle, Option<&'a PoolText>);

impl Device for Named<'_> {
    fn seek(&mut self, offset: i64, from: From) -> i64 {
        self.0.seek(offset, from)
    }

    fn read(&mut self, out: &mut [u8]) -> i64 {
        self.0.read(out)
    }

    fn write(&mut self, data: &[u8]) -> i64 {
        self.0.write(data)
    }

    fn report(&mut self, problem: Problem) {
        let name = self.1.map_or(c"(null)", PoolText::text);
        // SAFETY: the first format needs a text, the others nothing.
        unsafe {
            match problem {
                Problem::SeekBeforeWriting => {
                    Con_Printf(
                        c"^3WARNING: could not seek in %s.\n".as_ptr(),
                        name.as_ptr(),
                    );
                }
                Problem::SeekToStart => {
                    Con_Printf(c"IMPOSSIBLE: couldn't seek in already opened pk3 file.\n".as_ptr())
                }
                Problem::End => Con_Printf(c"FS_Read: unexpected end of file\n".as_ptr()),
                Problem::Damaged => Con_Printf(c"FS_Read: Can't inflate file\n".as_ptr()),
            }
        }
    }
}

impl File {
    fn read(&mut self, out: &mut [u8]) -> usize {
        self.stream
            .read(&mut Named(&mut self.handle, self.name.as_ref()), out)
    }

    fn write(&mut self, data: &[u8]) -> usize {
        self.stream
            .write(&mut Named(&mut self.handle, self.name.as_ref()), data)
    }

    fn seek(&mut self, offset: i64, from: From) -> bool {
        self.stream.seek(
            &mut Named(&mut self.handle, self.name.as_ref()),
            offset,
            from,
        )
    }
}

/// The pool for everything here.
fn pool() -> Pool {
    // SAFETY: `FS_Init` creates it before anything opens a file, and it exists until the end.
    unsafe { Pool::new(fs_mempool, FILE) }
}

/// The start of `packfile_t`, a file in an archive, and all of it.
#[repr(C)]
pub struct PackedFile {
    name: [c_char; MAX_QPATH],
    flags: c_int,
    offset: i64,
    /// Its size in the archive.
    packed_size: i64,
    /// The size of its contents.
    size: i64,
}

impl PackedFile {
    /// `offset` is where the contents are. Otherwise it is where their description is.
    const TRUE_OFFSET: c_int = 1;
    const COMPRESSED: c_int = 2;
}

/// `pack_t`, an archive.
#[repr(C)]
pub struct Archive {
    path: [c_char; MAX_OSPATH],
    name: [c_char; MAX_QPATH],
    handle: Descriptor,
    ignore_case: bool,
    count: c_int,
    is_directory: bool,
    downloaded: bool,
    files: *mut PackedFile,
}

/// Sizes and places that the oracle compares with C.
pub const LAYOUT: [usize; 8] = [
    size_of::<PackedFile>(),
    offset_of!(PackedFile, offset),
    offset_of!(PackedFile, size),
    size_of::<Archive>(),
    offset_of!(Archive, handle),
    offset_of!(Archive, files),
    size_of::<ZStream>(),
    offset_of!(ZStream, total_out),
];

/// The handle of an archive, which this doesn't close.
struct Shared(ManuallyDrop<Handle>);

impl Shared {
    const fn new(handle: Descriptor) -> Self {
        Self(ManuallyDrop::new(Handle(handle)))
    }
}

/// Finds out where the contents of a file in a ZIP archive are. Prints a message if this isn't
/// possible.
fn find_contents(file: &mut PackedFile, archive: &mut Handle, path: *const c_char) -> bool {
    if file.flags & PackedFile::TRUE_OFFSET != 0 {
        return true;
    }
    if archive.seek(file.offset, From::Start) == -1 {
        // SAFETY: the format needs a text.
        unsafe { Con_Printf(c"Can't seek in package %s\n".as_ptr(), path) };
        return false;
    }
    let mut description = [0; dp_file::zip::DESCRIPTION];
    let count = archive.read(&mut description);
    let start = (count == description.len() as i64).then(|| dp_file::zip::contents(&description));
    let Some(start) = start.flatten() else {
        // SAFETY: the format needs two texts, and the name is terminated.
        unsafe {
            Con_Printf(
                c"Can't retrieve file %s in package %s\n".as_ptr(),
                file.name.as_ptr(),
                path,
            );
        }
        return false;
    };
    file.offset = file.offset.wrapping_add(start);
    file.flags |= PackedFile::TRUE_OFFSET;
    true
}

/// Opens a file in an archive. Returns null and prints a message if this isn't possible.
///
/// # Safety
///
/// `archive` must be an open archive that has this file.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn FS_OpenPackedFile(archive: *mut Archive, place: c_int) -> *mut File {
    // SAFETY: the caller guarantees this. Nothing else uses the file's entry meanwhile.
    let (path, mut shared, entry) = unsafe {
        let path = (&raw const (*archive).path).cast::<c_char>();
        let entry = &mut *(*archive).files.offset(place as isize);
        (path, Shared::new((*archive).handle), entry)
    };
    if !find_contents(entry, &mut shared.0, path) {
        return ptr::null_mut();
    }
    let name = entry.name.as_ptr();
    let is_compressed = entry.flags & PackedFile::COMPRESSED != 0;
    // SAFETY: this needs nothing, and the format a text.
    unsafe {
        if is_compressed && !FS_ZlibLoaded() {
            Con_Printf(
                c"^3WARNING: can't open the compressed file %s\nYou need the Zlib DLL to use compressed files\n"
                    .as_ptr(),
                name,
            );
            return ptr::null_mut();
        }
    }
    // Both handles have the same position.
    if shared.0.seek(entry.offset, From::Start) == -1 {
        // SAFETY: the format needs two texts and two numbers.
        unsafe {
            Con_Printf(
                c"FS_OpenPackedFile: can't lseek to %s in %s (offset: %08x%08x)\n".as_ptr(),
                name,
                path,
                (entry.offset >> 32) as c_uint,
                entry.offset as c_uint,
            );
        }
        return ptr::null_mut();
    }
    // SAFETY: a C string, and bad handles only fail.
    let Some(handle) = Handle::new(unsafe { FS_DuplicateHandle(path, shared.0.0) }) else {
        // SAFETY: the format needs a text.
        unsafe {
            Con_Printf(
                c"FS_OpenPackedFile: can't dup package's handle (pack: %s)\n".as_ptr(),
                path,
            );
        }
        return ptr::null_mut();
    };
    let source = if is_compressed {
        let size = u64::try_from(entry.packed_size).unwrap_or(0);
        let mut data = PoolBox::new(pool(), Compressed::new(Zlib::new(), size));
        // SAFETY: it doesn't move, because it has memory of its own, and only `File` gets it.
        if !unsafe { data.inflater().start() } {
            // SAFETY: the format needs a text.
            unsafe {
                Con_Printf(
                    c"FS_OpenPackedFile: inflate init error (file: %s)\n".as_ptr(),
                    name,
                );
            }
            return ptr::null_mut();
        }
        Source::Compressed(data)
    } else {
        Source::Plain
    };
    open(File {
        handle,
        name: None,
        remove: false,
        stream: Stream::new(source, entry.offset, entry.size),
    })
}

/// Gives a file to C code.
fn open(file: File) -> *mut File {
    PoolBox::new(pool(), file).into_raw().as_ptr()
}

/// Opens a file of the operating system. The mode is as for `fopen`. Returns null if this isn't
/// possible.
///
/// # Safety
///
/// Both must be C strings.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn FS_SysOpen(
    path: *const c_char,
    mode: *const c_char,
    nonblocking: bool,
) -> *mut File {
    // SAFETY: the caller guarantees both texts.
    let (handle, path, mode) = unsafe {
        let handle = FS_SysOpenFD(path, mode, nonblocking);
        (handle, CStr::from_ptr(path), *mode as u8)
    };
    let Some(mut handle) = Handle::new(handle) else {
        return ptr::null_mut();
    };
    let length = handle.seek(0, From::End);
    let mut stream = Stream::new(Source::Plain, 0, length);
    if mode == b'a' {
        stream.append();
    } else {
        handle.seek(0, From::Start);
    }
    open(File {
        handle,
        name: Some(PoolText::new(pool(), path)),
        remove: false,
        stream,
    })
}

/// Makes a file of data in memory.
///
/// # Safety
///
/// The data must have this size, and not change until the file is closed.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn FS_FileFromData(data: *const u8, size: usize, _quiet: bool) -> *mut File {
    // SAFETY: the caller guarantees this.
    let data: &'static [u8] = unsafe { raw::slice(data, size) };
    open(File {
        handle: Handle(-1),
        name: None,
        remove: false,
        stream: Stream::new(Source::Memory(data), 0, size as i64),
    })
}

/// Closes a file. Returns -1 if there was an error, but it can't be used anymore then, either, and
/// isn't deleted.
///
/// # Safety
///
/// `file` must be open. All functions below need this, too.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn FS_Close(file: *mut File) -> c_int {
    let Some(file) = NonNull::new(file) else {
        return EOF;
    };
    // SAFETY: the caller guarantees that it is one of ours, and doesn't use it anymore.
    let mut file = unsafe { PoolBox::from_raw(file) };
    let handle = core::mem::replace(&mut file.handle, Handle(-1));
    if handle.0 != -1 && !handle.close() {
        return EOF;
    }
    if let Some(name) = file.name.as_ref().filter(|_| file.remove) {
        // SAFETY: a C string. Something else can have deleted the file already.
        unsafe { remove(name.text().as_ptr()) };
    }
    0
}

/// Deletes the file when it is closed.
///
/// # Safety
///
/// As for [`FS_Close`].
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn FS_RemoveOnClose(file: *mut File) {
    // SAFETY: the caller guarantees this.
    unsafe { (*file).remove = true };
}

/// Writes data at the current position. Returns how much was written.
///
/// # Safety
///
/// As for [`FS_Close`], and the data must have this size.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn FS_Write(file: *mut File, data: *const c_void, size: usize) -> i64 {
    // SAFETY: the caller guarantees this.
    unsafe { (*file).write(raw::slice(data.cast(), size)) as i64 }
}

/// Reads up to so many bytes. Returns how many.
///
/// # Safety
///
/// As for [`FS_Close`], and the buffer must have this size.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn FS_Read(file: *mut File, buffer: *mut c_void, size: usize) -> i64 {
    // SAFETY: the caller guarantees this. Null has the size 0.
    unsafe {
        let size = if buffer.is_null() { 0 } else { size };
        (*file).read(raw::slice_mut(buffer.cast(), size)) as i64
    }
}

/// Writes a text. Returns how much was written.
///
/// # Safety
///
/// As for [`FS_Close`], and `text` must be a C string.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn FS_Print(file: *mut File, text: *const c_char) -> c_int {
    // SAFETY: the caller guarantees this.
    unsafe { (*file).write(CStr::from_ptr(text).to_bytes()) as c_int }
}

/// Reads a byte. Returns -1 at the end.
///
/// # Safety
///
/// As for [`FS_Close`].
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn FS_Getc(file: *mut File) -> c_int {
    let mut byte = [0];
    // SAFETY: the caller guarantees this.
    match unsafe { (*file).read(&mut byte) } {
        1 => byte[0].into(),
        _ => EOF,
    }
}

/// Puts a byte back, which is the next one to read then. Returns it, or -1 if there is one already.
///
/// # Safety
///
/// As for [`FS_Close`].
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn FS_UnGetc(file: *mut File, byte: u8) -> c_int {
    // SAFETY: the caller guarantees this.
    if unsafe { (*file).stream.put_back(byte) } {
        byte.into()
    } else {
        EOF
    }
}

/// Goes to a position, as `fseek` does. Returns -1 if that isn't possible.
///
/// # Safety
///
/// As for [`FS_Close`].
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn FS_Seek(file: *mut File, offset: i64, whence: c_int) -> c_int {
    let from = match whence {
        0 => From::Start,
        1 => From::Current,
        2 => From::End,
        _ => return -1,
    };
    // SAFETY: the caller guarantees this.
    if unsafe { (*file).seek(offset, from) } {
        0
    } else {
        -1
    }
}

/// The current position.
///
/// # Safety
///
/// As for [`FS_Close`].
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn FS_Tell(file: *mut File) -> i64 {
    // SAFETY: the caller guarantees this.
    unsafe { (*file).stream.tell() }
}

/// The size of the contents. Negative if it isn't known.
///
/// # Safety
///
/// As for [`FS_Close`].
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn FS_FileSize(file: *mut File) -> i64 {
    // SAFETY: the caller guarantees this.
    unsafe { (*file).stream.len() }
}

/// Forgets what was read in advance.
///
/// # Safety
///
/// As for [`FS_Close`].
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn FS_Purge(file: *mut File) {
    // SAFETY: the caller guarantees this.
    unsafe { (*file).stream.purge() };
}

/// Reads all of a file and closes it. The result is one byte longer, a zero.
///
/// # Safety
///
/// `file` must be open or null, `path` a C string, `pool` a memory pool, and `size` null or
/// writable.
unsafe fn load(
    file: *mut File,
    path: *const c_char,
    pool: *mut c_void,
    quiet: bool,
    size: *mut i64,
) -> *mut u8 {
    // SAFETY: the caller guarantees all of this.
    unsafe {
        let mut length = 0;
        let mut contents = ptr::null_mut();
        if let Some(file) = NonNull::new(file) {
            let mut file = PoolBox::from_raw(file);
            length = file.stream.len();
            let Ok(count) = usize::try_from(length) else {
                let quiet = if quiet { c"true" } else { c"false" };
                Con_Printf(
                    c"FS_LoadFile(\"%s\", pool, %s, filesizepointer): trying to open a non-regular file\n"
                        .as_ptr(),
                    path,
                    quiet.as_ptr(),
                );
                return ptr::null_mut();
            };
            let mut data = PoolBytes::new(Pool::new(pool, FILE), count.saturating_add(1));
            file.read(&mut data[..count]);
            drop(file);
            if developer_loadfile.integer != 0 {
                Con_Printf(
                    c"loaded file \"%s\" (%u bytes)\n".as_ptr(),
                    path,
                    length as c_uint,
                );
            }
            contents = data.into_raw();
        }
        if !size.is_null() {
            *size = length;
        }
        contents
    }
}

/// Loads a file of the game, which can be in an archive, and adds a zero byte. The caller frees it.
/// Returns null if there is none. The size isn't set if it isn't a regular file.
///
/// # Safety
///
/// `path` must be a C string, `pool` a memory pool, and `size` null or writable.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn FS_LoadFile(
    path: *const c_char,
    pool: *mut c_void,
    quiet: bool,
    size: *mut i64,
) -> *mut u8 {
    // SAFETY: the caller guarantees this.
    unsafe {
        load(
            FS_OpenVirtualFile(path, quiet).cast(),
            path,
            pool,
            quiet,
            size,
        )
    }
}

/// The same for a file of the operating system.
///
/// # Safety
///
/// As for [`FS_LoadFile`].
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn FS_SysLoadFile(
    path: *const c_char,
    pool: *mut c_void,
    quiet: bool,
    size: *mut i64,
) -> *mut u8 {
    // SAFETY: the caller guarantees this.
    unsafe {
        load(
            FS_SysOpen(path, c"rb".as_ptr(), false),
            path,
            pool,
            quiet,
            size,
        )
    }
}

/// Writes a file in the directory for new files. Returns whether it could be opened.
///
/// # Safety
///
/// `path` must be a C string, and both lists must have `count` entries, for data of these sizes.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn FS_WriteFileInBlocks(
    path: *const c_char,
    data: *const *const c_void,
    sizes: *const i64,
    count: usize,
) -> bool {
    // SAFETY: the caller guarantees all of this.
    unsafe {
        let Some(file) = NonNull::new(FS_OpenRealFile(path, c"wb".as_ptr(), false).cast::<File>())
        else {
            Con_Printf(c"FS_WriteFile: failed on %s\n".as_ptr(), path);
            return false;
        };
        let mut file = PoolBox::from_raw(file);
        let (data, sizes) = (raw::slice(data, count), raw::slice(sizes, count));
        let size = sizes
            .iter()
            .fold(0_i64, |sum, &size| sum.wrapping_add(size));
        Con_DPrintf(
            c"FS_WriteFile: %s (%u bytes)\n".as_ptr(),
            path,
            size as c_uint,
        );
        for (&data, &size) in data.iter().zip(sizes) {
            file.write(raw::slice(data.cast(), usize::try_from(size).unwrap_or(0)));
        }
        true
    }
}

/// The same for data in one piece.
///
/// # Safety
///
/// As for [`FS_WriteFileInBlocks`].
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn FS_WriteFile(path: *const c_char, data: *const c_void, size: i64) -> bool {
    // SAFETY: the caller guarantees this.
    unsafe { FS_WriteFileInBlocks(path, &data, &size, 1) }
}

/// Prints a message that needs nothing.
fn print(text: &'static CStr) {
    // SAFETY: a C string.
    unsafe { engine::Con_Print(text.as_ptr()) };
}

/// Copies data to a pool for C code. Returns null if it is empty.
///
/// # Safety
///
/// `pool` must be a memory pool, and `size` writable.
unsafe fn give(data: &[u8], pool: *mut c_void, size: *mut usize) -> Option<*mut u8> {
    if data.is_empty() {
        return None;
    }
    // SAFETY: the caller guarantees both.
    unsafe {
        let mut copy = PoolBytes::new(Pool::new(pool, FILE), data.len());
        copy.copy_from_slice(data);
        *size = data.len();
        Some(copy.into_raw())
    }
}

/// Ends the compression when it is dropped. As [`Zlib`], this must not move once it has been started,
/// not even to `drop`: zlib wouldn't free its memory.
struct Deflating(ZStream);

impl Drop for Deflating {
    fn drop(&mut self) {
        // SAFETY: the stream has been started. A second call only fails.
        unsafe { FS_DeflateEnd(&mut self.0) };
    }
}

/// Compresses data, without a header. Returns null and prints a message if this isn't possible, or if
/// it doesn't get smaller.
///
/// # Safety
///
/// The data must have this size, `pool` must be a memory pool, and `deflated_size` writable.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn FS_Deflate(
    data: *const u8,
    size: usize,
    deflated_size: *mut usize,
    level: c_int,
    pool: *mut c_void,
) -> *mut u8 {
    // SAFETY: the caller guarantees this.
    unsafe { *deflated_size = 0 };
    // SAFETY: this needs nothing.
    if !unsafe { FS_ZlibLoaded() } {
        return ptr::null_mut();
    }
    let mut stream = Deflating(ZStream::new());
    // SAFETY: the stream is new, and doesn't move while it is used.
    if unsafe { FS_DeflateInit(&mut stream.0, level.max(-1)) } != Z_OK {
        print(c"FS_Deflate: deflate init error!\n");
        return ptr::null_mut();
    }
    if size == 0 {
        print(c"FS_Deflate: not enough memory in tempmempool!\n");
        return ptr::null_mut();
    }
    // SAFETY: the caller guarantees the data, and the pool always exists.
    let (data, mut out) = unsafe {
        (
            raw::slice(data, size),
            PoolBytes::new(Pool::new(tempmempool, FILE), size),
        )
    };
    let (result, Progress { made, .. }) = stream.0.run(FS_DeflateMore, data, &mut out, Z_FINISH);
    if result != Z_STREAM_END {
        print(c"FS_Deflate: deflate failed!\n");
        return ptr::null_mut();
    }
    if made >= size {
        print(c"FS_Deflate: deflate is useless on this data!\n");
        return ptr::null_mut();
    }
    // SAFETY: the caller guarantees both.
    unsafe { give(&out[..made], pool, deflated_size) }.unwrap_or(ptr::null_mut())
}

/// Decompresses data without a header. Returns null and prints a message if this isn't possible, or if
/// there is nothing in it.
///
/// # Safety
///
/// The data must have this size, `pool` must be a memory pool, and `inflated_size` writable.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn FS_Inflate(
    data: *const u8,
    size: usize,
    inflated_size: *mut usize,
    pool: *mut c_void,
) -> *mut u8 {
    // SAFETY: the caller guarantees this.
    let mut data = unsafe {
        *inflated_size = 0;
        raw::slice(data, size)
    };
    // SAFETY: this needs nothing.
    if !unsafe { FS_ZlibLoaded() } {
        return ptr::null_mut();
    }
    let mut zlib = Zlib::new();
    // SAFETY: it stays here until the end.
    if !unsafe { zlib.start() } {
        print(c"FS_Inflate: inflate init error!\n");
        return ptr::null_mut();
    }
    let mut out = Vec::new();
    loop {
        let mut part = [0; BUFFER];
        let (result, Progress { used, made }) =
            zlib.stream.run(FS_InflateMore, data, &mut part, Z_NO_FLUSH);
        if result != Z_OK && result != Z_STREAM_END {
            print(match result {
                Z_STREAM_ERROR => c"FS_Inflate: stream error!\n",
                Z_DATA_ERROR => c"FS_Inflate: data error!\n",
                Z_MEM_ERROR => c"FS_Inflate: mem error!\n",
                Z_BUF_ERROR => c"FS_Inflate: buf error!\n",
                _ => c"FS_Inflate: unknown error!\n",
            });
            // SAFETY: the format needs a number.
            unsafe {
                Con_Printf(
                    c"Error after inflating %u bytes\n".as_ptr(),
                    zlib.stream.total_in as c_uint,
                );
            }
            return ptr::null_mut();
        }
        let is_full = out.len() > c_int::MAX as usize - BUFFER;
        if is_full || out.try_reserve(made).is_err() {
            out.clear();
            break;
        }
        out.extend_from_slice(&part[..made]);
        data = &data[used..];
        if result == Z_STREAM_END {
            break;
        }
    }
    // SAFETY: the caller guarantees both.
    unsafe { give(&out, pool, inflated_size) }.unwrap_or_else(|| {
        print(c"FS_Inflate: not enough memory in target mempool!\n");
        ptr::null_mut()
    })
}
