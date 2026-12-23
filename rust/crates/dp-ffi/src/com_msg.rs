//! Replaces `com_msg.c`; declared in `common.h`.
//!
//! If a message is full, the engine may abandon the frame it is working on, and
//! jump out of the functions here with `longjmp`. So none of them may hold
//! anything that has a destructor when it asks for space.

use core::ffi::{c_char, c_int};
use core::{ptr, slice};

use dp_net::message::{self, Coordinates, Protocol};

use crate::engine;
use crate::raw::text;

/// `sizebuf_t`, a message.
#[repr(C)]
pub struct Message {
    may_overflow: bool,
    overflowed: bool,
    data: *mut u8,
    capacity: c_int,
    size: c_int,
    position: c_int,
    bad_read: bool,
}

/// Appends bytes.
///
/// # Safety
///
/// `sb` must be a message that can be written, and not in use elsewhere.
unsafe fn write<const N: usize>(sb: *mut Message, bytes: [u8; N]) {
    // SAFETY: the caller guarantees the message. The engine returns space for this
    // many bytes, or doesn't return.
    unsafe {
        engine::SZ_GetSpace(sb.cast(), N as c_int)
            .cast::<[u8; N]>()
            .write(bytes);
    }
}

/// Reads bytes. At the end of the message, marks it as bad instead.
///
/// # Safety
///
/// `sb` must be a message that can be read, and not in use elsewhere.
unsafe fn read<const N: usize>(sb: *mut Message) -> Option<[u8; N]> {
    // SAFETY: the caller guarantees the message, whose first `size` bytes are
    // readable. The position is never negative.
    unsafe {
        let start = (*sb).position;
        if start + N as c_int > (*sb).size {
            (*sb).bad_read = true;
            return None;
        }
        (*sb).position = start + N as c_int;
        Some((*sb).data.add(start as usize).cast::<[u8; N]>().read())
    }
}

/// The part of a message that hasn't been read.
///
/// # Safety
///
/// As for [`read`]. The message must not change while the result is in use.
unsafe fn rest<'a>(sb: *const Message) -> &'a [u8] {
    // SAFETY: the caller guarantees this.
    unsafe {
        let start = (*sb).position;
        let length = usize::try_from((*sb).size - start).unwrap_or(0);
        if length == 0 {
            return &[];
        }
        slice::from_raw_parts((*sb).data.add(start as usize), length)
    }
}

/// Reads a float, big endian.
///
/// # Safety
///
/// `buffer` must be readable for 4 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn BuffBigFloat(buffer: *const [u8; 4]) -> f32 {
    // SAFETY: the caller guarantees this.
    f32::from_be_bytes(unsafe { *buffer })
}

/// Reads an `int`, big endian.
///
/// # Safety
///
/// `buffer` must be readable for 4 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn BuffBigLong(buffer: *const [u8; 4]) -> c_int {
    // SAFETY: the caller guarantees this.
    c_int::from_be_bytes(unsafe { *buffer })
}

/// Reads a `short`, big endian.
///
/// # Safety
///
/// `buffer` must be readable for 2 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn BuffBigShort(buffer: *const [u8; 2]) -> i16 {
    // SAFETY: the caller guarantees this.
    i16::from_be_bytes(unsafe { *buffer })
}

/// Stores 4 bytes, big endian.
///
/// # Safety
///
/// `buffer` must be writable for 4 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn StoreBigLong(buffer: *mut [u8; 4], i: u32) {
    // SAFETY: the caller guarantees this.
    unsafe { *buffer = i.to_be_bytes() };
}

/// Stores 2 bytes, big endian.
///
/// # Safety
///
/// `buffer` must be writable for 2 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn StoreBigShort(buffer: *mut [u8; 2], i: u16) {
    // SAFETY: the caller guarantees this.
    unsafe { *buffer = i.to_be_bytes() };
}

