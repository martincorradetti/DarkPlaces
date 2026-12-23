//! `com_ents.c` against its Rust replacement. The two histories hold the same
//! bytes at all times, including those that neither should have touched.

use std::mem::{offset_of, size_of};
use std::ptr::{null, null_mut};
use std::slice;

use dp_ffi::com_ents::*;
use dp_net::entity::EntityState;
use dp_net::history::{Frame, FrameInfo, MAX_FRAMES, MAX_STATES};
use dp_oracle::{Rng, com_ents::*};

/// Everything in front of the states: three counters, the eye and the frames.
const HEADER: usize = 24 + MAX_FRAMES * size_of::<FrameInfo>();

fn bytes<'a, T>(value: *const T, len: usize) -> &'a [u8] {
    assert!(len <= size_of::<T>());
    // SAFETY: only used on the memory that the tests below allocate and fill, and
    // while nothing writes to it.
    unsafe { slice::from_raw_parts(value.cast(), len) }
}

/// A history with random states, in the memory of the C allocator.
fn histories() -> [*mut Database; 2] {
    // SAFETY: the stand-in for the allocator ignores the pool.
    let both = unsafe {
        [
            c_EntityFrame_AllocDatabase(null_mut()),
            EntityFrame_AllocDatabase(null_mut()),
        ]
    };
    let states = Rng(27).bytes(size_of::<EntityState>() * MAX_STATES);
    for d in both {
        // SAFETY: inside the allocation.
        unsafe {
            let start = d.cast::<u8>().add(HEADER);
            start.copy_from_nonoverlapping(states.as_ptr(), states.len());
        }
    }
    both
}

fn free([c, rust]: [*mut Database; 2]) {
    // SAFETY: each comes from the matching function and isn't used again.
    unsafe {
        c_EntityFrame_FreeDatabase(c);
        EntityFrame_FreeDatabase(rust);
    }
}

/// Counters and frames as the game makes them: ascending numbers, and states that
/// follow each other and wrap around.
fn random_header(rng: &mut Rng) -> Vec<u8> {
    let mut header = rng.bytes(HEADER);
    let count = [0, 1, 5, MAX_FRAMES][rng.below(4)];
    header[..4].copy_from_slice(&(count as i32).to_ne_bytes());
    let mut number = rng.below(100) as i32 - 5;
    let mut first = rng.below(1 << 20) as i32;
    for frame in header[24..].chunks_exact_mut(24).take(count) {
        let end = first + rng.below(MAX_STATES / MAX_FRAMES) as i32;
        frame[8..12].copy_from_slice(&number.to_ne_bytes());
        frame[12..16].copy_from_slice(&first.to_ne_bytes());
        frame[16..20].copy_from_slice(&end.to_ne_bytes());
        number += 1 + rng.below(3) as i32;
        first = end;
    }
    header
}

#[test]
fn layouts_match() {
    let mut c = [0; 32];
    // SAFETY: writes fewer values than that.
    let count = unsafe { oracle_entity_layout(c.as_mut_ptr()) };
    let rust = [
        size_of::<EntityState>(),
        offset_of!(EntityState, center),
        offset_of!(EntityState, effects),
        offset_of!(EntityState, number),
        offset_of!(EntityState, trail),
        offset_of!(EntityState, light),
        offset_of!(EntityState, active),
        offset_of!(EntityState, flags),
        offset_of!(EntityState, tag),
        offset_of!(EntityState, glow_mod),
        offset_of!(EntityState, blend),
        offset_of!(EntityState, skeleton),
        size_of::<Frame>(),
        offset_of!(Frame, eye),
        offset_of!(Frame, states),
        size_of::<Database>(),
    ];
    assert_eq!(rust, c[..count]);
}

#[test]
fn frames_are_kept_and_found() {
    let both @ [c, rust] = histories();
    let mut rng = Rng(28);
    // Inside the allocation, where the game puts them.
    let [c_frame, rust_frame] = both.map(|d| {
        // SAFETY: the second frame is the last thing in the allocation.
        let end = unsafe { d.add(1) }.cast::<Frame>();
        // SAFETY: as above.
        unsafe { end.sub(1) }
    });
    let mut found = 0;
    for case in 0..3_000 {
        let header = random_header(&mut rng);
        for d in both {
            // SAFETY: the header is the first part of the allocation.
            unsafe {
                d.cast::<u8>()
                    .copy_from_nonoverlapping(header.as_ptr(), HEADER)
            };
        }
        for _ in 0..4 {
            let number = rng.below(160) as i32 - 10;
            // SAFETY: the pointers are valid, and the frames as described above.
            unsafe {
                if rng.below(3) == 0 {
                    c_EntityFrame_AckFrame(c, number);
                    EntityFrame_AckFrame(rust, number);
                }
                c_EntityFrame_FetchFrame(c, number, c_frame);
                EntityFrame_FetchFrame(rust, number, rust_frame);
                assert_eq!((*rust_frame).number, (*c_frame).number);
                found += i32::from((*rust_frame).number == number);
            }
            assert!(bytes(rust, HEADER) == bytes(c, HEADER), "history {number}");
            assert!(
                bytes(rust_frame, 40) == bytes(c_frame, 40),
                "frame {number}"
            );
        }
        // Everything, but that is a lot.
        if case % 50 == 0 {
            let len = size_of::<Database>();
            assert!(bytes(rust, len) == bytes(c, len), "case {case}");
        }
    }
    assert!(found > 500, "{found}");
    free(both);
}

#[test]
fn a_full_frame_fits() {
    let both @ [c, rust] = histories();
    let first = 12_345_i32;
    let mut header = vec![0; HEADER];
    header[..4].copy_from_slice(&1_i32.to_ne_bytes());
    header[36..40].copy_from_slice(&first.to_ne_bytes());
    header[40..44].copy_from_slice(&(first + MAX_STATES as i32).to_ne_bytes());
    // SAFETY: the pointers are valid, and the frame is the last thing behind them.
    unsafe {
        for d in both {
            d.cast::<u8>()
                .copy_from_nonoverlapping(header.as_ptr(), HEADER);
        }
        c_EntityFrame_FetchFrame(c, 0, c.add(1).cast::<Frame>().sub(1));
        EntityFrame_FetchFrame(rust, 0, rust.add(1).cast::<Frame>().sub(1));
        assert_eq!(
            (*rust.add(1).cast::<Frame>().sub(1)).count,
            MAX_STATES as i32
        );
    }
    let len = size_of::<Database>();
    assert!(bytes(rust, len) == bytes(c, len));
    free(both);
}

#[test]
fn clearing_matches() {
    let both @ [c, rust] = histories();
    let eye = [1.5, -2.0, 3.25];
    // SAFETY: the pointers are valid or null, and a frame fits at the start.
    unsafe {
        for eye in [&raw const eye, null()] {
            c_EntityFrame_Clear(c.cast(), eye, 9);
            EntityFrame_Clear(rust.cast(), eye, 9);
            assert!(bytes(rust, HEADER) == bytes(c, HEADER));
        }
        c_EntityFrame_ClearDatabase(c);
        EntityFrame_ClearDatabase(rust);
    }
    let len = size_of::<Database>();
    assert!(bytes(rust, len) == bytes(c, len));
    assert!(bytes(rust, len).iter().all(|&byte| byte == 0));
    free(both);
}
