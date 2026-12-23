//! Replaces `protocol.c`; declared in `protocol.h`.

use core::ffi::{CStr, c_char, c_int};

use dp_net::entity::EntityState;
use dp_net::message::Protocol;
use dp_net::protocol::{VERSIONS, Version, by_name, by_number, by_protocol};
use dp_net::stats::{COUNT, RELIABLE};

use crate::message::Message;
use crate::raw::text;
use crate::{engine, server};

/// `svc_updatestat`: a number and a value with 32 bits. QuakeWorld uses the same number
/// for a value with 8 bits.
const UPDATE_STAT: u8 = 3;
/// `qw_svc_updatestatlong`: QuakeWorld's version for 32 bits.
const QUAKEWORLD_UPDATE_STAT_LONG: u8 = 38;

/// What the first update of an entity is compared with. Read-only, so that writing to it
/// crashes. No C code does.
#[unsafe(no_mangle)]
pub static defaultstate: EntityState = EntityState::DEFAULT;

fn protocol(version: Option<Version>) -> c_int {
    version
        .map_or(Protocol::UNKNOWN, |version| version.protocol)
        .0
}

/// The protocol version with a name, in any case, or 0.
///
/// # Safety
///
/// `s` must be a string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Protocol_EnumForName(s: *const c_char) -> c_int {
    // SAFETY: the caller guarantees this.
    protocol(by_name(unsafe { text(s) }))
}

/// The name of a protocol version.
#[unsafe(no_mangle)]
pub extern "C" fn Protocol_NameForEnum(p: c_int) -> *const c_char {
    by_protocol(Protocol(p))
        .map_or(c"UNKNOWN", |version| version.name)
        .as_ptr()
}

/// The protocol version with a number, or 0.
#[unsafe(no_mangle)]
pub extern "C" fn Protocol_EnumForNumber(n: c_int) -> c_int {
    protocol(by_number(n))
}

/// The number that is sent for a protocol version, or 0.
#[unsafe(no_mangle)]
pub extern "C" fn Protocol_NumberForEnum(p: c_int) -> c_int {
    by_protocol(Protocol(p)).map_or(0, |version| version.number)
}

/// Writes the names of all protocol versions with spaces in between.
///
/// # Safety
///
/// `buffer` must be writable for `buffersize` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Protocol_Names(buffer: *mut c_char, buffersize: usize) {
    if buffersize < 1 {
        return;
    }
    // SAFETY: there is space for at least one byte.
    unsafe { *buffer = 0 };
    // The engine also warns if the buffer is too small.
    // SAFETY: the caller guarantees the buffer, and it always contains a string.
    let append = |name: &CStr| unsafe {
        let function = c"Protocol_Names".as_ptr();
        engine::dp__strlcat(buffer, name.as_ptr(), buffersize, function, line!());
    };
    for (i, version) in VERSIONS.iter().enumerate() {
        if i > 0 {
            append(c" ");
        }
        append(version.name);
    }
}

/// Remembers the stats of the current client, and which of them have changed.
///
/// # Safety
///
/// There must be a current client, and `stats` must be readable and not part of it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Protocol_UpdateClientStats(stats: *const [c_int; COUNT]) {
    // SAFETY: the caller guarantees this.
    unsafe { (*server::current_client()).stats.update(&*stats) };
}

/// Tells the current client about stats that have changed, in a message that can't be
/// lost. For protocols that don't have a better way.
///
/// # Safety
///
/// There must be a current client. This may leave with `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Protocol_WriteStatsReliable() {
    let client = server::current_client();
    // SAFETY: the caller guarantees the client. The message isn't part of it.
    unsafe {
        if (*client).connection.is_null() {
            return;
        }
        let message = &raw mut (*(*client).connection).message;
        let quakeworld = server::protocol() == Protocol::QUAKEWORLD;
        for stat in RELIABLE {
            let Some(value) = (*client).stats.take_change(stat) else {
                continue;
            };
            // In three parts, because a full message starts again with the part that
            // doesn't fit.
            let byte = u8::try_from(value).ok().filter(|_| quakeworld);
            let long = quakeworld && byte.is_none();
            let command = if long {
                QUAKEWORLD_UPDATE_STAT_LONG
            } else {
                UPDATE_STAT
            };
            Message::append(message, &[command]);
            Message::append(message, &[stat]);
            match byte {
                Some(value) => Message::append(message, &[value]),
                None => Message::append(message, &value.to_le_bytes()),
            }
        }
    }
}
