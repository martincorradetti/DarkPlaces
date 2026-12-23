//! The names of the protocol versions, and the numbers that are sent for them.

use core::ffi::CStr;

use crate::message::Protocol;

/// A protocol version that server and client can choose.
#[derive(Clone, Copy, Debug)]
pub struct Version {
    /// What the server tells the client.
    pub number: i32,
    /// The number inside the engine.
    pub protocol: Protocol,
    /// What the user calls it.
    pub name: &'static CStr,
}

const fn version(number: i32, protocol: Protocol, name: &'static CStr) -> Version {
    Version {
        number,
        protocol,
        name,
    }
}

/// All versions, the preferred ones first. Two have the same number.
pub const VERSIONS: [Version; 15] = [
    version(3505, Protocol::DARKPLACES8, c"DP8"),
    version(3504, Protocol::DARKPLACES7, c"DP7"),
    version(3503, Protocol::DARKPLACES6, c"DP6"),
    version(3502, Protocol::DARKPLACES5, c"DP5"),
    version(3501, Protocol::DARKPLACES4, c"DP4"),
    version(3500, Protocol::DARKPLACES3, c"DP3"),
    version(97, Protocol::DARKPLACES2, c"DP2"),
    version(96, Protocol::DARKPLACES1, c"DP1"),
    version(15, Protocol::QUAKEDP, c"QUAKEDP"),
    version(15, Protocol::QUAKE, c"QUAKE"),
    version(28, Protocol::QUAKEWORLD, c"QW"),
    version(250, Protocol::NEHAHRAMOVIE, c"NEHAHRAMOVIE"),
    version(10000, Protocol::NEHAHRABJP, c"NEHAHRABJP"),
    version(10001, Protocol::NEHAHRABJP2, c"NEHAHRABJP2"),
    version(10002, Protocol::NEHAHRABJP3, c"NEHAHRABJP3"),
];

fn find(matches: impl Fn(&Version) -> bool) -> Option<Version> {
    VERSIONS.iter().copied().find(matches)
}

/// The version with a name, in any case.
pub fn by_name(name: &[u8]) -> Option<Version> {
    find(|version| version.name.to_bytes().eq_ignore_ascii_case(name))
}

/// The first version with a number.
pub fn by_number(number: i32) -> Option<Version> {
    find(|version| version.number == number)
}

/// The version that the engine calls this.
pub fn by_protocol(protocol: Protocol) -> Option<Version> {
    find(|version| version.protocol == protocol)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_version_is_found() {
        for version in VERSIONS {
            let name = version.name.to_bytes();
            let found = [by_name(name), by_protocol(version.protocol)];
            assert!(
                found
                    .iter()
                    .all(|found| found.unwrap().name == version.name)
            );
        }
        assert_eq!(by_number(15).unwrap().protocol, Protocol::QUAKEDP);
        assert!(by_name(b"").is_none() && by_protocol(Protocol::UNKNOWN).is_none());
    }
}
