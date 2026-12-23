//! `com_msg.c` against its Rust replacement, with the engine's own code for making
//! room in a message.

use std::ffi::{CStr, c_char, c_int};
use std::mem::MaybeUninit;
use std::ptr::null;

use dp_ffi::com_msg::*;
use dp_oracle::{Rng, com_msg::*, console};

const STRINGS: [&CStr; 4] = [
    c"",
    c"a",
    c"player",
    c"a string that is longer than some buffers",
];

/// Protocols, with a few numbers that aren't any.
fn protocol(value: u64) -> c_int {
    (value >> 40) as c_int % 20 - 2
}

/// Any number at all, or one of a size that occurs in a game.
fn float(value: u64) -> f32 {
    let bits = value as u32;
    match value >> 62 {
        0 => f32::from_bits(bits),
        1 => bits as i32 as f32 / 65536.0,
        2 => bits as i32 as f32 / 524_288.0,
        _ => (bits as i32 >> 16) as f32 / 16.0,
    }
}

fn string(value: u64) -> *const c_char {
    STRINGS
        .get(value as usize % 5)
        .map_or(null(), |string| string.as_ptr())
}

const WRITES: u32 = 16;
const READS: u32 = 19;

/// One of the writes, by the C code.
extern "C" fn c_write(sb: *mut Message, operation: u32, value: u64) {
    let (int, f) = (value as c_int, float(value));
    let vector = [
        f,
        float(value.rotate_left(20)),
        float(value.rotate_left(40)),
    ];
    // SAFETY: the tests only pass valid messages.
    unsafe {
        match operation {
            0 => c_MSG_WriteChar(sb, int),
            1 => c_MSG_WriteByte(sb, int),
            2 => c_MSG_WriteShort(sb, int),
            3 => c_MSG_WriteLong(sb, int),
            4 => c_MSG_WriteFloat(sb, f),
            5 => c_MSG_WriteString(sb, string(value)),
            6 => c_MSG_WriteUnterminatedString(sb, string(value)),
            7 => c_MSG_WriteCoord13i(sb, f),
            8 => c_MSG_WriteCoord16i(sb, f),
            9 => c_MSG_WriteCoord32f(sb, f),
            10 => c_MSG_WriteAngle8i(sb, f),
            11 => c_MSG_WriteAngle16i(sb, f),
            12 => c_MSG_WriteAngle32f(sb, f),
            13 => c_MSG_WriteCoord(sb, f, protocol(value)),
            14 => c_MSG_WriteAngle(sb, f, protocol(value)),
            _ => c_MSG_WriteVector(sb, &vector, protocol(value)),
        }
    }
}

/// One of the writes, by the Rust code.
extern "C" fn rust_write(sb: *mut Message, operation: u32, value: u64) {
    let (int, f) = (value as c_int, float(value));
    let vector = [
        f,
        float(value.rotate_left(20)),
        float(value.rotate_left(40)),
    ];
    // SAFETY: the tests only pass valid messages.
    unsafe {
        match operation {
            0 => MSG_WriteChar(sb, int),
            1 => MSG_WriteByte(sb, int),
            2 => MSG_WriteShort(sb, int),
            3 => MSG_WriteLong(sb, int),
            4 => MSG_WriteFloat(sb, f),
            5 => MSG_WriteString(sb, string(value)),
            6 => MSG_WriteUnterminatedString(sb, string(value)),
            7 => MSG_WriteCoord13i(sb, f),
            8 => MSG_WriteCoord16i(sb, f),
            9 => MSG_WriteCoord32f(sb, f),
            10 => MSG_WriteAngle8i(sb, f),
            11 => MSG_WriteAngle16i(sb, f),
            12 => MSG_WriteAngle32f(sb, f),
            13 => MSG_WriteCoord(sb, f, protocol(value)),
            14 => MSG_WriteAngle(sb, f, protocol(value)),
            _ => MSG_WriteVector(sb, &vector, protocol(value)),
        }
    }
}

