//! `protocol.c` against its Rust replacement.

use std::ffi::{CStr, CString, c_int};
use std::mem::offset_of;
use std::sync::{Mutex, PoisonError};

use dp_ffi::com_msg::Message;
use dp_ffi::protocol::*;
use dp_ffi::server::{Client, Connection, Server};
use dp_net::entity::EntityState;
use dp_net::stats::{COUNT, RELIABLE, Stats};
use dp_oracle::com_ents4::c_defaultstate;
use dp_oracle::com_msg::{oracle_catch, oracle_message_state};
use dp_oracle::{Rng, protocol::*};

/// The server and its current client are the same for all threads, so only one test uses
/// them at a time.
static SERVER: Mutex<()> = Mutex::new(());

#[test]
fn layout_matches() {
    let mut c = [0; 32];
    // SAFETY: there is enough space.
    let count = unsafe { oracle_server_layout(c.as_mut_ptr()) };
    // The marks come first, then the values.
    let stats = offset_of!(Client, stats);
    let mut rust = vec![
        offset_of!(Server, protocol),
        offset_of!(Client, connection),
        stats,
        stats + COUNT / 8,
        COUNT / 8,
        size_of::<Stats>() - COUNT / 8,
        offset_of!(Connection, message),
        size_of::<Message>(),
        offset_of!(Message, overflowed),
        offset_of!(Message, data),
        offset_of!(Message, capacity),
        offset_of!(Message, size),
        offset_of!(Message, position),
        offset_of!(Message, bad_read),
    ];
    rust.extend(RELIABLE.map(usize::from));
    assert_eq!(rust, c[..count]);
}

#[test]
fn default_state_matches() {
    // SAFETY: a constant.
    let c = unsafe { c_defaultstate };
    assert_eq!(defaultstate, c);
    assert_eq!(EntityState::DEFAULT, c);
}

#[test]
fn names_and_numbers_match() {
    let mut found = 0;
    for n in (-10..20_000).chain([c_int::MIN, c_int::MAX]) {
        // SAFETY: no conditions, and all names are strings.
        unsafe {
            let version = c_Protocol_EnumForNumber(n);
            found += c_int::from(version != 0);
            assert_eq!(Protocol_EnumForNumber(n), version, "{n}");
            assert_eq!(Protocol_NumberForEnum(n), c_Protocol_NumberForEnum(n));
            let c = CStr::from_ptr(c_Protocol_NameForEnum(n));
            assert_eq!(CStr::from_ptr(Protocol_NameForEnum(n)), c, "{n}");
        }
    }
    assert_eq!(found, 14);

    // SAFETY: the buffer is large enough, and contains a string afterwards.
    let names = unsafe {
        let (mut c, mut rust) = ([1; 200], [1; 200]);
        c_Protocol_Names(c.as_mut_ptr(), 200);
        Protocol_Names(rust.as_mut_ptr(), 200);
        assert_eq!(rust, c);
        let text = CStr::from_ptr(c.as_ptr()).to_str().unwrap().to_owned();
        // Just enough space.
        let (mut c, mut rust) = ([1; 200], [1; 200]);
        c_Protocol_Names(c.as_mut_ptr(), text.len() + 1);
        Protocol_Names(rust.as_mut_ptr(), text.len() + 1);
        assert_eq!(rust, c);
        // None at all.
        Protocol_Names(rust.as_mut_ptr(), 0);
        assert_eq!(rust, c);
        text
    };

    let mut rng = Rng(3);
    let mut found = 0;
    let names: Vec<_> = names.split(' ').chain(["", "UNKNOWN", "DP"]).collect();
    assert_eq!(names.len(), 18);
    for _ in 0..100_000 {
        // A name in any case, sometimes with a wrong character or a wrong end.
        let mut name = names[rng.below(names.len())].as_bytes().to_vec();
        for byte in &mut name {
            match rng.below(30) {
                0 => *byte = 1 + rng.below(255) as u8,
                1..15 => *byte = byte.to_ascii_lowercase(),
                _ => {}
            }
        }
        match rng.below(8) {
            0 => name.push(b'1' + rng.below(4) as u8),
            1 => drop(name.pop()),
            _ => {}
        }
        let name = CString::new(name).unwrap();
        // SAFETY: a string.
        unsafe {
            let version = c_Protocol_EnumForName(name.as_ptr());
            assert_eq!(Protocol_EnumForName(name.as_ptr()), version, "{name:?}");
            found += c_int::from(version != 0);
        }
    }
    assert!((30_000..90_000).contains(&found), "{found}");
}

