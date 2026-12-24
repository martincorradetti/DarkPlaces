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
use dp_net::shared::SharedEntities;
use dp_net::stats::Stats;

use crate::message::Message;

type Vec3 = [f32; 3];

/// Space for the name of a player.
pub const PLAYER_NAME: usize = 128;
/// Space for the name of a file.
pub const PATH: usize = 128;
const PACKETS: usize = 256;
const SPAWN_PARAMETERS: usize = 16;
/// Space for a message.
const MESSAGE: usize = 65536;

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
    pub time: f64,
}

/// The start of `server_static_t`, what stays the same when the map changes.
#[repr(C)]
#[derive(Debug)]
pub struct ServerStatic {
    /// How many players there can be.
    pub max_clients: c_int,
    next_max_clients: c_int,
    /// All of them.
    pub clients: *mut Client,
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
    /// The number of its last movement.
    pub move_sequence: c_uint,
    move_counts: [i8; PACKETS],
    highest_move: c_uint,
    movement: Movement,
    direction: Vec3,
    /// Its entity in the program of the server (`prvm_edict_t`).
    pub entity: *mut c_void,
    /// How long messages take, in seconds.
    pub ping: f32,
    ping_timeout: f64,
    input_timeout: f32,
    spawn_parameters: [f32; SPAWN_PARAMETERS],
    /// The current one, and one that the others may still have.
    pub names: [[c_char; PLAYER_NAME]; 2],
    colors_and_frags: [c_int; 4],
    models_and_skins: [[c_char; PATH]; 4],
    /// Where it is in the network, as text.
    pub address: [c_char; PATH],
    seen: [f32; MAX_ENTITIES],
    /// What it knows about the entities that the game sends itself.
    pub shared: SharedEntities,
    name_time: f32,
    latest_frame: c_int,
    weapon: [c_char; PATH],
    weapon_model: c_int,
    /// The entity that it sees everything from.
    pub camera: c_int,
    /// What it knows about the other entities: for the protocols DP1 to DP3, for DP4, and
    /// for later ones. At most one isn't null.
    pub databases: [*mut c_void; 3],
    /// Health, ammunition and so on.
    pub stats: Stats,
    unreliable_data: [u8; MESSAGE],
    unreliable: Message,
    split_count: c_int,
    splits: [c_int; MESSAGE / 16],
    download: *mut c_void,
    download_position: c_int,
    download_started: bool,
    download_name: [c_char; PATH],
    download_deflated: bool,
    has_fixed_angles: bool,
    fixed_angles: Vec3,
    /// The file that records what it gets, or null.
    pub demo: *mut c_void,
    /// How many messages in a row had nothing about entities.
    pub skipped_frames: c_int,
    /// The number of the movement that the last message was for.
    pub answered_move: c_uint,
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
    static mut svs: ServerStatic;
    static mut host_client: *mut Client;
}

/// The protocol of the running server.
#[allow(dead_code, reason = "which ones are used depends on the features")]
pub(crate) fn protocol() -> Protocol {
    // SAFETY: only the thread of the server uses it.
    Protocol(unsafe { (&raw const sv.protocol).read() })
}

/// The time of the running server.
#[allow(dead_code, reason = "which ones are used depends on the features")]
pub(crate) fn time() -> f64 {
    // SAFETY: as above.
    unsafe { (&raw const sv.time).read() }
}

/// How many players the server has space for. They are the first entities.
#[allow(dead_code, reason = "which ones are used depends on the features")]
pub(crate) fn player_limit() -> usize {
    // SAFETY: as above.
    usize::try_from(unsafe { (&raw const svs.max_clients).read() }).unwrap_or(0)
}

/// The clients of the server.
#[allow(dead_code, reason = "which ones are used depends on the features")]
pub(crate) fn clients() -> *mut Client {
    // SAFETY: only the thread of the server uses it.
    unsafe { (&raw const svs.clients).read() }
}

/// The client that the server is working on. It is the caller's responsibility that there
/// is one.
#[allow(dead_code, reason = "which ones are used depends on the features")]
pub(crate) fn current_client() -> *mut Client {
    // SAFETY: only the thread of the server uses it.
    unsafe { host_client }
}
