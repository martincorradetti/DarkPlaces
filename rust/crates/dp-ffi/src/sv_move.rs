//! Replaces `sv_move.c`; declared in `server.h` and `prvm_cmds.h`.

use core::ffi::{c_int, c_void};

use dp_math::vector::Vec3;
use dp_physics::monster::{self, Hit, Monster};
use dp_physics::whole;

use crate::engine;
use crate::program::{ARGUMENT, Entity, Field, Global, Program, RETURN, server_program};

/// `trace_t`
type Trace = dp_collision::trace::Trace<*const c_void, *mut Entity>;

/// What traces hit.
const MOVE_NORMAL: c_int = 0;
const MOVE_NOMONSTERS: c_int = 1;

/// Bits of `SUPERCONTENTS`.
const SOLID_OR_BODY: c_int = 0x21;
const LIQUIDS: c_int = 0xe;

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
    fn SV_TraceLine(
        start: *const Vec3,
        end: *const Vec3,
        kind: c_int,
        ignored: *mut Entity,
        solid: c_int,
        skipped: c_int,
        skipped_materials: c_int,
        extend: f32,
    ) -> Trace;
    fn SV_GenericHitSuperContentsMask(entity: *const Entity) -> c_int;
    fn SV_PointSuperContents(point: *const Vec3) -> c_int;
    fn SV_LinkEdict(entity: *mut Entity);
    fn SV_LinkEdict_TouchAreaGrid(entity: *mut Entity);
    /// Turns the entity that the program is working on.
    fn VM_changeyaw(program: *mut Program);
}

/// An entity of the server. Whoever makes one guarantees that its program is loaded and
/// has this entity, and that nothing else uses the server meanwhile.
struct ServerMonster {
    program: *mut Program,
    entity: *mut Entity,
}

impl ServerMonster {
    /// # Safety
    ///
    /// See [`ServerMonster`].
    unsafe fn new(entity: *mut Entity) -> Self {
        Self {
            program: server_program(),
            entity,
        }
    }

    fn vector(&self, entity: *mut Entity, field: Field) -> Vec3 {
        // SAFETY: the entity is one of the program's, and only vectors are asked for.
        unsafe { Program::floats(self.program, entity, field) }
    }

    fn float(&self, field: Field) -> f32 {
        // SAFETY: as above, for single numbers.
        let [x] = unsafe { Program::floats(self.program, self.entity, field) };
        x
    }

    fn set<const N: usize>(&mut self, field: Field, value: [f32; N]) {
        // SAFETY: as above. `N` fits the field.
        unsafe { Program::set_floats(self.program, self.entity, field, value) };
    }

    /// The entity that a field names. This may leave with `longjmp`.
    fn other(&self, field: Field) -> *mut Entity {
        // SAFETY: as above.
        unsafe {
            let number = Program::integer(self.program, self.entity, field);
            Program::entity(self.program, number)
        }
    }

    fn world(&self) -> *mut Entity {
        // SAFETY: the program is loaded.
        unsafe { (*self.program).entities }
    }
}

fn hit(trace: Trace) -> Hit<*mut Entity> {
    Hit {
        fraction: trace.fraction,
        end: trace.end,
        start_solid: trace.start_solid,
        normal_z: trace.plane.normal[2],
        entity: trace.entity,
    }
}

impl Monster for ServerMonster {
    type Entity = *mut Entity;

    fn origin(&self) -> Vec3 {
        self.vector(self.entity, Field::Origin)
    }

    fn set_origin(&mut self, origin: Vec3) {
        self.set(Field::Origin, origin);
    }

    fn bounds(&self) -> [Vec3; 2] {
        [Field::Mins, Field::Maxs].map(|field| self.vector(self.entity, field))
    }

    fn flags(&self) -> i32 {
        whole(self.float(Field::Flags))
    }

    fn set_flags(&mut self, flags: i32) {
        self.set(Field::Flags, [flags as f32]);
    }

    fn enemy_origin(&mut self) -> Option<Vec3> {
        let enemy = self.other(Field::Enemy);
        (enemy != self.world()).then(|| self.vector(enemy, Field::Origin))
    }

    fn set_ground(&mut self, ground: *mut Entity) {
        // Something was hit, so there is an entity. If not, it is the world.
        let number = if ground.is_null() {
            0
        } else {
            (ground.addr().wrapping_sub(self.world().addr()) / size_of::<Entity>()) as c_int
        };
        // SAFETY: the entity is one of the program's.
        unsafe { Program::set_integer(self.program, self.entity, Field::Ground, number) };
    }

    fn link(&mut self) {
        // SAFETY: as above. This can run code of the game, but no reference to anything of
        // the engine exists meanwhile.
        unsafe {
            SV_LinkEdict(self.entity);
            SV_LinkEdict_TouchAreaGrid(self.entity);
        }
    }

    fn trace_line(&mut self, start: Vec3, end: Vec3) -> Hit<*mut Entity> {
        // SAFETY: as above.
        unsafe {
            let solid = SV_GenericHitSuperContentsMask(self.entity);
            let extend = engine::collision_extendmovelength.value;
            let kind = MOVE_NOMONSTERS;
            hit(SV_TraceLine(
                &start,
                &end,
                kind,
                self.entity,
                solid,
                0,
                0,
                extend,
            ))
        }
    }

