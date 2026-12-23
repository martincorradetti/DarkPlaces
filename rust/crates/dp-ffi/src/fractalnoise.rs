//! Replaces `fractalnoise.c`; declared in `quakedef.h`.

use core::ffi::c_int;
use std::sync::OnceLock;

use dp_math::noise::{self, Error, Lattice};

use crate::{engine, raw};

/// The next number of the sequence that the whole engine shares.
fn random() -> u32 {
    // SAFETY: has no requirements. Never negative.
    unsafe { engine::rand() as u32 }
}

/// Prints why there is no noise.
fn report(result: Result<(), Error>) {
    let message = match result {
        Ok(()) => return,
        Err(Error::Size) => c"fractalnoise: size must be power of 2\n",
        Err(Error::Grid) => c"fractalnoise: grid must be power of 2\n",
    };
    // SAFETY: a terminated string without placeholders.
    unsafe { engine::Con_Printf(message.as_ptr()) };
}

/// Fills a square image with noise whose brightest pixel is 255. Prints a
/// message and does nothing if a size isn't a power of two.
///
/// # Safety
///
/// `noise` must be writable for `size * size` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fractalnoise(noise: *mut u8, size: c_int, startgrid: c_int) {
    let (size, grid) = (raw::length(size), raw::length(startgrid));
    // SAFETY: the caller guarantees this.
    let pixels = unsafe { raw::slice_mut(noise, size * size) };
    report(noise::fractal(pixels, size, grid, random));
}

/// Like [`fractalnoise`], but faster and coarser.
///
/// # Safety
///
/// `noise` must be writable for `size * size` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fractalnoisequick(noise: *mut u8, size: c_int, startgrid: c_int) {
    let (size, grid) = (raw::length(size), raw::length(startgrid));
    // SAFETY: the caller guarantees this.
    let pixels = unsafe { raw::slice_mut(noise, size * size) };
    report(noise::fractal_quick(pixels, size, grid, random));
}

/// Smooth noise between -1 and 1 at a point in space and time.
#[unsafe(no_mangle)]
pub extern "C" fn noise4f(x: f32, y: f32, z: f32, w: f32) -> f32 {
    static LATTICE: OnceLock<Lattice> = OnceLock::new();
    LATTICE
        .get_or_init(|| Lattice::new(random, engine::RAND_MAX))
        .at([x, y, z, w])
}
