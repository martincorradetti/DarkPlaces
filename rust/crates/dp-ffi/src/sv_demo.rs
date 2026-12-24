//! Replaces `sv_demo.c`; declared in `sv_demo.h`.
//!
//! With `sv_autodemo_perclient`, the server records a demo for each player. It has what the
//! player's client gets, and can also have what that sends.

use core::ffi::{c_char, c_int};
use core::ptr;

use dp_net::demo::{self, END, WHOSE};

use crate::demo as file;
use crate::engine::{self, Setting};
use crate::message::Message;
use crate::program::{Entity, Field, Program, server_program};
use crate::raw;
use crate::server::{Client, PATH, PLAYER_NAME};

unsafe extern "C" {
    /// Whether the game decides which demos are kept.
    static mut sv_autodemo_perclient_discardable: Setting;
}

/// The number of a client's entity, and its address, for messages.
///
/// # Safety
///
/// `client` must be a player on the server, whose program is loaded.
unsafe fn identity(client: *const Client) -> (c_int, *const c_char) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let entity = (*client).entity.cast::<Entity>();
        let number = entity.offset_from((*server_program()).entities) as c_int;
        (number, (&raw const (*client).address).cast())
    }
}

/// Writes a message to the demo of a client, which must have one.
///
/// # Safety
///
/// As for [`SV_WriteDemoMessage`].
unsafe fn write(client: *const Client, data: &[u8], from_client: bool) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let entity = (*client).entity.cast();
        let angles = Program::floats(server_program(), entity, Field::ViewAngles);
        file::write((*client).demo, data, from_client, angles);
    }
}

/// Starts a demo for a client, unless it already has one. `forcetrack` is the number of the
/// music, or -1.
///
/// # Safety
///
/// `client` must be a player on the server, whose program is loaded, and `filename` a C
/// string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn SV_StartDemoRecording(
    client: *mut Client,
    filename: *const c_char,
    forcetrack: c_int,
) {
    // SAFETY: the caller guarantees this, and the format fits the arguments.
    unsafe {
        if !(*client).demo.is_null() {
            return;
        }
        let name: [c_char; PATH] = file::file_name(filename, c"SV_StartDemoRecording");
        let (number, address) = identity(client);
        let format = c"Recording demo for # %d (%s) to %s\n".as_ptr();
        engine::Con_Printf(format, number, address, name.as_ptr());

        // The game decides this anew for each demo.
        let entity = (*client).entity.cast();
        Program::set_floats(server_program(), entity, Field::DiscardableDemo, [0.0]);

        (*client).demo = file::create(name.as_ptr());
        if !(*client).demo.is_null() {
            file::write_track((*client).demo, forcetrack);
        }
    }
}

/// Adds a message to the demo of a client, if there is one. `clienttoserver` says who has
/// sent it.
///
/// # Safety
///
/// `client` must be a player on the server, whose program is loaded, and `sendbuffer` a
/// message.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn SV_WriteDemoMessage(
    client: *mut Client,
    sendbuffer: *const Message,
    clienttoserver: bool,
) {
    // SAFETY: the caller guarantees this.
    unsafe {
        if (*client).demo.is_null() {
            return;
        }
        let data = file::bytes(sendbuffer);
        if !data.is_empty() {
            write(client, data, clienttoserver);
        }
    }
}

/// Completes the demo of a client, if there is one, and deletes it if the game doesn't need
/// it.
///
/// # Safety
///
/// `client` must be a player on the server, whose program is loaded.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn SV_StopDemoRecording(client: *mut Client) {
    // SAFETY: the caller guarantees this, and the formats fit the arguments.
    unsafe {
        if (*client).demo.is_null() {
            return;
        }
        write(client, &[END], false);
        let is_discarded = || {
            let entity = (*client).entity.cast();
            let [discard] = Program::floats(server_program(), entity, Field::DiscardableDemo);
            discard != 0.0
        };
        let format = if sv_autodemo_perclient_discardable.integer != 0 && is_discarded() {
            file::FS_RemoveOnClose((*client).demo);
            c"Stopped recording discardable demo for # %d (%s)\n"
        } else {
            c"Stopped recording demo for # %d (%s)\n"
        };
        let (number, address) = identity(client);
        engine::Con_Printf(format.as_ptr(), number, address);
        file::FS_Close((*client).demo);
        (*client).demo = ptr::null_mut();
    }
}

/// Writes the name of a player to its demo, so that programs can find out whose it is.
///
/// # Safety
///
/// `client` must be a player on the server, whose program is loaded.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn SV_WriteNetnameIntoDemo(client: *mut Client) {
    // SAFETY: the caller guarantees this.
    unsafe {
        if (*client).demo.is_null() {
            return;
        }
        let name = raw::text((&raw const (*client).names[0]).cast());
        let mut message = [0; PLAYER_NAME + WHOSE];
        if let Some(message) = demo::whose(name, &mut message) {
            write(client, message, false);
        }
    }
}
