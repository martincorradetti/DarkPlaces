use std::ffi::{CStr, c_int, c_void};
use std::ptr::null_mut;

use dp_ffi::zone::*;
use dp_oracle::zone::*;

use crate::Bench;

const FILE: &CStr = c"bench.c";

pub fn run(bench: &Bench) {
    // SAFETY: nothing else uses the pools.
    unsafe {
        c_Memory_Init();
        Memory_Init();
        // The lock of the tests is much slower than a real one.
        c_Memory_Shutdown();
        Memory_Shutdown();
        c_developer_memoryreportlargerthanmb.value = 16.0;
    }
    developer_memoryreportlargerthanmb.change(16.0);
    dp_oracle::console();
    // SAFETY: both versions have started, here and below.
    let pools = unsafe { [c_zonemempool, zonemempool] };
    let file = FILE.as_ptr();
    for size in [8, 64, 4096, 1 << 20] {
        // SAFETY: as above.
        bench.compare(
            &format!("Mem_Alloc and Mem_Free {size}"),
            &mut || unsafe {
                let data = c__Mem_Alloc(pools[0], null_mut(), size, 16, file, 1);
                c__Mem_Free(data, file, 1);
            },
            // SAFETY: as above.
            &mut || unsafe {
                let data = _Mem_Alloc(pools[1], null_mut(), size, 16, file, 1);
                _Mem_Free(data, file, 1);
            },
        );
    }
    // SAFETY: as above.
    let mut blocks = unsafe {
        [
            c__Mem_Alloc(pools[0], null_mut(), 1000, 16, file, 1),
            _Mem_Alloc(pools[1], null_mut(), 1000, 16, file, 1),
        ]
    };
    let [c, rust] = &mut blocks;
    let mut sizes = [0, 0];
    let [c_size, rust_size] = &mut sizes;
    bench.compare(
        "Mem_Realloc 1000 to 2000",
        // SAFETY: as above.
        &mut || unsafe {
            *c_size = 3000 - 1000 * (1 + *c_size / 1500);
            *c = c__Mem_Alloc(pools[0], *c, *c_size, 16, file, 1);
        },
        // SAFETY: as above.
        &mut || unsafe {
            *rust_size = 3000 - 1000 * (1 + *rust_size / 1500);
            *rust = _Mem_Alloc(pools[1], *rust, *rust_size, 16, file, 1);
        },
    );
    bench.compare(
        "Mem_FreePool 20000 blocks",
        // SAFETY: as above.
        &mut || unsafe {
            let mut pool = c__Mem_AllocPool(c"many".as_ptr(), 0, null_mut(), file, 1);
            for i in 0..20_000 {
                c__Mem_Alloc(pool, null_mut(), 16 + i % 64, 16, file, 1);
            }
            c__Mem_FreePool(&raw mut pool, file, 1);
        },
        // SAFETY: as above.
        &mut || unsafe {
            let mut pool = _Mem_AllocPool(c"many".as_ptr(), 0, null_mut(), file, 1);
            for i in 0..20_000 {
                _Mem_Alloc(pool, null_mut(), 16 + i % 64, 16, file, 1);
            }
            _Mem_FreePool(&raw mut pool, file, 1);
        },
    );
    array(bench, pools);
}

fn array(bench: &Bench, pools: [*mut Pool; 2]) {
    // SAFETY: all zeros is an array, and the pools exist, here and below.
    let mut arrays = unsafe { std::mem::zeroed::<[Array; 2]>() };
    let [c, rust] = &mut arrays;
    let mut records = [null_mut::<c_void>(); 2];
    // SAFETY: as above.
    unsafe {
        c_Mem_ExpandableArray_NewArray(c, pools[0], 100, 64 as c_int);
        Mem_ExpandableArray_NewArray(rust, pools[1], 100, 64 as c_int);
        for _ in 0..1000 {
            records[0] = c_Mem_ExpandableArray_AllocRecord(c);
            records[1] = Mem_ExpandableArray_AllocRecord(rust);
        }
    }
    let [c_record, rust_record] = &mut records;
    bench.compare(
        "Mem_ExpandableArray record of 1000",
        // SAFETY: as above.
        &mut || unsafe {
            c_Mem_ExpandableArray_FreeRecord(c, *c_record);
            *c_record = c_Mem_ExpandableArray_AllocRecord(c);
        },
        // SAFETY: as above.
        &mut || unsafe {
            Mem_ExpandableArray_FreeRecord(rust, *rust_record);
            *rust_record = Mem_ExpandableArray_AllocRecord(rust);
        },
    );
    bench.compare(
        "Mem_ExpandableArray all by number",
        // SAFETY: as above.
        &mut || unsafe {
            for i in 0..c_Mem_ExpandableArray_IndexRange(c) {
                std::hint::black_box(c_Mem_ExpandableArray_RecordAtIndex(c, i));
            }
        },
        // SAFETY: as above.
        &mut || unsafe {
            for i in 0..Mem_ExpandableArray_IndexRange(rust) {
                std::hint::black_box(Mem_ExpandableArray_RecordAtIndex(rust, i));
            }
        },
    );
}
