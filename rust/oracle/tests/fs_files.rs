//! The part of `fs.c` about open files against its Rust replacement, with real files.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::fs;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use dp_ffi::fs_files::*;
use dp_oracle::com_ents4::oracle_allocations;
use dp_oracle::fs_files::*;
use dp_oracle::{Rng, console};

/// What the game finds, and whether zlib is there, are the same for all threads.
static GLOBAL: Mutex<()> = Mutex::new(());

/// Prepares both versions, see [`oracle_prepare_files`].
fn prepare(zlib: bool, messages: bool, found: &CStr, written: &CStr) -> MutexGuard<'static, ()> {
    let guard = GLOBAL.lock().unwrap_or_else(PoisonError::into_inner);
    // SAFETY: C strings, and this thread has the lock.
    unsafe {
        oracle_prepare_files(
            zlib,
            messages.into(),
            found.as_ptr(),
            written.as_ptr(),
            FS_SysOpen,
        );
    }
    console();
    guard
}

fn usual() -> MutexGuard<'static, ()> {
    prepare(true, false, c"", c"")
}

/// How many blocks of memory this thread has.
fn allocations() -> c_int {
    // SAFETY: it only returns a number.
    unsafe { oracle_allocations() }
}

/// A file that is deleted with this.
struct Temporary(PathBuf, CString);

