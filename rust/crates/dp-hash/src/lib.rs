//! The two checksums the engine uses for file identity, hash tables and the
//! QuakeWorld and rcon protocols, and signatures made with them.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod crc16;
pub mod hmac;
pub mod md4;