    fn trace_box(&mut self, start: Vec3, [mins, maxs]: [Vec3; 2], end: Vec3) -> Hit<*mut Entity> {
        let (entity, kind) = (self.entity, MOVE_NORMAL);
        // SAFETY: as above.
        unsafe {
            let solid = SV_GenericHitSuperContentsMask(entity);
            let extend = engine::collision_extendmovelength.value;
            hit(SV_TraceBox(
                &start, &mins, &maxs, &end, kind, entity, solid, 0, 0, extend,
            ))
        }
    }

    fn is_solid(&mut self, point: Vec3) -> bool {
        // SAFETY: a point on the stack.
        unsafe { SV_PointSuperContents(&point) & SOLID_OR_BODY != 0 }
    }

    fn is_liquid(&mut self, point: Vec3) -> bool {
        // SAFETY: as above.
        unsafe { SV_PointSuperContents(&point) & LIQUIDS != 0 }
    }

    fn step_height(&self) -> f32 {
        // SAFETY: C code only changes settings while nothing else uses them.
        unsafe { engine::sv_stepheight.value }
    }

    fn avoids_slopes(&self) -> bool {
        // SAFETY: as above.
        unsafe { engine::sv_gameplayfix_nostepmoveonsteepslopes.integer != 0 }
    }

    fn yaw(&self) -> f32 {
        self.vector(self.entity, Field::Angles)[1]
    }

    fn ideal_yaw(&self) -> f32 {
        self.float(Field::IdealYaw)
    }

    fn set_ideal_yaw(&mut self, yaw: f32) {
        self.set(Field::IdealYaw, [yaw]);
    }

    fn turn(&mut self) {
        // SAFETY: the program is loaded.
        unsafe { VM_changeyaw(self.program) };
    }

    fn random(&mut self) -> i32 {
        // SAFETY: no conditions.
        unsafe { engine::rand() }
    }
}

/// Whether an entity stands on the ground with all corners, or on stairs.
///
/// # Safety
///
/// `ent` must be an entity of the server. This may leave with `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn SV_CheckBottom(ent: *mut Entity) -> bool {
    // SAFETY: the caller guarantees this.
    let mut monster = unsafe { ServerMonster::new(ent) };
    monster::is_supported(&mut monster)
}

/// Moves an entity by a small distance, over slopes and stairs. Returns whether that was
/// possible. If not, it stays where it is. `settrace` has no effect.
///
/// # Safety
///
/// `ent` must be an entity of the server, and `distance` readable. This may leave with
/// `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn SV_movestep(
    ent: *mut Entity,
    distance: *const Vec3,
    relink: bool,
    noenemy: bool,
    _settrace: bool,
) -> bool {
    // SAFETY: the caller guarantees this.
    let (mut monster, distance) = unsafe { (ServerMonster::new(ent), *distance) };
    monster::step(&mut monster, distance, relink, !noenemy)
}

/// `movetogoal(distance)` in QuakeC: walks towards `self.goalentity`.
///
/// # Safety
///
/// `prog` must be the server's program, which is calling this. This may leave with
/// `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn VM_SV_MoveToGoal(prog: *mut Program) {
    // SAFETY: the caller guarantees this. The areas were set when the entities were put
    // into the world.
    unsafe {
        let arguments = (*prog).argument_count;
        if arguments != 1 {
            let format = c"VM_SV_MoveToGoal wrong parameter count %i (1 expected ) !";
            ((*prog).error)(format.as_ptr(), arguments);
        }
        let place = (*prog).global_places[Global::Current as usize] as usize;
        let globals = (*prog).globals;
        let entity = Program::entity(prog, globals.add(place).cast::<c_int>().read());
        let mut monster = ServerMonster::new(entity);
        let goal = monster.other(Field::Goal);
        let distance = globals.add(ARGUMENT).read();

        let able = monster::flag::ON_GROUND | monster::flag::FLY | monster::flag::SWIM;
        if monster.flags() & able == 0 {
            globals.add(RETURN).write(0.0);
            return;
        }
        // Not if the next step touches the enemy.
        let near = || {
            let ([mins, maxs], [goal_mins, goal_maxs]) = (area(entity), area(goal));
            (0..3).all(|i| {
                // Not turned around, for what isn't a number.
                #[allow(clippy::neg_cmp_op_on_partial_ord)]
                {
                    !(goal_mins[i] > maxs[i] + distance) && !(goal_maxs[i] < mins[i] - distance)
                }
            })
        };
        if monster.other(Field::Enemy) != monster.world() && near() {
            return;
        }
        let goal = |monster: &ServerMonster| monster.vector(goal, Field::Origin);
        monster::walk_to(&mut monster, goal, distance);
    }
}

/// The box of an entity when it was put into the world.
///
/// # Safety
///
/// It must be an entity of the server.
unsafe fn area(entity: *mut Entity) -> [Vec3; 2] {
    // SAFETY: the caller guarantees this.
    unsafe {
        let private = (*entity).private;
        [(*private).mins, (*private).maxs]
    }
}
