//! Replaces `phys.c`; declared in `phys.h`. Server and client have this, for the entities
//! of their QuakeC programs.

use core::ffi::{c_char, c_int, c_void};
use core::ptr;

use dp_math::vector::Vec3;
use dp_physics::stuck::{self, Body, Hit, Obstacles, Outcome};

use crate::engine;
use crate::program::{Entity, Field, Program, server_program};

/// `trace_t`
type Trace = dp_collision::trace::Trace<*const c_void, *mut Entity>;

/// What traces hit.
const MOVE_NOMONSTERS: c_int = 1;
const MOVE_WORLDONLY: c_int = 3;
/// A way of moving.
const MOVETYPE_FLY_WORLDONLY: f32 = 33.0;

/// Values of `unstickresult_t`.
const UNSTICK_STUCK: c_int = 0;
const UNSTICK_GOOD: c_int = -1;
const UNSTICK_UNSTUCK: c_int = 1;

unsafe extern "C" {
    fn SV_TraceBox(
        start: *const Vec3,
        mins: *const Vec3,
        maxs: *const Vec3,
        end: *const Vec3,
        kind: c_int,
        ignored: *mut Entity,
        solid: c_int,
        skipped: c_int,
        skipped_materials: c_int,
        extend: f32,
    ) -> Trace;
    /// The last four: whether parts of the map and players that the server sent count,
    /// where to put the number of what was hit, and whether the program's own entities
    /// count.
    fn CL_TraceBox(
        start: *const Vec3,
        mins: *const Vec3,
        maxs: *const Vec3,
        end: *const Vec3,
        kind: c_int,
        ignored: *mut Entity,
        solid: c_int,
        skipped: c_int,
        skipped_materials: c_int,
        extend: f32,
        sent_models: bool,
        sent_players: bool,
        sent_entity: *mut c_int,
        own: bool,
    ) -> Trace;
    fn SV_GenericHitSuperContentsMask(entity: *const Entity) -> c_int;
    fn SV_PointSuperContents(point: *const Vec3) -> c_int;
    /// Ends the engine.
    fn Sys_Error(format: *const c_char, ...) -> !;
    static mut sv_gameplayfix_nudgeoutofsolid_separation: engine::Setting;
    static mut cl_gameplayfix_nudgeoutofsolid_separation: engine::Setting;

    // These three are in `rust/bridge_common.c`.
    fn Bridge_ClientProgram() -> *mut Program;
    fn Bridge_WorldHasHulls(client: bool) -> bool;
    fn Bridge_ServerHasClipNodes() -> bool;
}

/// An entity of the server or the client. Whoever makes one guarantees that the program is
/// loaded and has this entity, and that nothing else uses both meanwhile.
struct ProgramBody {
    program: *mut Program,
    entity: *mut Entity,
}

impl ProgramBody {
    fn vector(&self, field: Field) -> Vec3 {
        // SAFETY: the entity is one of the program's, and only vectors are asked for.
        unsafe { Program::floats(self.program, self.entity, field) }
    }

    /// Which contents stop it. For the client's entities this is wrong, as in C, see
    /// bug 43 in `KNOWN_BUGS.md`.
    fn solid(&self) -> c_int {
        // SAFETY: as above.
        unsafe { SV_GenericHitSuperContentsMask(self.entity) }
    }
}

impl Body for ProgramBody {
    fn origin(&self) -> Vec3 {
        self.vector(Field::Origin)
    }

    fn set_origin(&mut self, origin: Vec3) {
        // SAFETY: the entity is one of the program's, and this is a vector.
        unsafe { Program::set_floats(self.program, self.entity, Field::Origin, origin) };
    }

    fn bounds(&self) -> [Vec3; 2] {
        [Field::Mins, Field::Maxs].map(|field| self.vector(field))
    }

    fn ignores_models(&self) -> bool {
        // SAFETY: as above, for a single number.
        let [kind] = unsafe { Program::floats(self.program, self.entity, Field::MoveType) };
        kind == MOVETYPE_FLY_WORLDONLY
    }