extern "C" fn c_write(_: *mut Message, _: u32, _: u64) {
    // SAFETY: the test sets the client first.
    unsafe { c_Protocol_WriteStatsReliable() };
}

extern "C" fn rust_write(_: *mut Message, _: u32, _: u64) {
    // SAFETY: as above.
    unsafe { Protocol_WriteStatsReliable() };
}

/// The stats of a client as numbers: the marks and the values.
fn stats(client: *const Client) -> Vec<u8> {
    // SAFETY: the client exists, and its stats have no gaps.
    unsafe {
        let stats = (&raw const (*client).stats).cast::<u8>();
        std::slice::from_raw_parts(stats, size_of::<Stats>()).to_vec()
    }
}

/// The unread message of a client: its state, and its bytes.
fn message(client: *const Client) -> ([c_int; 5], Vec<u8>) {
    // SAFETY: the client has a connection, and the data is as long as it says.
    unsafe {
        let message = &raw const (*(*client).connection).message;
        let mut state = [0; 5];
        oracle_message_state(message, &mut state);
        let data = std::slice::from_raw_parts((*message).data, state[2] as usize);
        (state, data.to_vec())
    }
}

#[test]
fn stats_match() {
    let _lock = SERVER.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(8);
    let (mut aborted, mut restarted, mut bytes) = (0, 0, 0);
    for case in 0..2_000 {
        // Small messages get full.
        let size = [40_000, 5 + rng.below(100) as c_int][rng.below(2)];
        let overflow = rng.below(2) == 0;
        // SAFETY: both clients are complete, and freed at the end.
        let [c, rust] = [(); 2].map(|()| unsafe { oracle_client(size, overflow) });
        let mut current = [0; COUNT];
        for step in 0..30 {
            let place = format!("case {case} step {step}");
            for _ in 0..rng.below(6) {
                let stat = if rng.below(3) == 0 {
                    rng.below(COUNT)
                } else {
                    rng.below(24)
                };
                current[stat] = match rng.below(4) {
                    0 => rng.bits() as c_int,
                    1 => [-1, 0, 255, 256][rng.below(4)],
                    _ => rng.below(300) as c_int,
                };
            }
            // SAFETY: as above, and one thread at a time.
            unsafe {
                // QuakeWorld, or any other, even if there is no such protocol.
                let protocol = [12, rng.below(18) as c_int][rng.below(2)];
                oracle_set_protocol(protocol);
                oracle_use_client(c);
                c_Protocol_UpdateClientStats(&current);
                oracle_use_client(rust);
                Protocol_UpdateClientStats(&current);
                assert_eq!(stats(rust), stats(c), "{place}");
                if rng.below(3) == 0 {
                    continue;
                }
                // Clients that the server controls have no connection.
                let connections = [c, rust].map(|client| (*client).connection);
                let none = rng.below(10) == 0;
                if none {
                    for client in [c, rust] {
                        (*client).connection = std::ptr::null_mut();
                    }
                }
                let unused = std::ptr::null_mut();
                oracle_use_client(c);
                let left = oracle_catch(c_write, unused, 0, 0);
                oracle_use_client(rust);
                assert_eq!(oracle_catch(rust_write, unused, 0, 0), left, "{place}");
                (*c).connection = connections[0];
                (*rust).connection = connections[1];
                assert_eq!(stats(rust), stats(c), "{place}");
                let sent = message(c);
                assert_eq!(message(rust), sent, "{place}");
                aborted += usize::from(left);
                restarted += usize::from(sent.0[0] != 0);
                bytes += sent.1.len();
                if left {
                    break;
                }
            }
        }
        // SAFETY: as above.
        unsafe {
            oracle_free_client(c);
            oracle_free_client(rust);
        }
    }
    let enough = aborted > 200 && restarted > 300 && bytes > 100_000;
    assert!(enough, "{aborted} {restarted} {bytes}");
}