impl Temporary {
    fn new(contents: Option<&[u8]>) -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let number = COUNT.fetch_add(1, Ordering::Relaxed);
        let name = format!("dp-oracle-{}-{number}", std::process::id());
        let path = std::env::temp_dir().join(name);
        if let Some(contents) = contents {
            fs::write(&path, contents).unwrap();
        }
        let text = CString::new(path.to_str().unwrap()).unwrap();
        Self(path, text)
    }

    fn contents(&self) -> Option<Vec<u8>> {
        fs::read(&self.0).ok()
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// The same file, open in both versions.
struct Both(*mut CFile, *mut File);

/// Compares two results and the messages.
#[track_caller]
fn same<T: PartialEq + std::fmt::Debug>(c: impl FnOnce() -> T, rust: impl FnOnce() -> T) -> T {
    let (c, c_text) = (c(), console());
    let (rust, text) = (rust(), console());
    assert_eq!(rust, c);
    assert_eq!(text, c_text);
    c
}

impl Both {
    /// Checks that both could open it, or neither.
    fn new(c: impl FnOnce() -> *mut CFile, rust: impl FnOnce() -> *mut File) -> Option<Self> {
        let (c, c_text) = (c(), console());
        let (rust, text) = (rust(), console());
        assert_eq!(rust.is_null(), c.is_null());
        assert_eq!(text, c_text);
        (!c.is_null()).then_some(Self(c, rust))
    }

    /// Opens two files of the operating system, whose names are left out in the messages.
    fn open(c: &Temporary, rust: &Temporary, mode: &CStr) -> Option<Self> {
        // SAFETY: C strings.
        unsafe {
            Self::new(
                || c_FS_SysOpen(c.1.as_ptr(), mode.as_ptr(), false),
                || FS_SysOpen(rust.1.as_ptr(), mode.as_ptr(), false),
            )
        }
    }

    fn data(data: &[u8]) -> Self {
        // SAFETY: the tests close it before the data ends.
        unsafe {
            Self::new(
                || c_FS_FileFromData(data.as_ptr(), data.len(), false),
                || FS_FileFromData(data.as_ptr(), data.len(), false),
            )
            .unwrap()
        }
    }

    #[track_caller]
    fn read(&self, size: usize) -> (i64, Vec<u8>) {
        let run = |read: &dyn Fn(*mut c_void) -> i64| {
            let mut out = vec![0x5c; size + 3];
            let count = read(out.as_mut_ptr().cast());
            assert_eq!(out[size..], [0x5c; 3]);
            (count, out)
        };
        // SAFETY: the files are open, and the buffers have these sizes.
        unsafe {
            let (count, out) = same(
                || run(&|out| c_FS_Read(self.0, out, size)),
                || run(&|out| FS_Read(self.1, out, size)),
            );
            (count, out)
        }
    }

    #[track_caller]
    fn write(&self, data: &[u8]) -> i64 {
        let (start, size) = (data.as_ptr().cast(), data.len());
        // SAFETY: the files are open, and the buffers have these sizes.
        unsafe {
            same(
                || c_FS_Write(self.0, start, size),
                || FS_Write(self.1, start, size),
            )
        }
    }

    #[track_caller]
    fn seek(&self, offset: i64, whence: c_int) -> c_int {
        // SAFETY: the files are open, and the buffers have these sizes.
        unsafe {
            same(
                || c_FS_Seek(self.0, offset, whence),
                || FS_Seek(self.1, offset, whence),
            )
        }
    }

    #[track_caller]
    fn getc(&self) -> c_int {
        // SAFETY: the files are open, and the buffers have these sizes.
        unsafe { same(|| c_FS_Getc(self.0), || FS_Getc(self.1)) }
    }

    #[track_caller]
    fn put_back(&self, byte: u8) -> c_int {
        // SAFETY: the files are open, and the buffers have these sizes.
        unsafe { same(|| c_FS_UnGetc(self.0, byte), || FS_UnGetc(self.1, byte)) }
    }

    #[track_caller]
    fn print(&self, text: &CStr) -> c_int {
        let text = text.as_ptr();
        // SAFETY: the files are open, and the buffers have these sizes.
        unsafe { same(|| c_FS_Print(self.0, text), || FS_Print(self.1, text)) }
    }

    fn purge(&self) {
        // SAFETY: the files are open, and the buffers have these sizes.
        unsafe {
            c_FS_Purge(self.0);
            FS_Purge(self.1);
        }
    }

    fn remove(&self) {
        // SAFETY: the files are open, and the buffers have these sizes.
        unsafe {
            c_FS_RemoveOnClose(self.0);
            FS_RemoveOnClose(self.1);
        }
    }

    /// Compares the position and the size.
    #[track_caller]
    fn check(&self) -> [i64; 2] {
        // SAFETY: the files are open, and the buffers have these sizes.
        unsafe {
            same(
                || [c_FS_Tell(self.0), c_FS_FileSize(self.0)],
                || [FS_Tell(self.1), FS_FileSize(self.1)],
            )
        }
    }

    #[track_caller]
    fn close(self) -> c_int {
        // SAFETY: the files are open, and the buffers have these sizes.
        unsafe { same(|| c_FS_Close(self.0), || FS_Close(self.1)) }
    }
}

/// Data with parts that repeat, as in most files.
fn contents(rng: &mut Rng, size: usize) -> Vec<u8> {
    let mut data = Vec::with_capacity(size);
    while data.len() < size {
        let count = (1 + rng.below(700)).min(size - data.len());
        match rng.below(4) {
            0 => data.extend(rng.bytes(count)),
            1 => data.resize(data.len() + count, rng.below(256) as u8),
            _ if data.is_empty() => data.push(b'x'),
            _ => {
                let start = rng.below(data.len());
                let end = data.len().min(start + count);
                data.extend_from_within(start..end);
            }
        }
    }
    data
}

/// Sizes near those where the code decides something, and others.
fn size(rng: &mut Rng) -> usize {
    match rng.below(8) {
        0 => 0,
        1 => [1023, 1024, 1025, 2047, 2048, 2049, 4096, 4097][rng.below(8)],
        2 => rng.below(9000),
        3 => rng.below(2100),
        _ => rng.below(80),
    }
}

/// Does random things with a file. In files that aren't regular ones, writing isn't tried.
#[track_caller]
fn use_it(rng: &mut Rng, file: &Both, length: usize, writes: bool, steps: usize) {
    for _ in 0..steps {
        match rng.below(12) {
            0..=3 => {
                let size = size(rng);
                file.read(size);
            }
            4 => {
                file.getc();
            }
            5 => {
                file.put_back(rng.below(256) as u8);
            }
            6 | 7 => {
                let whence = rng.below(3) as c_int;
                let range = length as i64 + 40;
                let mut offset = rng.below(range as usize) as i64 - 20;
                match whence {
                    1 => offset = [offset / 2, -offset / 2, offset % 50 - 25][rng.below(3)],
                    2 => offset = -offset,
                    _ => {}
                }
                file.seek(offset, whence);
            }
            8 => {
                let whence = rng.below(7) as c_int - 2;
                file.seek(0, whence);
            }
            9 if rng.below(4) == 0 => file.purge(),
            10 if writes => {
                let size = size(rng);
                file.write(&contents(rng, size));
            }
            11 if writes => {
                file.print(&CString::new(format!("text {}", rng.below(1000))).unwrap());
            }
            _ => {}
        }
        file.check();
    }
}

#[test]
fn the_layouts_are_the_same() {
    let mut layout = [0; LAYOUT.len()];
    // SAFETY: it writes as many.
    unsafe { oracle_file_layout(layout.as_mut_ptr()) };
    assert_eq!(layout, LAYOUT);
}

#[test]
fn files_of_the_operating_system() {
    let _guard = usual();
    let mut rng = Rng(0xf11e);
    let start = allocations();
    let mut opened = 0;
    for round in 0..600 {
        let length = size(&mut rng) * (1 + round % 3);
        let data = contents(&mut rng, length);
        let exists = rng.below(8) != 0;
        let files = [(); 2].map(|()| Temporary::new(exists.then_some(&data)));
        let mode = [c"rb", c"rb", c"r+b", c"wb", c"w+b", c"ab", c"a+b"][rng.below(7)];
        let Some(file) = Both::open(&files[0], &files[1], mode) else {
            assert!(!exists);
            continue;
        };
        opened += 1;
        file.check();
        use_it(&mut rng, &file, length, true, 40);
        let remove = rng.below(5) == 0;
        if remove {
            file.remove();
        }
        assert_eq!(file.close(), 0);
        let [c, rust] = files.map(|file| file.contents());
        assert!(rust == c, "{mode:?}");
        assert_eq!(c.is_none(), remove);
    }
    assert!(opened > 500);
    assert_eq!(allocations(), start);
}

#[test]
fn data_in_memory() {
    let _guard = usual();
    let mut rng = Rng(0xda7a);
    for _ in 0..400 {
        let length = size(&mut rng);
        let data = contents(&mut rng, length);
        let file = Both::data(&data);
        assert_eq!(file.check(), [0, length as i64]);
        use_it(&mut rng, &file, length, false, 40);
        assert_eq!(file.close(), 0);
    }
}

/// An archive for both versions.
struct Archives([*mut Archive; 2]);

impl Archives {
    fn new(path: &CStr, offset: usize, packed: usize, size: usize, flags: c_int) -> Self {
        let sizes = [offset, packed, size].map(|size| size as i64);
        // SAFETY: C strings.
        Self([(); 2].map(|()| unsafe {
            oracle_open_archive(
                path.as_ptr(),
                c"maps/a.bsp".as_ptr(),
                sizes[0],
                sizes[1],
                sizes[2],
                flags,
            )
        }))
    }

    #[track_caller]
    fn open(&self) -> Option<Both> {
        // SAFETY: each has one file.
        unsafe {
            Both::new(
                || c_FS_OpenPackedFile(self.0[0], 0),
                || FS_OpenPackedFile(self.0[1], 0),
            )
        }
    }
}

impl Drop for Archives {
    fn drop(&mut self) {
        for archive in self.0 {
            // SAFETY: it is open.
            unsafe { oracle_close_archive(archive) };
        }
    }
}

/// The description of a file, and its name and extra data.
fn description(name: &[u8], extra: &[u8]) -> Vec<u8> {
    let mut data = b"PK\x03\x04".to_vec();
    data.resize(26, 0x33);
    data.extend((name.len() as u16).to_le_bytes());
    data.extend((extra.len() as u16).to_le_bytes());
    data.extend(name);
    data.extend(extra);
    data
}

const TRUE_OFFSET: c_int = 1;
const COMPRESSED: c_int = 2;

/// Takes memory from one of the versions, checks the zero behind it if there is one, and frees it.
unsafe fn taken(data: *mut u8, size: i64, terminated: bool) -> Option<Vec<u8>> {
    // SAFETY: the caller guarantees that it is a block with this size.
    unsafe {
        if data.is_null() {
            return None;
        }
        let copy = std::slice::from_raw_parts(data, size as usize).to_vec();
        if terminated {
            assert_eq!(*data.add(size as usize), 0);
        }
        dp_oracle::wad::_Mem_Free(data.cast(), c"test".as_ptr(), 0);
        Some(copy)
    }
}

/// Compresses data with both versions. `None` if it doesn't get smaller.
#[track_caller]
fn deflate(data: &[u8], level: c_int) -> Option<Vec<u8>> {
    // SAFETY: the data has this size.
    unsafe {
        let pool = fs_mempool;
        let run = |function: unsafe extern "C" fn(
            *const u8,
            usize,
            *mut usize,
            c_int,
            *mut c_void,
        ) -> *mut u8| {
            let mut size = 77;
            let result = function(data.as_ptr(), data.len(), &mut size, level, pool);
            (taken(result, size as i64, false), size)
        };
        same(|| run(c_FS_Deflate), || run(FS_Deflate)).0
    }
}

#[track_caller]
fn inflate(data: &[u8]) -> Option<Vec<u8>> {
    // SAFETY: the data has this size.
    unsafe {
        let pool = fs_mempool;
        let run = |function: unsafe extern "C" fn(
            *const u8,
            usize,
            *mut usize,
            *mut c_void,
        ) -> *mut u8| {
            let mut size = 77;
            let result = function(data.as_ptr(), data.len(), &mut size, pool);
            (taken(result, size as i64, false), size)
        };
        same(|| run(c_FS_Inflate), || run(FS_Inflate)).0
    }
}

#[test]
fn files_in_archives() {
    let _guard = usual();
    let mut rng = Rng(0xa7c417e);
    let start = allocations();
    let mut compressed = 0;
    for round in 0..500 {
        let length = size(&mut rng) * (1 + round % 5);
        let data = contents(&mut rng, length);
        let packed = deflate(&data, 6).filter(|_| rng.below(3) != 0);
        let mut flags = 0;
        if packed.is_some() {
            flags |= COMPRESSED;
            compressed += 1;
        }
        let packed = packed.unwrap_or_else(|| data.clone());

        let before = rng.below(3000);
        let mut archive = rng.bytes(before);
        if rng.below(4) == 0 {
            flags |= TRUE_OFFSET;
        } else {
            let extra = rng.below(200);
            archive.extend(description(b"maps/a.bsp", &rng.bytes(extra)));
        }
        archive.extend(&packed);
        let after = rng.below(3000);
        archive.extend(rng.bytes(after));

        let file = Temporary::new(Some(&archive));
        let archives = Archives::new(&file.1, before, packed.len(), length, flags);
        // The second time, the place is known already.
        for _ in 0..2 {
            let file = archives.open().unwrap();
            assert_eq!(file.check(), [0, length as i64]);
            use_it(&mut rng, &file, length, false, 25);
            assert_eq!(file.close(), 0);
        }
        // All of it at once.
        let file = archives.open().unwrap();
        let (count, out) = file.read(length);
        assert_eq!(count, length as i64);
        assert_eq!(out[..length], data);
        assert_eq!(file.getc(), -1);
        assert_eq!(file.close(), 0);
    }
    assert!(compressed > 150);
    assert_eq!(allocations(), start);
}

/// Two open files of the same archive share the position of the handle.
#[test]
fn files_of_an_archive_at_the_same_time() {
    let _guard = usual();
    let mut rng = Rng(0x5a3e);
    let data = contents(&mut rng, 30_000);
    let packed = deflate(&data, 9).unwrap();
    let mut archive = packed.clone();
    archive.extend(&data);
    let file = Temporary::new(Some(&archive));
    let flags = TRUE_OFFSET | COMPRESSED;
    let first = Archives::new(&file.1, 0, packed.len(), data.len(), flags);
    let second = Archives::new(&file.1, packed.len(), data.len(), data.len(), TRUE_OFFSET);
    let files = [&first, &first, &second, &second].map(|archive| archive.open().unwrap());
    for _ in 0..600 {
        let file = &files[rng.below(4)];
        use_it(&mut rng, file, data.len(), false, 1);
    }
    for file in files {
        file.close();
    }
}

#[test]
fn archives_that_cannot_be_opened() {
    let archive = Temporary::new(Some(&description(b"maps/a.bsp", b"")));
    let short = Temporary::new(Some(b"PK\x03\x04"));
    let other = Temporary::new(Some(&[7; 50]));
    let start = allocations();
    {
        let _guard = usual();
        for file in [&short, &other] {
            assert!(Archives::new(&file.1, 0, 5, 5, 0).open().is_none());
        }
        // Before the start of the file.
        let archives = Archives::new(&archive.1, usize::MAX, 5, 5, 0);
        assert!(archives.open().is_none());
        let archives = Archives::new(&archive.1, usize::MAX - 4, 5, 5, TRUE_OFFSET);
        assert!(archives.open().is_none());
        // It isn't there.
        let archives = Archives::new(c"/nothing/here", 0, 5, 5, 0);
        assert!(archives.open().is_none());
    }
    let _guard = prepare(false, false, c"", c"");
    let archives = Archives::new(&archive.1, 0, 5, 5, COMPRESSED);
    assert!(archives.open().is_none());
    // The others don't need zlib.
    let file = Archives::new(&archive.1, 0, 0, 0, 0).open().unwrap();
    assert_eq!(file.getc(), -1);
    file.close();
    assert_eq!(allocations(), start);
}

#[test]
fn compressed_data() {
    let mut rng = Rng(0x21b);
    let start = allocations();
    {
        let _guard = usual();
        let mut smaller = 0;
        for round in 0..400 {
            let length = size(&mut rng) * (1 + round % 20);
            let data = contents(&mut rng, length);
            let level = rng.below(12) as c_int - 1;
            let Some(packed) = deflate(&data, level) else {
                continue;
            };
            smaller += 1;
            assert_eq!(inflate(&packed), Some(data));
        }
        assert!(smaller > 150);
        // Repeated bytes get much smaller, so the result grows a few times.
        let data = vec![b'z'; 3_000_000];
        let packed = deflate(&data, 9).unwrap();
        assert!(packed.len() < 4000);
        assert!(inflate(&packed) == Some(data));
        assert_eq!(inflate(&[]), None);
        assert_eq!(inflate(&[0xff; 20]), None);
    }
    let _guard = prepare(false, false, c"", c"");
    assert_eq!(deflate(&[0; 1000], 6), None);
    assert_eq!(inflate(&[3, 0]), None);
    assert_eq!(allocations(), start);
}

type Load = unsafe extern "C" fn(*const c_char, *mut c_void, bool, *mut i64) -> *mut u8;

/// Loads a file, with and without asking for its size.
#[track_caller]
fn load(c: Load, rust: Load, path: &CStr, quiet: bool) -> Option<Vec<u8>> {
    // SAFETY: a C string, and a pool.
    unsafe {
        let pool = fs_mempool;
        let run = |function: Load| {
            let mut size = -9;
            let data = function(path.as_ptr(), pool, quiet, &mut size);
            let data = taken(data, size, true);
            let again = function(path.as_ptr(), pool, quiet, null_mut());
            assert_eq!(taken(again, size, true), data);
            (data, size)
        };
        same(|| run(c), || run(rust)).0
    }
}

#[test]
fn whole_files() {
    let mut rng = Rng(0x10ad);
    let start = allocations();
    for round in 0..60 {
        let length = size(&mut rng) * (1 + round % 30);
        let data = contents(&mut rng, length);
        let file = Temporary::new(Some(&data));
        let nothing = Temporary::new(None);
        let _guard = prepare(true, round % 2 == 0, &file.1, c"");
        let found = load(c_FS_LoadFile, FS_LoadFile, c"maps/b.bsp", round % 3 == 0);
        assert!(found.as_ref() == Some(&data));
        let found = load(c_FS_SysLoadFile, FS_SysLoadFile, &file.1, true);
        assert!(found == Some(data));
        let found = load(c_FS_SysLoadFile, FS_SysLoadFile, &nothing.1, true);
        assert_eq!(found, None);
    }
    let _guard = prepare(true, true, c"", c"");
    let found = load(c_FS_LoadFile, FS_LoadFile, c"nothing", false);
    assert_eq!(found, None);
    assert_eq!(allocations(), start);
}

#[test]
fn writing_whole_files() {
    let mut rng = Rng(0x3417e);
    let start = allocations();
    for _ in 0..80 {
        let file = Temporary::new((rng.below(2) == 0).then_some(b"it was here before"));
        let _guard = prepare(true, false, c"", &file.1);
        let blocks: Vec<_> = (0..rng.below(6))
            .map(|_| {
                let size = size(&mut rng);
                contents(&mut rng, size)
            })
            .collect();
        let starts: Vec<_> = blocks.iter().map(|b| b.as_ptr().cast()).collect();
        let sizes: Vec<_> = blocks.iter().map(|b| b.len() as i64).collect();
        let (starts, sizes, count) = (starts.as_ptr(), sizes.as_ptr(), blocks.len());
        let path = c"data/x.txt".as_ptr();
        let written = |done: bool| (done, file.contents());
        // SAFETY: the lists have as many entries, for data with these sizes.
        let (done, contents) = unsafe {
            same(
                || written(c_FS_WriteFileInBlocks(path, starts, sizes, count)),
                || written(FS_WriteFileInBlocks(path, starts, sizes, count)),
            )
        };
        assert!(done && contents == Some(blocks.concat()));
        let all = blocks.concat();
        let (data, size) = (all.as_ptr().cast(), all.len() as i64);
        // SAFETY: the data has this size.
        let (done, contents) = unsafe {
            same(
                || written(c_FS_WriteFile(path, data, size)),
                || written(FS_WriteFile(path, data, size)),
            )
        };
        assert!(done && contents == Some(all));
    }
    let _guard = usual();
    // SAFETY: nothing is read.
    let done = unsafe {
        same(
            || c_FS_WriteFile(c"no".as_ptr(), null(), 0),
            || FS_WriteFile(c"no".as_ptr(), null(), 0),
        )
    };
    assert!(!done);
    assert_eq!(allocations(), start);
}

/// Closing a file also closes it in the operating system.
#[cfg(target_os = "linux")]
#[test]
fn handles_are_closed() {
    let _guard = usual();
    let files = [(); 2].map(|()| Temporary::new(Some(&description(b"maps/a.bsp", b""))));
    let count = || {
        let open = fs::read_dir("/proc/self/fd").unwrap().flatten();
        let paths = open.filter_map(|file| fs::read_link(file.path()).ok());
        paths.filter(|path| *path == files[1].0).count()
    };
    let file = Both::open(&files[0], &files[1], c"rb").unwrap();
    assert_eq!(count(), 1);
    file.close();
    assert_eq!(count(), 0);
    let archives = Archives::new(&files[1].1, 0, 0, 0, 0);
    let before = count();
    let file = archives.open().unwrap();
    assert_eq!(count(), before + 2);
    file.close();
    assert_eq!(count(), before);
    drop(load(c_FS_SysLoadFile, FS_SysLoadFile, &files[1].1, true));
    assert_eq!(count(), before);
}

/// zlib has memory of its own, which must be freed whatever happens.
#[test]
fn zlib_ends() {
    let _guard = usual();
    // SAFETY: it only returns a number.
    let streams = || unsafe { oracle_zlib_streams() };
    let data = [7; 5000];
    let packed = deflate(&data, 6).unwrap();
    assert_eq!(streams(), 0);
    assert_eq!(inflate(&packed).as_deref(), Some(&data[..]));
    assert_eq!(streams(), 0);
    // These fail.
    assert_eq!(deflate(&[], 6), None);
    assert_eq!(deflate(b"abc", 6), None);
    assert_eq!(deflate(&data, 77), None);
    assert_eq!(inflate(&[0xff; 20]), None);
    assert_eq!(streams(), 0);

    let archive = Temporary::new(Some(&packed));
    let flags = TRUE_OFFSET | COMPRESSED;
    let file = Archives::new(&archive.1, 0, packed.len(), data.len(), flags);
    let file = file.open().unwrap();
    assert_eq!(streams(), 1);
    file.read(3000);
    file.close();
    assert_eq!(streams(), 0);
}

#[test]
fn how_files_are_opened() {
    let _guard = usual();
    let file = Temporary::new(Some(b"abc"));
    let path = file.1.as_ptr();
    for nonblocking in [false, true] {
        // SAFETY: C strings.
        let (c, c_text, rust, text) = unsafe {
            let c = c_FS_SysOpen(path, c"rb".as_ptr(), nonblocking);
            let c_text = console();
            let rust = FS_SysOpen(path, c"rb".as_ptr(), nonblocking);
            (c, c_text, rust, console())
        };
        assert_eq!(text, c_text);
        assert_eq!(text.is_empty(), !nonblocking);
        Both(c, rust).close();
    }
}

/// A pipe has no size, so it isn't loaded.
#[cfg(target_os = "linux")]
#[test]
fn pipes_are_not_loaded() {
    let pipe = Temporary::new(None);
    let made = std::process::Command::new("mkfifo").arg(&pipe.0).status();
    assert!(made.unwrap().success());
    // With this, opening it doesn't wait.
    let _open = fs::File::options().read(true).write(true).open(&pipe.0);
    let start = allocations();
    let _guard = prepare(true, true, &pipe.1, c"");
    for quiet in [false, true] {
        let found = load(c_FS_LoadFile, FS_LoadFile, c"maps/b.bsp", quiet);
        assert_eq!(found, None);
    }
    assert_eq!(allocations(), start);
}
