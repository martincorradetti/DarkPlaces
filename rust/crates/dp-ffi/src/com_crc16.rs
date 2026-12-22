//! Replaces `com_crc16.c`; declared in `common.h`.

use core::ffi::c_int;

use dp_hash::crc16;

use crate::raw;

/// CRC-16 of a block of memory.
///
/// # Safety
///
/// `data` must be null or readable for `size` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CRC_Block(data: *const u8, size: usize) -> u16 {
    // SAFETY: same contract as this function.
    crc16::checksum(unsafe { raw::bytes(data, size) })
}

/// CRC-16 of a block of memory, ignoring ASCII case.
///
/// # Safety
///
/// `data` must be null or readable for `size` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CRC_Block_CaseInsensitive(data: *const u8, size: usize) -> u16 {
    // SAFETY: same contract as this function.
    crc16::checksum_ignore_ascii_case(unsafe { raw::bytes(data, size) })
}

/// Check byte of a QuakeWorld move command.
///
/// # Safety
///
/// `base` must be null or readable for the smaller of `length` and 60 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn COM_BlockSequenceCRCByteQW(
    base: *mut u8,
    length: c_int,
    sequence: c_int,
) -> u8 {
    let length = raw::length(length).min(crc16::QUAKEWORLD_BLOCK_MAX);
    // SAFETY: the length is within what the caller guarantees.
    crc16::quakeworld_check_byte(unsafe { raw::bytes(base, length) }, sequence)
}