/// Reads a float, little endian.
///
/// # Safety
///
/// `buffer` must be readable for 4 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn BuffLittleFloat(buffer: *const [u8; 4]) -> f32 {
    // SAFETY: the caller guarantees this.
    f32::from_le_bytes(unsafe { *buffer })
}

/// Reads an `int`, little endian.
///
/// # Safety
///
/// `buffer` must be readable for 4 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn BuffLittleLong(buffer: *const [u8; 4]) -> c_int {
    // SAFETY: the caller guarantees this.
    c_int::from_le_bytes(unsafe { *buffer })
}

/// Reads a `short`, little endian.
///
/// # Safety
///
/// `buffer` must be readable for 2 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn BuffLittleShort(buffer: *const [u8; 2]) -> i16 {
    // SAFETY: the caller guarantees this.
    i16::from_le_bytes(unsafe { *buffer })
}

/// Stores 4 bytes, little endian.
///
/// # Safety
///
/// `buffer` must be writable for 4 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn StoreLittleLong(buffer: *mut [u8; 4], i: u32) {
    // SAFETY: the caller guarantees this.
    unsafe { *buffer = i.to_le_bytes() };
}

/// Stores 2 bytes, little endian.
///
/// # Safety
///
/// `buffer` must be writable for 2 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn StoreLittleShort(buffer: *mut [u8; 2], i: u16) {
    // SAFETY: the caller guarantees this.
    unsafe { *buffer = i.to_le_bytes() };
}

/// Appends the low byte of a number.
///
/// # Safety
///
/// `sb` must be a message that can be written, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn MSG_WriteChar(sb: *mut Message, c: c_int) {
    // SAFETY: the caller guarantees this.
    unsafe { write(sb, [c as u8]) };
}

/// Appends the low byte of a number.
///
/// # Safety
///
/// `sb` must be a message that can be written, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn MSG_WriteByte(sb: *mut Message, c: c_int) {
    // SAFETY: the caller guarantees this.
    unsafe { write(sb, [c as u8]) };
}

/// Appends the low two bytes of a number.
///
/// # Safety
///
/// `sb` must be a message that can be written, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn MSG_WriteShort(sb: *mut Message, c: c_int) {
    // SAFETY: the caller guarantees this.
    unsafe { write(sb, (c as u16).to_le_bytes()) };
}

/// Appends a number.
///
/// # Safety
///
/// `sb` must be a message that can be written, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn MSG_WriteLong(sb: *mut Message, c: c_int) {
    // SAFETY: the caller guarantees this.
    unsafe { write(sb, c.to_le_bytes()) };
}

/// Appends a number.
///
/// # Safety
///
/// `sb` must be a message that can be written, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn MSG_WriteFloat(sb: *mut Message, f: f32) {
    // SAFETY: the caller guarantees this.
    unsafe { write(sb, f.to_le_bytes()) };
}

/// Appends a string and its terminator. Null counts as an empty string.
///
/// # Safety
///
/// `sb` must be a message that can be written, and not in use elsewhere. `s` must
/// be null or a string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn MSG_WriteString(sb: *mut Message, s: *const c_char) {
    // SAFETY: the caller guarantees both. The terminator is behind the text.
    unsafe {
        if s.is_null() {
            write(sb, [0]);
        } else {
            engine::SZ_Write(sb.cast(), s.cast(), text(s).len() as c_int + 1);
        }
    }
}

/// Appends a string without its terminator. Null counts as an empty string.
///
/// # Safety
///
/// As for [`MSG_WriteString`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn MSG_WriteUnterminatedString(sb: *mut Message, s: *const c_char) {
    // SAFETY: the caller guarantees both.
    unsafe {
        if !s.is_null() && *s != 0 {
            engine::SZ_Write(sb.cast(), s.cast(), text(s).len() as c_int);
        }
    }
}

/// Appends a position in 16 bits, as a multiple of 1/8.
///
/// # Safety
///
/// `sb` must be a message that can be written, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn MSG_WriteCoord13i(sb: *mut Message, f: f32) {
    // SAFETY: the caller guarantees this.
    unsafe { write(sb, message::eighths(f).to_le_bytes()) };
}

