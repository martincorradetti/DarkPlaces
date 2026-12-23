use std::hint::black_box;

use dp_ffi::com_infostring::*;
use dp_oracle::com_infostring::*;

use crate::Bench;

const INFO: &str = "\\*version\\DarkPlaces Linux\\name\\player\\topcolor\\4\\bottomcolor\\13\
    \\rate\\20000\\msg\\1\\noaim\\1\\*ip\\192.168.100.200:26000\\team\\red\\skin\\base\0";

pub fn run(bench: &Bench) {
    let mut value = [0_u8; 1024];
    let value = value.as_mut_ptr().cast();
    bench.compare(
        "InfoString_GetValue last key",
        // SAFETY: the strings are terminated, and `value` has 1024 bytes.
        &mut || unsafe {
            black_box(c_InfoString_GetValue(
                INFO.as_ptr().cast(),
                c"skin".as_ptr(),
                value,
                1024,
            ));
        },
        // SAFETY: as above.
        &mut || unsafe {
            black_box(InfoString_GetValue(
                INFO.as_ptr().cast(),
                c"skin".as_ptr(),
                value,
                1024,
            ));
        },
    );
    let mut buffers = [[0_u8; 1280]; 2];
    for buffer in &mut buffers {
        buffer[..INFO.len()].copy_from_slice(INFO.as_bytes());
    }
    let [c, rust] = &mut buffers;
    let names = [c"someone", c"player"];
    let (mut i, mut j) = (0, 0);
    bench.compare(
        "InfoString_SetValue",
        // SAFETY: the strings are terminated, and the buffers have 1280 bytes.
        &mut || unsafe {
            i ^= 1;
            c_InfoString_SetValue(
                c.as_mut_ptr().cast(),
                1280,
                c"name".as_ptr(),
                names[i].as_ptr(),
            );
        },
        // SAFETY: as above.
        &mut || unsafe {
            j ^= 1;
            InfoString_SetValue(
                rust.as_mut_ptr().cast(),
                1280,
                c"name".as_ptr(),
                names[j].as_ptr(),
            );
        },
    );
}
