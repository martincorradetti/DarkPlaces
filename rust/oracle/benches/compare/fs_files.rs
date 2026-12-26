use std::ffi::{CString, c_char, c_void};
use std::ptr::null_mut;

use dp_ffi::fs_files::*;
use dp_oracle::{Rng, console, fs_files::*, wad::_Mem_Free};

use crate::Bench;

const COMPRESSED: i32 = 2;
const TRUE_OFFSET: i32 = 1;

pub fn run(bench: &Bench) {
    let mut rng = Rng(9);
    // Half of it is easy to compress.
    let data: Vec<u8> = (0..200_000)
        .flat_map(|n| [n as u8, (n >> 8) as u8, rng.below(256) as u8, 0])
        .collect();
    let path = std::env::temp_dir().join(format!("dp-oracle-bench-{}", std::process::id()));
    let name = CString::new(path.to_str().unwrap()).unwrap();
    // SAFETY: C strings, data with these sizes, and files that are open until they are closed.
    unsafe {
        oracle_prepare_files(true, 0, name.as_ptr(), name.as_ptr(), FS_SysOpen);
        let pool = fs_mempool;
        let mut packed_size = 0;
        let packed = FS_Deflate(data.as_ptr(), data.len(), &mut packed_size, 6, pool);
        let mut contents = data.clone();
        contents.extend(std::slice::from_raw_parts(packed, packed_size));
        std::fs::write(&path, contents).unwrap();

        let length = data.len() as i64;
        let archive = |offset, packed, flags| {
            oracle_open_archive(name.as_ptr(), c"a".as_ptr(), offset, packed, length, flags)
        };
        let plain = archive(0, length, TRUE_OFFSET);
        let compressed = archive(length, packed_size as i64, TRUE_OFFSET | COMPRESSED);

        for (kind, archive) in [("stored", plain), ("compressed", compressed)] {
            bench.compare(
                &format!("FS_OpenPackedFile {kind}, and FS_Close"),
                &mut || assert_eq!(c_FS_Close(c_FS_OpenPackedFile(archive, 0)), 0),
                &mut || assert_eq!(FS_Close(FS_OpenPackedFile(archive, 0)), 0),
            );
            let mut out = vec![0; data.len()];
            for size in [4, 700, data.len()] {
                let c = c_FS_OpenPackedFile(archive, 0);
                let rust = FS_OpenPackedFile(archive, 0);
                let out: *mut c_void = out.as_mut_ptr().cast();
                bench.compare(
                    &format!("FS_Read {size} of {kind}, and FS_Seek"),
                    &mut || {
                        if c_FS_Read(c, out, size) < size as i64 || size == data.len() {
                            c_FS_Seek(c, 0, 0);
                        }
                    },
                    &mut || {
                        if FS_Read(rust, out, size) < size as i64 || size == data.len() {
                            FS_Seek(rust, 0, 0);
                        }
                    },
                );
                c_FS_Close(c);
                FS_Close(rust);
            }
        }
        oracle_close_archive(plain);
        oracle_close_archive(compressed);

        let c = c_FS_FileFromData(data.as_ptr(), data.len(), true);
        let rust = FS_FileFromData(data.as_ptr(), data.len(), true);
        bench.compare(
            "FS_Getc from memory",
            &mut || {
                if c_FS_Getc(c) == -1 {
                    c_FS_Seek(c, 0, 0);
                }
            },
            &mut || {
                if FS_Getc(rust) == -1 {
                    FS_Seek(rust, 0, 0);
                }
            },
        );
        c_FS_Close(c);
        FS_Close(rust);

        type Load = unsafe extern "C" fn(*const c_char, *mut c_void, bool, *mut i64) -> *mut u8;
        let load = |function: Load| {
            let data = function(name.as_ptr(), pool, true, null_mut());
            _Mem_Free(data.cast(), c"".as_ptr(), 0);
        };
        bench.compare(
            "FS_SysLoadFile",
            &mut || load(c_FS_SysLoadFile),
            &mut || load(FS_SysLoadFile),
        );
        bench.compare(
            "FS_Inflate",
            &mut || {
                let mut size = 0;
                let data = c_FS_Inflate(packed, packed_size, &mut size, pool);
                _Mem_Free(data.cast(), c"".as_ptr(), 0);
            },
            &mut || {
                let mut size = 0;
                let data = FS_Inflate(packed, packed_size, &mut size, pool);
                _Mem_Free(data.cast(), c"".as_ptr(), 0);
            },
        );
        bench.compare(
            "FS_WriteFile",
            &mut || {
                c_FS_WriteFile(name.as_ptr(), data.as_ptr().cast(), length);
                console();
            },
            &mut || {
                FS_WriteFile(name.as_ptr(), data.as_ptr().cast(), length);
                console();
            },
        );
        _Mem_Free(packed.cast(), c"".as_ptr(), 0);
    }
    let _ = std::fs::remove_file(path);
}