/// Appends a position in 16 bits, without its fraction.
///
/// # Safety
///
/// `sb` must be a message that can be written, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn MSG_WriteCoord16i(sb: *mut Message, f: f32) {
    // SAFETY: the caller guarantees this.
    unsafe { write(sb, message::whole(f).to_le_bytes()) };
}

/// Appends a position in 32 bits.
///
/// # Safety
///
/// `sb` must be a message that can be written, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn MSG_WriteCoord32f(sb: *mut Message, f: f32) {
    // SAFETY: the caller guarantees this.
    unsafe { write(sb, f.to_le_bytes()) };
}

/// Appends a position in the way of a protocol.
///
/// # Safety
///
/// `sb` must be a message that can be written, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn MSG_WriteCoord(sb: *mut Message, f: f32, protocol: c_int) {
    // SAFETY: the caller guarantees this.
    unsafe {
        match Protocol(protocol).coordinates() {
            Coordinates::Eighths => MSG_WriteCoord13i(sb, f),
            Coordinates::Whole => MSG_WriteCoord16i(sb, f),
            Coordinates::Float => MSG_WriteCoord32f(sb, f),
        }
    }
}

/// Appends three positions in the way of a protocol.
///
/// # Safety
///
/// `sb` must be a message that can be written, and not in use elsewhere. `v` must
/// be readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn MSG_WriteVector(sb: *mut Message, v: *const [f32; 3], protocol: c_int) {
    // SAFETY: the caller guarantees both.
    unsafe {
        for f in *v {
            MSG_WriteCoord(sb, f, protocol);
        }
    }
}

/// Appends an angle in 8 bits.
///
/// # Safety
///
/// `sb` must be a message that can be written, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn MSG_WriteAngle8i(sb: *mut Message, f: f32) {
    // SAFETY: the caller guarantees this.
    unsafe { write(sb, [message::byte_angle(f)]) };
}

/// Appends an angle in 16 bits.
///
/// # Safety
///
/// `sb` must be a message that can be written, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn MSG_WriteAngle16i(sb: *mut Message, f: f32) {
    // SAFETY: the caller guarantees this.
    unsafe { write(sb, message::short_angle(f).to_le_bytes()) };
}

/// Appends an angle in 32 bits.
///
/// # Safety
///
/// `sb` must be a message that can be written, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn MSG_WriteAngle32f(sb: *mut Message, f: f32) {
    // SAFETY: the caller guarantees this.
    unsafe { write(sb, f.to_le_bytes()) };
}

/// Appends an angle in the way of a protocol.
///
/// # Safety
///
/// `sb` must be a message that can be written, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn MSG_WriteAngle(sb: *mut Message, f: f32, protocol: c_int) {
    // SAFETY: the caller guarantees this.
    unsafe {
        if Protocol(protocol).has_byte_angles() {
            MSG_WriteAngle8i(sb, f);
        } else {
            MSG_WriteAngle16i(sb, f);
        }
    }
}

/// Makes a message of received bytes, ready to be read.
///
/// # Safety
///
/// `buf` must be writable. `data` must be readable for `size` bytes as long as the
/// message is in use.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn MSG_InitReadBuffer(buf: *mut Message, data: *mut u8, size: c_int) {
    let message = Message {
        may_overflow: false,
        overflowed: false,
        data,
        capacity: size,
        size,
        position: 0,
        bad_read: false,
    };
    // SAFETY: the caller guarantees this.
    unsafe { ptr::write(buf, message) };
}

/// Goes back to the start of a message.
///
/// # Safety
///
/// `sb` must be a message, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn MSG_BeginReading(sb: *mut Message) {
    // SAFETY: the caller guarantees this.
    unsafe {
        (*sb).position = 0;
        (*sb).bad_read = false;
    }
}