    fn trace(
        &mut self,
        start: Vec3,
        [mins, maxs]: [Vec3; 2],
        end: Vec3,
        obstacles: Obstacles,
        sent_models: bool,
    ) -> Hit {
        let entity = self.entity;
        let kind = match obstacles {
            Obstacles::Map => MOVE_NOMONSTERS,
            Obstacles::World => MOVE_WORLDONLY,
        };
        let solid = self.solid();
        // SAFETY: as above. The vectors are on the stack.
        let trace = unsafe {
            let extend = engine::collision_extendmovelength.value;
            if self.program == server_program() {
                SV_TraceBox(
                    &start, &mins, &maxs, &end, kind, entity, solid, 0, 0, extend,
                )
            } else {
                let none = ptr::null_mut();
                CL_TraceBox(
                    &start,
                    &mins,
                    &maxs,
                    &end,
                    kind,
                    entity,
                    solid,
                    0,
                    0,
                    extend,
                    sent_models,
                    false,
                    none,
                    false,
                )
            }
        };
        Hit {
            fraction: trace.fraction,
            end: trace.end,
            start_solid: trace.start_solid,
            world: trace.world_start_solid,
            model: trace.model_start_solid,
            start_blocked: trace.start_contents & solid != 0,
            depth: trace.start_depth,
            out: trace.start_normal,
        }
    }

    fn is_blocked(&mut self, point: Vec3) -> bool {
        // SAFETY: a point on the stack.
        unsafe { SV_PointSuperContents(&point) & self.solid() != 0 }
    }

    fn has_clip_nodes(&self) -> bool {
        // SAFETY: nothing changes the map meanwhile.
        unsafe { Bridge_ServerHasClipNodes() }
    }

    fn report_bad_end(&mut self) {
        let text =
            c"PHYS_TestEntityPosition: trace.endpos detected to be in solid. NOT using it.\n";
        // SAFETY: a string without arguments.
        unsafe { engine::Con_Printf(text.as_ptr()) };
    }
}

fn number(outcome: Outcome) -> c_int {
    match outcome {
        Outcome::Stuck => UNSTICK_STUCK,
        Outcome::Free => UNSTICK_GOOD,
        Outcome::Freed => UNSTICK_UNSTUCK,
    }
}

/// Whether an entity is stuck at `offset` from its place. If it isn't, this moves it as
/// far as it gets from there to its place.
///
/// # Safety
///
/// `prog` must be the program of the server or the client, `ent` one of its entities, and
/// `offset` readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PHYS_TestEntityPosition(
    prog: *mut Program,
    ent: *mut Entity,
    offset: *const Vec3,
) -> bool {
    let mut body = ProgramBody {
        program: prog,
        entity: ent,
    };
    // SAFETY: the caller guarantees this.
    stuck::is_stuck(&mut body, unsafe { *offset })
}

/// Looks for a place nearby where an entity isn't stuck. `offset` gets the last distance
/// that was tried, if it was stuck. Returns an `unstickresult_t`.
///
/// # Safety
///
/// `prog` must be the program of the server or the client, `ent` one of its entities, and
/// `offset` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PHYS_UnstickEntityReturnOffset(
    prog: *mut Program,
    ent: *mut Entity,
    offset: *mut Vec3,
) -> c_int {
    let mut body = ProgramBody {
        program: prog,
        entity: ent,
    };
    let (outcome, last) = stuck::search(&mut body);
    if let Some(last) = last {
        // SAFETY: the caller guarantees this.
        unsafe { offset.write(last) };
    }
    number(outcome)
}

/// Pushes an entity out of what it is stuck in. Returns an `unstickresult_t`.
///
/// # Safety
///
/// `prog` must be a loaded program and `ent` one of its entities. For another program than
/// the ones of the server and the client, this ends the engine.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PHYS_NudgeOutOfSolid(prog: *mut Program, ent: *mut Entity) -> c_int {
    // SAFETY: the caller guarantees this. Only this thread changes settings.
    let (client, space) = unsafe {
        if prog == server_program() {
            (false, sv_gameplayfix_nudgeoutofsolid_separation.value)
        } else if prog == Bridge_ClientProgram() {
            (true, cl_gameplayfix_nudgeoutofsolid_separation.value)
        } else {
            let format = c"PHYS_NudgeOutOfSolid: cannot be called from %s VM\n";
            Sys_Error(format.as_ptr(), (*prog).name)
        }
    };
    let mut body = ProgramBody {
        program: prog,
        entity: ent,
    };
    // SAFETY: as above.
    number(if unsafe { Bridge_WorldHasHulls(client) } {
        stuck::search(&mut body).0
    } else {
        stuck::nudge(&mut body, space)
    })
}
