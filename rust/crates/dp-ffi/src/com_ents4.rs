//! Replaces `com_ents4.c`; declared in `protocol.h`.
//!
//! Protocol DP4 sends the changes since a frame that has arrived, the reference.
//! Both sides keep the changes of later frames as commits, and apply them to the
//! reference when it moves on.
//!
//! All memory comes from the pool that the caller chose, because the engine
//! frees a client's pool as a whole, without calling
//! [`EntityFrame4_FreeDatabase`].

use core::ffi::{c_int, c_void};
use core::slice;

use dp_net::entity::{ACTIVE_NETWORK, EntityState};
use dp_net::history::MAX_FRAMES;

use crate::engine::{self, Con_Printf};

/// The states of all entities in the reference frame, by number.
#[repr(C)]
struct Reference {
    pool: *mut c_void,
    frame: c_int,
    capacity: c_int,
    states: *mut EntityState,
}

/// Changes that a frame makes (`entity_database4_commit_t`). Without any it is
/// free to use.
#[repr(C)]
struct Commit {
    frame: c_int,
    count: c_int,
    capacity: c_int,
    states: *mut EntityState,
}

/// `entityframe4_database_t`. Every `states` is null or has room for `capacity`
/// states, all of them initialized, since pool memory is cleared.
#[repr(C)]
pub struct Database {
    reference: Reference,
    commits: [Commit; MAX_FRAMES],
    current: *mut Commit,
    current_entity: c_int,
    latest_frame: c_int,
}

/// Moves states to a larger array. The rest of it is zeros.
///
/// # Safety
///
/// `pool` must be a memory pool, and `states` null or an array from it with at
/// least `count` elements that isn't used afterwards. `capacity` must be at least
/// `count`.
unsafe fn grow(
    pool: *mut c_void,
    states: *mut EntityState,
    count: usize,
    capacity: usize,
) -> *mut EntityState {
    let size = capacity * size_of::<EntityState>();
    // SAFETY: the caller guarantees this. The engine doesn't return if there is
    // no memory left.
    unsafe {
        let new = engine::allocate(pool, size, c"com_ents4.rs", line!()).cast::<EntityState>();
        if !states.is_null() {
            new.copy_from_nonoverlapping(states, count);
            engine::free(states.cast(), c"com_ents4.rs", line!());
        }
        new
    }
}

impl Reference {
    fn states(&mut self) -> &mut [EntityState] {
        if self.states.is_null() {
            return &mut [];
        }
        // SAFETY: the array has this size, see `Database`.
        unsafe { slice::from_raw_parts_mut(self.states, self.capacity as usize) }
    }

    fn reset(&mut self) {
        self.frame = -1;
        self.states().fill(EntityState::DEFAULT);
    }

    /// The state of an entity, with room made for it. Negative numbers count as
    /// zero.
    fn entity(&mut self, number: c_int) -> &mut EntityState {
        let number = number.max(0);
        if self.capacity <= number {
            let old = self.states().len();
            let capacity = (number + 15) & !7;
            // SAFETY: the array came from here, and is replaced.
            self.states = unsafe { grow(self.pool, self.states, old, capacity as usize) };
            self.capacity = capacity;
            for (new, number) in self.states()[old..].iter_mut().zip(old..) {
                *new = EntityState::DEFAULT;
                new.number = number as u16;
            }
        }
        &mut self.states()[number as usize]
    }
}

impl Commit {
    fn states(&self) -> &[EntityState] {
        if self.states.is_null() {
            return &[];
        }
        // SAFETY: the array is at least this large, see `Database`.
        unsafe { slice::from_raw_parts(self.states, self.count.clamp(0, self.capacity) as usize) }
    }
}

impl Database {
    /// Moves the reference to a frame, if its changes are known.
    fn acknowledge(&mut self, frame: c_int, report: bool) -> bool {
        if frame == -1 {
            self.reference.reset();
            for commit in &mut self.commits {
                commit.count = 0;
            }
            return true;
        }
        if self.reference.frame == frame {
            return true;
        }
        let mut found = false;
        for commit in &mut self.commits {
            if commit.count == 0 || commit.frame > frame {
                continue;
            }
            if commit.frame == frame {
                found = true;
                self.reference.frame = frame;
                for new in commit.states() {
                    let old = self.reference.entity(new.number.into());
                    if report && new.active != old.active {
                        let message = if new.active == ACTIVE_NETWORK {
                            c"commit entity %i has become active (modelindex %i)\n"
                        } else {
                            c"commit entity %i has become inactive (modelindex %i)\n"
                        };
                        let [number, model] = [new.number, new.model].map(c_int::from);
                        // SAFETY: the values fit the format.
                        unsafe { Con_Printf(message.as_ptr(), number, model) };
                    }
                    *old = *new;
                }
            }
            // The other side has a later frame, so this one isn't needed.
            commit.count = 0;
        }
        found
    }

