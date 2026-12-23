//! `entityframe_database_t`, what a server or a client remembers with the protocols DP1 to
//! DP3, for all modules that use it.

use dp_net::history::{Frame, History};

/// `entityframe_database_t`: the history, and space to work on two frames.
///
/// Callers fetch frames into the same allocation, so no function borrows more than the part
/// it uses.
#[repr(C)]
pub struct Database {
    /// The latest frames.
    pub history: History,
    /// The one that the next is compared with.
    pub delta_frame: Frame,
    /// The next one.
    pub frame_data: Frame,
}
