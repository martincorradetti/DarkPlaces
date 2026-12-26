//! Text formats of the engine. Strings are bytes, because games use characters
//! that aren't valid UTF-8.

#![no_std]
#![forbid(unsafe_code)]

pub mod case;
pub mod characters;
pub mod color;
pub mod entity;
pub mod game;
pub mod infostring;
pub mod pattern;
pub mod rule;
pub mod savegame;
pub mod setting;
pub mod wide;