    fn print(&self, acknowledged: c_int) {
        let message = c"ack ref:%i database updated to: ref:%i commits:";
        // SAFETY: the values fit the formats.
        unsafe {
            Con_Printf(message.as_ptr(), acknowledged, self.reference.frame);
            for commit in self.commits.iter().filter(|commit| commit.count != 0) {
                Con_Printf(c" %i".as_ptr(), commit.frame);
            }
            Con_Printf(c"\n".as_ptr());
        }
    }
}

/// Makes an empty database in a memory pool.
///
/// # Safety
///
/// `pool` must be a memory pool of the engine that stays as long as the database.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EntityFrame4_AllocDatabase(pool: *mut c_void) -> *mut Database {
    // SAFETY: the caller guarantees the pool. Its memory is cleared, which makes a
    // valid database.
    unsafe {
        let size = size_of::<Database>();
        let d = engine::allocate(pool, size, c"com_ents4.rs", line!()).cast::<Database>();
        (*d).reference.pool = pool;
        (*d).reference.reset();
        d
    }
}

/// Frees a database.
///
/// # Safety
///
/// `d` must come from [`EntityFrame4_AllocDatabase`], and not be used afterwards.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EntityFrame4_FreeDatabase(d: *mut Database) {
    // SAFETY: the caller guarantees this, and all arrays come from the engine.
    unsafe {
        let commits = (*d).commits.iter().map(|commit| commit.states);
        for states in commits.chain([(*d).reference.states]) {
            if !states.is_null() {
                engine::free(states.cast(), c"com_ents4.rs", line!());
            }
        }
        engine::free(d.cast(), c"com_ents4.rs", line!());
    }
}

/// Forgets the reference and all commits, but keeps the memory.
///
/// # Safety
///
/// `d` must be a database, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EntityFrame4_ResetDatabase(d: *mut Database) {
    // SAFETY: the caller guarantees this.
    let d = unsafe { &mut *d };
    d.reference.reset();
    for commit in &mut d.commits {
        commit.count = 0;
    }
}

/// The state of an entity in the reference frame. The result is valid until the
/// database is used with a larger number, reset or freed.
///
/// # Safety
///
/// `d` must be a database, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EntityFrame4_GetReferenceEntity(
    d: *mut Database,
    number: c_int,
) -> *mut EntityState {
    // SAFETY: the caller guarantees this. The rest of the database isn't borrowed,
    // because C code may point into it.
    unsafe { (*d).reference.entity(number) }
}

/// Adds a state to the current commit.
///
/// # Safety
///
/// `d` must be a database whose current commit is one of its own, and `s`
/// readable and not part of that commit.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EntityFrame4_AddCommitEntity(d: *mut Database, s: *const EntityState) {
    // SAFETY: the caller guarantees this, and there is room after growing.
    unsafe {
        let commit = &mut *(*d).current;
        let count = commit.count;
        if commit.capacity <= count {
            let capacity = commit.capacity + 8;
            let (old, size) = (count as usize, capacity as usize);
            commit.states = grow((*d).reference.pool, commit.states, old, size);
            commit.capacity = capacity;
        }
        commit
            .states
            .add(count as usize)
            .copy_from_nonoverlapping(s, 1);
        commit.count = count + 1;
    }
}

/// The other side has received a frame, or none if it is -1. Returns whether that
/// frame is known and is now the reference.
///
/// # Safety
///
/// `d` must be a database, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EntityFrame4_AckFrame(
    d: *mut Database,
    framenum: c_int,
    _servermode: c_int,
) -> c_int {
    // SAFETY: the caller guarantees the first. The setting is only written by the
    // same thread.
    let (d, verbosity) = unsafe { (&mut *d, engine::developer_networkentities.integer) };
    let found = d.acknowledge(framenum, verbosity >= 3);
    if verbosity >= 1 {
        d.print(framenum);
    }
    found.into()
}