/// One of the reads, by the C code. The result as bits, and the bytes that were
/// stored.
unsafe fn c_read(sb: *mut Message, operation: u32, value: u64) -> (u64, [u8; 64]) {
    let mut out = [0xaa; 64];
    // Always larger than the message, because the C code writes behind the buffer
    // when it is too small.
    let space = out.len();
    // SAFETY: the tests only pass valid messages.
    let result = unsafe {
        match operation {
            0 => c_MSG_ReadLittleShort(sb) as u64,
            1 => c_MSG_ReadBigShort(sb) as u64,
            2 => c_MSG_ReadLittleLong(sb) as u64,
            3 => c_MSG_ReadBigLong(sb) as u64,
            4 => c_MSG_ReadLittleFloat(sb).to_bits().into(),
            5 => c_MSG_ReadBigFloat(sb).to_bits().into(),
            6 => c_MSG_ReadCoord13i(sb).to_bits().into(),
            7 => c_MSG_ReadCoord16i(sb).to_bits().into(),
            8 => c_MSG_ReadCoord32f(sb).to_bits().into(),
            9 => c_MSG_ReadAngle8i(sb).to_bits().into(),
            10 => c_MSG_ReadAngle16i(sb).to_bits().into(),
            11 => c_MSG_ReadAngle32f(sb).to_bits().into(),
            12 => c_MSG_ReadCoord(sb, protocol(value)).to_bits().into(),
            13 => c_MSG_ReadAngle(sb, protocol(value)).to_bits().into(),
            14 => {
                let mut v = [0.0; 3];
                c_MSG_ReadVector(sb, &mut v, protocol(value));
                for (bytes, f) in out.chunks_exact_mut(4).zip(v) {
                    bytes.copy_from_slice(&f.to_ne_bytes());
                }
                0
            }
            15 => {
                let start = out.as_mut_ptr().cast();
                u64::from(c_MSG_ReadString(sb, start, space) == start)
            }
            16 => c_MSG_ReadString_len(sb, out.as_mut_ptr().cast(), space) as u64,
            17 => c_MSG_ReadBytes(sb, value as usize % 12, out.as_mut_ptr()) as u64,
            _ => {
                if value % 16 == 0 {
                    c_MSG_BeginReading(sb);
                }
                0
            }
        }
    };
    (result, out)
}

/// One of the reads, by the Rust code. The result as bits, and the bytes that were
/// stored.
unsafe fn rust_read(sb: *mut Message, operation: u32, value: u64) -> (u64, [u8; 64]) {
    let mut out = [0xaa; 64];
    let space = out.len();
    // SAFETY: the tests only pass valid messages.
    let result = unsafe {
        match operation {
            0 => MSG_ReadLittleShort(sb) as u64,
            1 => MSG_ReadBigShort(sb) as u64,
            2 => MSG_ReadLittleLong(sb) as u64,
            3 => MSG_ReadBigLong(sb) as u64,
            4 => MSG_ReadLittleFloat(sb).to_bits().into(),
            5 => MSG_ReadBigFloat(sb).to_bits().into(),
            6 => MSG_ReadCoord13i(sb).to_bits().into(),
            7 => MSG_ReadCoord16i(sb).to_bits().into(),
            8 => MSG_ReadCoord32f(sb).to_bits().into(),
            9 => MSG_ReadAngle8i(sb).to_bits().into(),
            10 => MSG_ReadAngle16i(sb).to_bits().into(),
            11 => MSG_ReadAngle32f(sb).to_bits().into(),
            12 => MSG_ReadCoord(sb, protocol(value)).to_bits().into(),
            13 => MSG_ReadAngle(sb, protocol(value)).to_bits().into(),
            14 => {
                let mut v = [0.0; 3];
                MSG_ReadVector(sb, &mut v, protocol(value));
                for (bytes, f) in out.chunks_exact_mut(4).zip(v) {
                    bytes.copy_from_slice(&f.to_ne_bytes());
                }
                0
            }
            15 => {
                let start = out.as_mut_ptr().cast();
                u64::from(MSG_ReadString(sb, start, space) == start)
            }
            16 => MSG_ReadString_len(sb, out.as_mut_ptr().cast(), space) as u64,
            17 => MSG_ReadBytes(sb, value as usize % 12, out.as_mut_ptr()) as u64,
            _ => {
                if value % 16 == 0 {
                    MSG_BeginReading(sb);
                }
                0
            }
        }
    };
    (result, out)
}

fn state(sb: &Message) -> [c_int; 5] {
    let mut out = [0; 5];
    // SAFETY: both are valid.
    unsafe { oracle_message_state(sb, &mut out) };
    out
}

#[test]
fn writes_match() {
    let mut rng = Rng(30);
    let mut errors = 0;
    for case in 0..100_000 {
        let size = rng.below(60);
        let overflow = rng.below(2) == 0;
        let mut data = [[0xaa_u8; 60]; 2];
        let [mut c, mut rust] = data.each_mut().map(|data| {
            let mut sb = MaybeUninit::uninit();
            // SAFETY: makes a valid message for the first bytes of the array.
            unsafe {
                oracle_message(sb.as_mut_ptr(), data.as_mut_ptr(), size as c_int, overflow);
                sb.assume_init()
            }
        });
        for _ in 0..12 {
            let (operation, value) = (rng.below(WRITES as usize) as u32, rng.bits());
            // SAFETY: the messages are valid. An error leaves only functions that
            // hold nothing with a destructor.
            unsafe {
                let failed = oracle_catch(c_write, &mut c, operation, value);
                let printed = console();
                let same = oracle_catch(rust_write, &mut rust, operation, value) == failed;
                assert!(same, "case {case} write {operation} {value:x}");
                assert_eq!(console(), printed);
                errors += u32::from(failed);
            }
            assert_eq!(state(&rust), state(&c), "write {operation} {value:x}");
            assert_eq!(data[1], data[0], "write {operation} {value:x}");
        }
    }
    assert!(errors > 10_000, "{errors}");
}

