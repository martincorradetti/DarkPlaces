use std::ffi::CString;
use std::hint::black_box;
use std::mem::MaybeUninit;

use dp_ffi::filematch::*;
use dp_oracle::filematch::*;

use crate::Bench;

pub fn run(bench: &Bench) {
    let names: Vec<CString> = (0..500)
        .map(|i| {
            CString::new(format!(
                "textures/base{}/wall_{}.tga",
                i % 7,
                i * 7919 % 500
            ))
            .unwrap()
        })
        .collect();
    let pattern = c"textures/base?/*_1*.tga";
    bench.compare(
        "matchpattern, 500 names",
        &mut || {
            for name in &names {
                // SAFETY: both are strings.
                black_box(unsafe { c_matchpattern(name.as_ptr(), pattern.as_ptr(), 1) });
            }
        },
        &mut || {
            for name in &names {
                // SAFETY: both are strings.
                black_box(unsafe { matchpattern(name.as_ptr(), pattern.as_ptr(), 1) });
            }
        },
    );
    let mut list = MaybeUninit::<List>::uninit();
    let list = list.as_mut_ptr();
    bench.compare(
        "stringlist, 500 names",
        // SAFETY: a list and strings.
        &mut || unsafe {
            c_stringlistinit(list);
            for name in &names {
                c_stringlistappend(list, name.as_ptr());
            }
            c_stringlistsort(list, true);
            c_stringlistfreecontents(list);
        },
        // SAFETY: as above.
        &mut || unsafe {
            stringlistinit(list);
            for name in &names {
                stringlistappend(list, name.as_ptr());
            }
            stringlistsort(list, true);
            stringlistfreecontents(list);
        },
    );
}
