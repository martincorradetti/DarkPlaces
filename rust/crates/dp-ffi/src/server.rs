//! `sv`, the running server, and `client_t`, a player on it, for all modules that read
//! them.
//!
//! Both are large, so they are only described up to the last field that Rust uses. The
//! fields that no Rust code uses yet are only here for their size. The oracle compares
//! the layout with what the C compiler makes of the headers.

#![allow(missing_docs, reason = "see server.h, protocol.h and netconn.h")]

use core::ffi::{c_char, c_int, c_uint, c_void};

use dp_net::entity::MAX_ENTITIES;
use dp_net::message::Protocol;
use dp_net::stats::Stats;

use crate::message::Message;

type Vec3 = [f32; 3];

/// Space for the name of a player.
const PLAYER_NAME: usize = 128;
/// Space for the name of a file.
const PATH: usize = 128;
const PACKETS: usize = 256;
const SPAWN_PARAMETERS: usize = 16;
/// How many frames are remembered for clients with a program of their own, and how many
/// entities in each.
const FRAMES: usize = 256;
const FRAME_ENTITIES: usize = 256;

/// `server_t`
#[repr(C)]
#[derive(Debug)]
pub struct Server {
    active: bool,
    paused: bool,
    paused_since: f64,
    loading_game: bool,
    /// The protocol version that it uses.
    pub protocol: c_int,
}

/// `usercmd_t`
#[repr(C)]
#[derive(Debug)]
struct Movement {
    angles: Vec3,
    speeds: [f32; 3],
    cursor: [Vec3; 5],
    cursor_fraction: f32,
    cursor_entity: c_int,
    time: f64,
    received: f32,
    milliseconds: u8,
    buttons: c_int,
    impulse: c_int,
    sequence: c_uint,
    flags: [bool; 2],
    frame_time: f64,
    abilities: [bool; 3],
}

/// `csqcentityframedb_t`
#[repr(C)]
#[derive(Debug)]
struct ProgramFrame {
    number: c_int,
    count: c_int,
    entities: [u16; FRAME_ENTITIES],
    changes: [c_int; FRAME_ENTITIES],
}

/// `client_t`
#[repr(C)]
#[derive(Debug)]
pub struct Client {
    states: [bool; 5],
    signon: c_int,
    rate: c_int,
    burst: c_int,
    connected: f64,
    kept_alive: f64,
    /// Null for one that the server's program controls.
    pub connection: *mut Connection,
    move_sequence: c_uint,
    move_counts: [i8; PACKETS],
    highest_move: c_uint,
    movement: Movement,
    direction: Vec3,
    entity: *mut c_void,
    ping: f32,
    ping_timeout: f64,
    input_timeout: f32,
    spawn_parameters: [f32; SPAWN_PARAMETERS],
    names: [[c_char; PLAYER_NAME]; 2],
    colors_and_frags: [c_int; 4],
    models_and_skins: [[c_char; PATH]; 4],
    address: [c_char; PATH],
    seen: [f32; MAX_ENTITIES],
    program_entities: c_int,
    program_scope: [u8; MAX_ENTITIES],
    program_changes: [c_uint; MAX_ENTITIES],
    program_frames: [ProgramFrame; FRAMES],
    program_frame_places: [c_int; 2],
    name_time: f32,
    latest_frame: c_int,
    weapon: [c_char; PATH],
    weapon_model: c_int,
    camera: c_int,
    databases: [*mut c_void; 3],
    /// Health, ammunition and so on.
    pub stats: Stats,
}

/// `netconn_t`
#[repr(C)]
#[derive(Debug)]
pub struct Connection {
    next: *mut c_void,
    socket: *mut c_void,
    address_type: c_int,
    port: c_int,
    address: [u8; 256],
    times: [f64; 4],
    /// What is sent next in a way that can't be lost.
    pub message: Message,
}

unsafe extern "C" {
    static mut sv: Server;
    static host_client: *mut Client;
}

/// The protocol of the running server.
pub(crate) fn protocol() -> Protocol {
    // SAFETY: only the thread of the server uses it.
    Protocol(unsafe { (&raw const sv.protocol).read() })
}

/// The client that the server is working on. It is the caller's responsibility that there
/// is one.
#[allow(dead_code, reason = "which ones are used depends on the features")]
pub(crate) fn current_client() -> *mut Client {
    // SAFETY: only the thread of the server uses it.
    unsafe { host_client }
}