#[test]
fn reads_match() {
    let mut rng = Rng(31);
    let mut ends = 0;
    for case in 0..100_000 {
        let size = rng.below(50);
        let mut data = rng.bytes(size);
        for _ in 0..size / 8 {
            data[rng.below(size)] = 0;
        }
        let [mut c, mut rust] = [MaybeUninit::uninit(), MaybeUninit::uninit()];
        // SAFETY: the data is never written, and outlives the messages.
        let (c, rust) = unsafe {
            c_MSG_InitReadBuffer(c.as_mut_ptr(), data.as_mut_ptr(), size as c_int);
            MSG_InitReadBuffer(rust.as_mut_ptr(), data.as_mut_ptr(), size as c_int);
            (c.assume_init_mut(), rust.assume_init_mut())
        };
        assert_eq!(state(rust), state(c));
        for _ in 0..12 {
            let (operation, value) = (rng.below(READS as usize) as u32, rng.bits());
            // SAFETY: the messages are valid.
            let (expected, result) = unsafe {
                (
                    c_read(c, operation, value),
                    rust_read(rust, operation, value),
                )
            };
            assert_eq!(result, expected, "case {case} read {operation} {value:x}");
            assert_eq!(
                state(rust),
                state(c),
                "case {case} read {operation} {value:x}"
            );
            ends += state(rust)[4];
        }
    }
    assert!(ends > 10_000, "{ends}");
}

/// The C code writes a zero behind a buffer that is too small. The Rust code
/// stores one character less instead.
#[test]
fn long_strings_stay_inside_the_buffer() {
    for (text, space) in [(6, 4), (4, 4), (3, 4), (0, 4), (5, 1), (5, 0)] {
        let mut data = vec![b'x'; text];
        data.push(0);
        let mut sb = MaybeUninit::uninit();
        let mut out = [0xaa_u8; 8];
        // SAFETY: all buffers are as large as stated.
        let (length, state) = unsafe {
            MSG_InitReadBuffer(sb.as_mut_ptr(), data.as_mut_ptr(), data.len() as c_int);
            let sb = sb.assume_init_mut();
            let length = MSG_ReadString_len(sb, out.as_mut_ptr().cast(), space);
            (length, state(sb))
        };
        assert_eq!(length, text.min(space.saturating_sub(1)));
        assert!(out[space..].iter().all(|&byte| byte == 0xaa));
        assert!(space == 0 || out[length] == 0);
        assert_eq!(state[3..], [data.len() as c_int, 0], "everything is read");
    }
}

#[test]
fn numbers_in_memory_match() {
    let mut rng = Rng(32);
    for _ in 0..100_000 {
        let value = rng.bits();
        let bytes = (value as u32).to_ne_bytes();
        let short = [bytes[0], bytes[1]];
        let mut out = [[0_u8; 4]; 8];
        let [a, b, c, d, e, f, g, h] = &mut out;
        // SAFETY: all of them read or write as many bytes as the arrays have.
        unsafe {
            assert_eq!(BuffBigLong(&bytes), c_BuffBigLong(&bytes));
            assert_eq!(BuffLittleLong(&bytes), c_BuffLittleLong(&bytes));
            assert_eq!(BuffBigShort(&short), c_BuffBigShort(&short));
            assert_eq!(BuffLittleShort(&short), c_BuffLittleShort(&short));
            let floats = [BuffBigFloat(&bytes), BuffLittleFloat(&bytes)];
            let expected = [c_BuffBigFloat(&bytes), c_BuffLittleFloat(&bytes)];
            assert_eq!(floats.map(f32::to_bits), expected.map(f32::to_bits));
            StoreBigLong(a, value as u32);
            c_StoreBigLong(b, value as u32);
            StoreLittleLong(c, value as u32);
            c_StoreLittleLong(d, value as u32);
            StoreBigShort(e.first_chunk_mut().unwrap(), value as u16);
            c_StoreBigShort(f.first_chunk_mut().unwrap(), value as u16);
            StoreLittleShort(g.first_chunk_mut().unwrap(), value as u16);
            c_StoreLittleShort(h.first_chunk_mut().unwrap(), value as u16);
        }
        for pair in out.chunks_exact(2) {
            assert_eq!(pair[0], pair[1]);
        }
    }
}