/// Reads a 16 bit number, little endian, or returns -1 at the end.
///
/// # Safety
///
/// `sb` must be a message that can be read, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn MSG_ReadLittleShort(sb: *mut Message) -> c_int {
    // SAFETY: the caller guarantees this.
    unsafe { read(sb) }.map_or(-1, |bytes| i16::from_le_bytes(bytes).into())
}

/// Reads a number, little endian, or returns -1 at the end.
///
/// # Safety
///
/// `sb` must be a message that can be read, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn MSG_ReadLittleLong(sb: *mut Message) -> c_int {
    // SAFETY: the caller guarantees this.
    unsafe { read(sb) }.map_or(-1, c_int::from_le_bytes)
}

/// Reads a number, little endian, or returns -1 at the end.
///
/// # Safety
///
/// `sb` must be a message that can be read, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn MSG_ReadLittleFloat(sb: *mut Message) -> f32 {
    // SAFETY: the caller guarantees this.
    unsafe { read(sb) }.map_or(-1.0, f32::from_le_bytes)
}

/// Reads a 16 bit number, big endian, or returns -1 at the end.
///
/// # Safety
///
/// `sb` must be a message that can be read, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn MSG_ReadBigShort(sb: *mut Message) -> c_int {
    // SAFETY: the caller guarantees this.
    unsafe { read(sb) }.map_or(-1, |bytes| i16::from_be_bytes(bytes).into())
}

/// Reads a number, big endian, or returns -1 at the end.
///
/// # Safety
///
/// `sb` must be a message that can be read, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn MSG_ReadBigLong(sb: *mut Message) -> c_int {
    // SAFETY: the caller guarantees this.
    unsafe { read(sb) }.map_or(-1, c_int::from_be_bytes)
}

/// Reads a number, big endian, or returns -1 at the end.
///
/// # Safety
///
/// `sb` must be a message that can be read, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn MSG_ReadBigFloat(sb: *mut Message) -> f32 {
    // SAFETY: the caller guarantees this.
    unsafe { read(sb) }.map_or(-1.0, f32::from_be_bytes)
}

/// Reads a string. Text that doesn't fit is skipped. Returns `string`.
///
/// # Safety
///
/// As for [`MSG_ReadString_len`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn MSG_ReadString(
    sb: *mut Message,
    string: *mut c_char,
    maxstring: usize,
) -> *mut c_char {
    // SAFETY: the caller guarantees this.
    unsafe { MSG_ReadString_len(sb, string, maxstring) };
    string
}

/// Reads a string and returns its length. Text that doesn't fit is skipped.
///
/// # Safety
///
/// `sb` must be a message that can be read, and not in use elsewhere. `string`
/// must be writable for `maxstring` bytes, and not part of the message.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn MSG_ReadString_len(
    sb: *mut Message,
    string: *mut c_char,
    maxstring: usize,
) -> usize {
    // SAFETY: the caller guarantees both. No more than `maxstring` bytes are
    // written, with the terminator.
    unsafe {
        let rest = rest(sb);
        let end = rest.iter().position(|&byte| byte == 0);
        if end.is_none() {
            (*sb).bad_read = true;
        }
        let length = end.unwrap_or(rest.len());
        (*sb).position += (length + usize::from(end.is_some())) as c_int;
        if maxstring == 0 {
            return 0;
        }
        let stored = length.min(maxstring - 1);
        string.copy_from_nonoverlapping(rest.as_ptr().cast(), stored);
        *string.add(stored) = 0;
        stored
    }
}

/// Reads bytes, and returns how many. If the message ends earlier, there is one
/// more byte than it had, which is 0.
///
/// # Safety
///
/// `sb` must be a message that can be read, and not in use elsewhere. `out` must
/// be writable for `numbytes` bytes, and not part of the message.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn MSG_ReadBytes(sb: *mut Message, numbytes: usize, out: *mut u8) -> usize {
    // SAFETY: the caller guarantees both, and neither length is exceeded.
    unsafe {
        if (*sb).bad_read {
            return 0;
        }
        let rest = rest(sb);
        let length = rest.len().min(numbytes);
        out.copy_from_nonoverlapping(rest.as_ptr(), length);
        (*sb).position += length as c_int;
        if length == numbytes {
            return length;
        }
        *out.add(length) = 0;
        (*sb).bad_read = true;
        length + 1
    }
}

