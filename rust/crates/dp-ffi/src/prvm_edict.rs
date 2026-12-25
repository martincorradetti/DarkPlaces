//! Replaces `prvm_edict.c`, declared in `progsvm.h`: it loads QuakeC programs, and has their
//! entities, global variables and texts, the settings of the virtual machine, and its commands.

mod entities;
mod loader;
mod strings;

pub use entities::*;
pub use loader::*;
pub use strings::*;
