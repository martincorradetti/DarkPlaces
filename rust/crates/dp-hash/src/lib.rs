//! The two checksums the engine uses for file identity, hash tables and the
//! QuakeWorld and rcon protocols.

#![no_std]
#![forbid(unsafe_code)]

pub mod crc16;
pub mod md4;