/// Reads a position from 16 bits, as a multiple of 1/8. At the end the 16 bits
/// count as -1.
///
/// # Safety
///
/// `sb` must be a message that can be read, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn MSG_ReadCoord13i(sb: *mut Message) -> f32 {
    // SAFETY: the caller guarantees this.
    message::from_eighths(unsafe { read(sb) }.map_or(-1, i16::from_le_bytes))
}

/// Reads a position from 16 bits, or returns -1 at the end.
///
/// # Safety
///
/// `sb` must be a message that can be read, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn MSG_ReadCoord16i(sb: *mut Message) -> f32 {
    // SAFETY: the caller guarantees this.
    unsafe { read(sb) }.map_or(-1, i16::from_le_bytes).into()
}

/// Reads a position from 32 bits, or returns -1 at the end.
///
/// # Safety
///
/// `sb` must be a message that can be read, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn MSG_ReadCoord32f(sb: *mut Message) -> f32 {
    // SAFETY: the caller guarantees this.
    unsafe { MSG_ReadLittleFloat(sb) }
}

/// Reads a position in the way of a protocol.
///
/// # Safety
///
/// `sb` must be a message that can be read, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn MSG_ReadCoord(sb: *mut Message, protocol: c_int) -> f32 {
    // SAFETY: the caller guarantees this.
    unsafe {
        match Protocol(protocol).coordinates() {
            Coordinates::Eighths => MSG_ReadCoord13i(sb),
            Coordinates::Whole => MSG_ReadCoord16i(sb),
            Coordinates::Float => MSG_ReadCoord32f(sb),
        }
    }
}

/// Reads three positions in the way of a protocol.
///
/// # Safety
///
/// `sb` must be a message that can be read, and not in use elsewhere. `v` must be
/// writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn MSG_ReadVector(sb: *mut Message, v: *mut [f32; 3], protocol: c_int) {
    // SAFETY: the caller guarantees both.
    unsafe { *v = [(); 3].map(|()| MSG_ReadCoord(sb, protocol)) };
}

/// Reads an angle from 8 bits. At the end the 8 bits count as -1.
///
/// # Safety
///
/// `sb` must be a message that can be read, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn MSG_ReadAngle8i(sb: *mut Message) -> f32 {
    // SAFETY: the caller guarantees this.
    message::from_byte_angle(unsafe { read(sb) }.map_or(-1, i8::from_le_bytes))
}

/// Reads an angle from 16 bits. At the end the 16 bits count as -1.
///
/// # Safety
///
/// `sb` must be a message that can be read, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn MSG_ReadAngle16i(sb: *mut Message) -> f32 {
    // SAFETY: the caller guarantees this.
    message::from_short_angle(unsafe { read(sb) }.map_or(-1, i16::from_le_bytes))
}

/// Reads an angle from 32 bits, or returns -1 at the end.
///
/// # Safety
///
/// `sb` must be a message that can be read, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn MSG_ReadAngle32f(sb: *mut Message) -> f32 {
    // SAFETY: the caller guarantees this.
    unsafe { MSG_ReadLittleFloat(sb) }
}

/// Reads an angle in the way of a protocol.
///
/// # Safety
///
/// `sb` must be a message that can be read, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn MSG_ReadAngle(sb: *mut Message, protocol: c_int) -> f32 {
    // SAFETY: the caller guarantees this.
    unsafe {
        if Protocol(protocol).has_byte_angles() {
            MSG_ReadAngle8i(sb)
        } else {
            MSG_ReadAngle16i(sb)
        }
    }
}
