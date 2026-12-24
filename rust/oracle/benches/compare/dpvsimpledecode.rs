use std::ffi::c_int;
use std::ptr::null_mut;

use dp_ffi::dpvsimpledecode::*;
use dp_oracle::dpvsimpledecode::*;
use dp_oracle::{Rng, console, files::with_files};

use crate::Bench;

const WIDTH: usize = 320;
const HEIGHT: usize = 240;
const FRAMES: usize = 10;

/// Opens a video, decodes all frames as the engine does, and closes it.
pub fn run(bench: &Bench) {
    for (name, change, most) in [
        ("DPV, 10 frames (nothing changes)", 0.0, 0),
        ("DPV, 10 frames (few colors)", 0.5, 2),
        ("DPV, 10 frames (many colors)", 1.0, 7),
    ] {
        let mut rng = Rng(3);
        let mut picture = vec![0; WIDTH * HEIGHT];
        let mut file = header(WIDTH as u16, HEIGHT as u16, 10 << 16);
        for _ in 0..FRAMES {
            let data = change_picture(&mut rng, &mut picture, WIDTH, change, most);
            file.extend(frame(&data));
        }
        let play = |open: Open| {
            // SAFETY: all of these are numbers and pointers that can be null.
            let mut video: Box<Video> = unsafe { Box::new(std::mem::zeroed()) };
            let mut image = vec![0_u32; WIDTH * HEIGHT];
            video.width = WIDTH as c_int;
            video.height = HEIGHT as c_int;
            move || {
                // SAFETY: a C string, and the image has the right size.
                unsafe {
                    let name = c"bench.dpv".as_ptr().cast_mut();
                    let stream = open(&mut *video, name, null_mut());
                    let decode = video.decode_frame.unwrap();
                    let (image, row) = (image.as_mut_ptr().cast(), WIDTH as c_int * 4);
                    while decode(stream, image, 0xff0000, 0xff00, 0xff, 4, row) == 0 {}
                    video.close.unwrap()(stream);
                }
                console();
            }
        };
        with_files(&[(c"bench.dpv", Some(&file))], || {
            bench.compare(
                name,
                &mut play(c_dpvsimpledecode_open),
                &mut play(dpvsimpledecode_open),
            );
        });
    }
}

type Open = unsafe extern "C" fn(
    *mut Video,
    *mut std::ffi::c_char,
    *mut *const std::ffi::c_char,
) -> *mut std::ffi::c_void;
