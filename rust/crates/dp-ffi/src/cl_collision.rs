//! Replaces `cl_collision.c`; declared in `cl_collision.h`.
//!
//! What gets in the way of something in the client's world: the map, what the server sent
//! (parts of the map that move, and players), and the entities of the client's own program.
//!
//! The functions for traces belong to the models and are C. They and QuakeC errors may
//! abandon the frame with `longjmp`. So nothing here has a destructor or borrows anything of
//! the engine while they run.

// The signatures are the C ones.
#![allow(clippy::too_many_arguments)]

use core::cell::UnsafeCell;
use core::ffi::{c_char, c_int, c_void};
use core::mem::MaybeUninit;
use core::ptr::{self, NonNull, null, null_mut};

use dp_collision::brush::boxes_touch;
use dp_collision::obstacle::{
    self, Area, EVERYWHERE, MISSILE_MARGIN, Mover, Turn, contents, kind, solid,
};
use dp_geometry::portals::Bounds;
use dp_math::matrix::Matrix;
use dp_math::vector::Vec3;
use dp_net::entity::FrameBlend;
use dp_physics::whole;

use crate::client;
use crate::engine::{self, Setting};
use crate::model::{Model, Texture};
use crate::program::{Entity, Field, FramePart, Program};

type Surface = Option<NonNull<Texture>>;
/// `trace_t`
pub type Trace = dp_collision::trace::Trace<Surface, Option<NonNull<c_void>>>;

const ORIGIN: Vec3 = [0.0; 3];
/// `MAX_EDICTS`
const MAX_ENTITIES: usize = 32768;
/// `MAX_MODELS`
const MAX_MODELS: usize = 8192;
/// `FL_MONSTER`, one of the flags of an entity.
const MONSTER: c_int = 32;

/// `EF_`: how something looks.
mod effect {
    use core::ffi::c_int;

    pub const ADDITIVE: c_int = 32;
    pub const NO_DEPTH_TEST: c_int = 8192;
    /// The player can point at it.
    pub const SELECTABLE: c_int = 16384;
}

/// `RENDER_EXTERIORMODEL`: only visible from outside, as the player's own model.
const EXTERIOR: c_int = 8;

/// The games in which some players are only watching (`gamemode_t`), and what they have
/// instead of points.
const GAMES_WITH_GHOSTS: [c_int; 2] = [5, 32];
const POINTS_OF_GHOSTS: [c_int; 2] = [-666, -616];

/// The start of `entity_render_t`: what the client draws for an entity.
#[repr(C)]
#[derive(Debug)]
pub struct Drawn {
    /// Where it is.
    pub matrix: Matrix,
    /// The opposite of that.
    pub inverse: Matrix,
    /// How opaque it is.
    pub alpha: f32,
    sizes: [f32; 2],
    /// Null if it isn't drawn.
    pub model: *mut Model,
    number: c_int,
    shirt_and_pants: [Vec3; 2],
    /// `EF_` bits.
    pub effects: c_int,
    more_effects: c_int,
    skin: c_int,
    /// `RENDER_` bits.
    pub flags: c_int,
    colors: [Vec3; 2],
    animations: [FrameBlend; 4],
    changed: f64,
    /// Its box in the world.
    pub mins: Vec3,
    /// The highest corner of that.
    pub maxs: Vec3,
    /// The frames of its model that are mixed.
    pub frames: [FramePart; 8],
    /// Its bones (`skeleton_t`), or null.
    pub skeleton: *const c_void,
}

/// The start of `scoreboard_t`: what the client knows about a player.
#[repr(C)]
#[derive(Debug)]
pub struct Score {
    /// Empty if there is no such player.
    pub name: [c_char; 128],
    /// The points.
    pub points: c_int,
}

/// `clientscene_t` in `rust/bridge_common.c`: where the client keeps what traces can hit.
/// Most of it changes with each map and frame.
#[repr(C)]
struct Scene {
    program: *mut Program,
    world: *mut c_void,
    map: *const *mut Model,
    /// Both have [`MAX_MODELS`].
    models: *const *mut Model,
    own_models: *const *mut Model,
    /// Entities of the server, `stride` bytes apart, with [`Drawn`] at `drawn`.
    entities: *const *mut client::Entity,
    stride: usize,
    drawn: usize,
    count: *const c_int,
    space: *const c_int,
    /// For each entity, whether it exists.
    active: *const *const u8,
    /// The numbers of those that are parts of the map.
    map_models: *const *const c_int,
    map_model_count: *const c_int,
    /// The players, `score_stride` bytes apart.
    scores: *const *const Score,
    score_stride: usize,
    players: *const c_int,
    /// The number of the player who uses this client.
    this_player: *const c_int,
    player_mins: *const Vec3,
    player_maxs: *const Vec3,
}

/// The entities of the server, as they are now.
#[derive(Clone, Copy)]
struct Sent {
    first: *mut u8,
    stride: usize,
    drawn: usize,
    space: usize,
}

impl Sent {
    /// An entity, unless there is no space for this number.
    #[inline(always)]
    fn entity(&self, number: c_int) -> Option<*mut client::Entity> {
        let number = usize::try_from(number).ok()?;
        // SAFETY: there are this many.
        (number < self.space).then(|| unsafe { self.first.add(number * self.stride).cast() })
    }

    /// How an entity from [`entity`](Self::entity) is drawn.
    #[inline(always)]
    fn drawn(&self, entity: *mut client::Entity) -> *const Drawn {
        entity.wrapping_byte_add(self.drawn).cast()
    }
}

/// `difftest_t`, see `rust/difftest/README.md`.
#[repr(C)]
pub struct Difftest {
    fixed_clock: bool,
    clock: f64,
    /// Whether traces are recorded.
    pub state: bool,
    record_input: bool,
}

/// `DIFFTEST_CLIENT`
const CLIENT: c_int = 1;

unsafe extern "C" {
    static mut chase_active: Setting;
    static mut sv_debugmove: Setting;
    static mut cl_areagrid_link_SOLID_NOT: Setting;
    static gamemode: c_int;
    static mut difftest: Difftest;

    // This is in `rust/bridge_common.c`.
    fn Bridge_ClientScene() -> *const Scene;

    fn Difftest_WriteTrace(
        side: c_int,
        trace: *const Trace,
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
    );

    // The next two are in `world.c` or its replacement.

    /// Finds up to `maxlist` entities near a box. Returns how many there are.
    fn World_EntitiesInBox(
        world: *mut c_void,
        mins: *const Vec3,
        maxs: *const Vec3,
        maxlist: c_int,
        list: *mut *mut Entity,
    ) -> c_int;
    /// Changes where the world has an entity.
    fn World_LinkEdict(
        world: *mut c_void,
        entity: *mut Entity,
        mins: *const Vec3,
        maxs: *const Vec3,
        link_not_solid: bool,
    );

    /// Traces a line against a box, in `model_brush.c`.
    fn Collision_ClipTrace_Box(
        trace: *mut Trace,
        cmins: *const Vec3,
        cmaxs: *const Vec3,
        start: *const Vec3,
        mins: *const Vec3,
        maxs: *const Vec3,
        end: *const Vec3,
        solid: c_int,
        skipped: c_int,
        skipped_materials: c_int,
        contents: c_int,
        surface_flags: c_int,
        texture: Surface,
    );

    // The rest is in `collision.c` or its replacement. All of these write the whole trace.
    fn Collision_ClipToGenericEntity(
        trace: *mut Trace,
        model: *mut Model,
        frames: *const c_void,
        skeleton: *const c_void,
        bodymins: *const Vec3,
        bodymaxs: *const Vec3,
        bodycontents: c_int,
        matrix: *const Matrix,
        inverse: *const Matrix,
        start: *const Vec3,
        mins: *const Vec3,
        maxs: *const Vec3,
        end: *const Vec3,
        solid: c_int,
        skipped: c_int,
        skipped_materials: c_int,
        extend: f32,
    );
    fn Collision_ClipLineToGenericEntity(
        trace: *mut Trace,
        model: *mut Model,
        frames: *const c_void,
        skeleton: *const c_void,
        bodymins: *const Vec3,
        bodymaxs: *const Vec3,
        bodycontents: c_int,
        matrix: *const Matrix,
        inverse: *const Matrix,
        start: *const Vec3,
        end: *const Vec3,
        solid: c_int,
        skipped: c_int,
        skipped_materials: c_int,
        extend: f32,
        surfaces: bool,
    );
    fn Collision_ClipPointToGenericEntity(
        trace: *mut Trace,
        model: *mut Model,
        frames: *const c_void,
        skeleton: *const c_void,
        bodymins: *const Vec3,
        bodymaxs: *const Vec3,
        bodycontents: c_int,
        matrix: *const Matrix,
        inverse: *const Matrix,
        start: *const Vec3,
        solid: c_int,
        skipped: c_int,
        skipped_materials: c_int,
    );
    fn Collision_ClipToWorld(
        trace: *mut Trace,
        model: *mut Model,
        start: *const Vec3,
        mins: *const Vec3,
        maxs: *const Vec3,
        end: *const Vec3,
        solid: c_int,
        skipped: c_int,
        skipped_materials: c_int,
        extend: f32,
    );
    fn Collision_ClipLineToWorld(
        trace: *mut Trace,
        model: *mut Model,
        start: *const Vec3,
        end: *const Vec3,
        solid: c_int,
        skipped: c_int,
        skipped_materials: c_int,
        extend: f32,
        surfaces: bool,
    );
    fn Collision_ClipPointToWorld(
        trace: *mut Trace,
        model: *mut Model,
        start: *const Vec3,
        solid: c_int,
        skipped: c_int,
        skipped_materials: c_int,
    );
    fn Collision_Cache_ClipLineToGenericEntitySurfaces(
        trace: *mut Trace,
        model: *mut Model,
        matrix: *const Matrix,
        inverse: *const Matrix,
        start: *const Vec3,
        end: *const Vec3,
        solid: c_int,
        skipped: c_int,
        skipped_materials: c_int,
    );
    fn Collision_Cache_ClipLineToWorldSurfaces(
        trace: *mut Trace,
        model: *mut Model,
        start: *const Vec3,
        end: *const Vec3,
        solid: c_int,
        skipped: c_int,
        skipped_materials: c_int,
    );
}

thread_local! {
    /// The entities that a search has found. Lights are also traced in other threads. It
    /// is too large for their stacks, and one trace never starts another.
    static FOUND: Box<[UnsafeCell<*mut Entity>]> =
        (0..MAX_ENTITIES).map(|_| UnsafeCell::new(null_mut())).collect();
}

impl Scene {
    fn get() -> &'static Self {
        // SAFETY: it never changes. The parts of the client that it leads to do.
        unsafe { &*Bridge_ClientScene() }
    }

    /// The model of the map, or null.
    fn map(&self) -> *mut Model {
        // SAFETY: always readable.
        unsafe { *self.map }
    }

    /// The entities of the server, until there are more or less of them.
    fn sent(&self) -> Sent {
        // SAFETY: always readable.
        let (first, space) = unsafe { (*self.entities, *self.space) };
        Sent {
            first: first.cast(),
            stride: self.stride,
            drawn: self.drawn,
            space: crate::raw::length(space),
        }
    }

    /// Whether an entity of the server exists, if there is space for this number.
    fn is_active(&self, number: c_int) -> bool {
        // SAFETY: as many as there are entities.
        unsafe { *(*self.active).offset(number as isize) != 0 }
    }

    /// What is known about a player. The first one has the number 1.
    fn score(&self, player: c_int) -> Option<*const Score> {
        // SAFETY: there is one for each player.
        unsafe {
            let first = *self.scores;
            let exists = !first.is_null() && (1..=*self.players).contains(&player);
            exists.then(|| first.byte_add((player - 1) as usize * self.score_stride))
        }
    }

    /// The model with this number: from the server, or for negative ones from the client's
    /// program.
    fn model(&self, number: c_int) -> *mut Model {
        let (list, place) = match number {
            0 => return null_mut(),
            1.. => (self.models, number),
            _ => (self.own_models, -(number + 1)),
        };
        if place as usize >= MAX_MODELS {
            return null_mut();
        }
        // SAFETY: both lists have this many.
        unsafe { *list.add(place as usize) }
    }

    /// A field with a single number of an entity of the client's program.
    ///
    /// # Safety
    ///
    /// The program must have this entity.
    #[inline(always)]
    unsafe fn float(&self, entity: *mut Entity, field: Field) -> f32 {
        // SAFETY: the caller guarantees this.
        let [value] = unsafe { Program::floats(self.program, entity, field) };
        value
    }

    /// A field with a vector.
    ///
    /// # Safety
    ///
    /// As for [`float`](Self::float).
    #[inline(always)]
    unsafe fn vector(&self, entity: *mut Entity, field: Field) -> Vec3 {
        // SAFETY: the caller guarantees this.
        unsafe { Program::floats(self.program, entity, field) }
    }

    /// Whether an entity is a monster.
    ///
    /// # Safety
    ///
    /// As for [`float`](Self::float).
    #[inline(always)]
    unsafe fn is_monster(&self, entity: *mut Entity) -> bool {
        // SAFETY: the caller guarantees this.
        whole(unsafe { self.float(entity, Field::Flags) }) & MONSTER != 0
    }

    /// The number of an entity of the client's program.
    fn number(&self, entity: *mut Entity) -> c_int {
        // SAFETY: always readable.
        let first = unsafe { (*self.program).entities };
        let distance = (entity as isize).wrapping_sub(first as isize);
        (distance / size_of::<Entity>() as isize) as c_int
    }

    /// The first entity of the client's program, which stands for the world. Null if there
    /// is no program.
    fn world_entity(&self) -> *mut Entity {
        // SAFETY: always readable.
        unsafe { (*self.program).entities }
    }

    /// The entities of the client's program near a box, and how many there are.
    ///
    /// # Safety
    ///
    /// The world must be complete.
    unsafe fn search(&self, area: Area) -> (*const *mut Entity, usize) {
        let list = FOUND.with(|found| UnsafeCell::raw_get(found.as_ptr()));
        // SAFETY: the caller guarantees the world, and the list has this size.
        let count = unsafe {
            let most = MAX_ENTITIES as c_int;
            World_EntitiesInBox(self.world, &area.0, &area.1, most, list)
        };
        // A program can't have more than that.
        (list, crate::raw::length(count).min(MAX_ENTITIES))
    }
}

/// What a trace is made of.
#[derive(Clone, Copy)]
enum Shape {
    Point(Vec3),
    Line {
        start: Vec3,
        end: Vec3,
        /// Whether to hit what is visible instead of what is solid.
        surfaces: bool,
    },
    Box {
        start: Vec3,
        end: Vec3,
        size: Area,
    },
}

/// What it looks for.
#[derive(Clone, Copy)]
struct Target {
    /// See [`kind`].
    kind: c_int,
    /// The entity that moves, or null.
    ignored: *mut Entity,
    /// Contents that stop it, contents to pass through anyway, and materials to pass through.
    solid: c_int,
    skipped: c_int,
    skipped_materials: c_int,
    /// How much further to look.
    extend: f32,
}

/// Which of the client's things count besides the map.
#[derive(Clone, Copy)]
struct Things {
    map_models: bool,
    players: bool,
    /// The entities of the client's program.
    own: bool,
    /// Gets the number of the server's entity that was hit, or 0. Can be null.
    hit: *mut c_int,
}

/// Something with a place that a trace may hit.
struct Obstacle {
    /// The box of `size` counts if this is null.
    model: *mut Model,
    frames: *const c_void,
    skeleton: *const c_void,
    size: Area,
    contents: c_int,
    matrix: *const Matrix,
    inverse: *const Matrix,
}

impl Shape {
    fn start(&self) -> Vec3 {
        match *self {
            Self::Point(start) | Self::Line { start, .. } | Self::Box { start, .. } => start,
        }
    }

    fn end(&self) -> Vec3 {
        match *self {
            Self::Point(end) | Self::Line { end, .. } | Self::Box { end, .. } => end,
        }
    }

    fn size(&self) -> Area {
        match *self {
            Self::Box { size, .. } => size,
            _ => (ORIGIN, ORIGIN),
        }
    }

    /// How much larger it is for monsters, in each direction. Points are boxes for them,
    /// even without this.
    fn margin(&self, kind: c_int) -> Option<f32> {
        match (kind, self) {
            (kind::MISSILE, _) => Some(MISSILE_MARGIN),
            (_, Self::Point(_)) => Some(0.0),
            _ => None,
        }
    }

    /// Its size with such a margin.
    fn larger(&self, margin: f32) -> Area {
        let (mins, maxs) = self.size();
        (mins.map(|x| x - margin), maxs.map(|x| x + margin))
    }

    /// Traces it against the map. This writes the whole trace.
    ///
    /// # Safety
    ///
    /// `map` must be null or completely loaded, and `to` writable.
    #[inline(always)]
    unsafe fn against_map(&self, map: *mut Model, target: &Target, to: *mut Trace) {
        let &Target {
            solid,
            skipped,
            skipped_materials,
            extend,
            ..
        } = target;
        // SAFETY: the caller guarantees this.
        unsafe {
            match self {
                Self::Point(start) => {
                    Collision_ClipPointToWorld(to, map, start, solid, skipped, skipped_materials);
                }
                Self::Line {
                    start,
                    end,
                    surfaces,
                } => Collision_ClipLineToWorld(
                    to,
                    map,
                    start,
                    end,
                    solid,
                    skipped,
                    skipped_materials,
                    extend,
                    *surfaces,
                ),
                Self::Box { start, end, size } => Collision_ClipToWorld(
                    to,
                    map,
                    start,
                    &size.0,
                    &size.1,
                    end,
                    solid,
                    skipped,
                    skipped_materials,
                    extend,
                ),
            }
        }
    }

    /// Traces it against something else. This writes the whole trace.
    ///
    /// # Safety
    ///
    /// The model must be null or completely loaded, and fit to the frames and the skeleton.
    /// Both matrices must be readable, and `to` writable.
    #[inline(always)]
    unsafe fn against(&self, obstacle: &Obstacle, target: &Target, to: *mut Trace) {
        let &Target {
            solid,
            skipped,
            skipped_materials,
            extend,
            ..
        } = target;
        let &Obstacle {
            model,
            frames,
            skeleton,
            size: (ref mins, ref maxs),
            contents,
            matrix,
            inverse,
        } = obstacle;
        // SAFETY: the caller guarantees this.
        unsafe {
            match self {
                Self::Point(start) => Collision_ClipPointToGenericEntity(
                    to,
                    model,
                    frames,
                    skeleton,
                    mins,
                    maxs,
                    contents,
                    matrix,
                    inverse,
                    start,
                    solid,
                    skipped,
                    skipped_materials,
                ),
                Self::Line {
                    start,
                    end,
                    surfaces,
                } => Collision_ClipLineToGenericEntity(
                    to,
                    model,
                    frames,
                    skeleton,
                    mins,
                    maxs,
                    contents,
                    matrix,
                    inverse,
                    start,
                    end,
                    solid,
                    skipped,
                    skipped_materials,
                    extend,
                    *surfaces,
                ),
                Self::Box { start, end, size } => Collision_ClipToGenericEntity(
                    to,
                    model,
                    frames,
                    skeleton,
                    mins,
                    maxs,
                    contents,
                    matrix,
                    inverse,
                    start,
                    &size.0,
                    &size.1,
                    end,
                    solid,
                    skipped,
                    skipped_materials,
                    extend,
                ),
            }
        }
    }
}

/// What a trace has found so far.
struct Search<'a> {
    scene: &'static Scene,
    shape: &'a Shape,
    target: &'a Target,
    /// Where to put the number of the server's entity that was hit, or null.
    hit: *mut c_int,
    /// Everything that can be hit touches this.
    area: Area,
    best: &'a mut Trace,
}

impl Search<'_> {
    /// Traces against something, and keeps what is nearer. `number` is that of an entity of
    /// the server, or 0.
    ///
    /// # Safety
    ///
    /// As for [`Shape::against`], and `hit` must be null or writable.
    #[inline(always)]
    unsafe fn add(
        &mut self,
        shape: &Shape,
        obstacle: &Obstacle,
        number: c_int,
        entity: *mut Entity,
        is_map_model: bool,
    ) {
        let mut trace = MaybeUninit::uninit();
        // SAFETY: the caller guarantees this, and the trace is complete afterwards.
        unsafe {
            shape.against(obstacle, self.target, trace.as_mut_ptr());
            let trace = trace.assume_init_ref();
            if self.best.fraction > trace.fraction && !self.hit.is_null() {
                *self.hit = number;
            }
            self.best
                .combine(trace, NonNull::new(entity.cast()), is_map_model);
        }
    }

    /// Looks at the parts of the map that can move.
    ///
    /// # Safety
    ///
    /// The scene must be complete.
    #[inline(always)]
    unsafe fn map_models(&mut self) {
        let scene = self.scene;
        // SAFETY: the caller guarantees this, and the list has this many. Models of entities
        // are loaded.
        unsafe {
            let (sent, list) = (scene.sent(), *scene.map_models);
            for i in 0..crate::raw::length(*scene.map_model_count) {
                let number = *list.add(i);
                let Some(entity) = sent.entity(number) else {
                    continue;
                };
                let drawn = sent.drawn(entity);
                if !boxes_touch(self.area, ((*drawn).mins, (*drawn).maxs)) {
                    continue;
                }
                let obstacle = Obstacle {
                    model: (*drawn).model,
                    frames: (&raw const (*drawn).frames).cast(),
                    skeleton: (*drawn).skeleton,
                    size: (ORIGIN, ORIGIN),
                    contents: 0,
                    matrix: &raw const (*drawn).matrix,
                    inverse: &raw const (*drawn).inverse,
                };
                self.add(self.shape, &obstacle, number, null_mut(), true);
            }
        }
    }

    /// Looks at other players.
    ///
    /// # Safety
    ///
    /// As for [`map_models`](Self::map_models).
    #[inline(always)]
    unsafe fn players(&mut self) {
        let scene = self.scene;
        // SAFETY: the caller guarantees this.
        unsafe {
            let has_ghosts = GAMES_WITH_GHOSTS.contains(&gamemode);
            let is_ghost =
                |score: *const Score| has_ghosts && POINTS_OF_GHOSTS.contains(&(*score).points);
            let this_player = *scene.this_player;
            if scene.score(this_player).is_some_and(is_ghost) {
                return;
            }
            let (mins, maxs) = (*scene.player_mins, *scene.player_maxs);
            let sent = scene.sent();
            let (active, scores) = (*scene.active, *scene.scores);
            let count = if scores.is_null() { 0 } else { *scene.players };
            for player in 1..count.saturating_add(1) {
                let Some(entity) = sent.entity(player) else {
                    break;
                };
                let place = player as usize;
                let score = scores.byte_add((place - 1) * scene.score_stride);
                if player == this_player
                    || *active.add(place) == 0
                    || (*score).name[0] == 0
                    || is_ghost(score)
                {
                    continue;
                }
                let origin = (*sent.drawn(entity)).matrix.column(3);
                let place = |corner: Vec3| core::array::from_fn(|i| origin[i] + corner[i]);
                if !boxes_touch(self.area, (place(mins), place(maxs))) {
                    continue;
                }
                let obstacle = Obstacle {
                    model: null_mut(),
                    frames: null(),
                    skeleton: null(),
                    size: (mins, maxs),
                    contents: contents::BODY,
                    matrix: &Matrix::translation(origin.map(f64::from)),
                    inverse: &Matrix::translation(origin.map(|x| f64::from(-x))),
                };
                self.add(self.shape, &obstacle, player, null_mut(), false);
            }
        }
    }

    /// Looks at the entities of the client's program.
    ///
    /// # Safety
    ///
    /// As for [`map_models`](Self::map_models). `mover` must be who moves, unless that is
    /// null in the target.
    #[inline(always)]
    unsafe fn own(&mut self, mover: Option<Mover>) {
        let (scene, target) = (self.scene, self.target);
        let kind = target.kind;
        let margin = self.shape.margin(kind);
        let has_size = matches!(self.shape, Shape::Box { .. });
        // SAFETY: the caller guarantees this. All of these entities are in the program, and
        // have the private part for clients.
        unsafe {
            let (list, count) = scene.search(self.area);
            for i in 0..count {
                let touched = *list.add(i);
                let solidity = scene.float(touched, Field::Solid);
                if !obstacle::can_be_hit(kind, solidity) {
                    continue;
                }
                let mins = scene.vector(touched, Field::Mins);
                let maxs = scene.vector(touched, Field::Maxs);
                if let Some(mover) = &mover {
                    let owner = Program::integer(scene.program, touched, Field::Owner);
                    let group = || whole(scene.float(touched, Field::ClipGroup));
                    if mover.ignores(scene.number(touched), owner, group) {
                        continue;
                    }
                    // Points don't collide with points.
                    if !has_size
                        && mins == maxs
                        && !(kind == kind::MISSILE && scene.is_monster(touched))
                    {
                        continue;
                    }
                }
                let has_model = whole(solidity) == solid::MODEL as c_int;
                let model = if has_model || kind == kind::HIT_MODEL {
                    CL_GetModelFromEdict(touched)
                } else {
                    null_mut()
                };
                let matrix = place(scene, touched, !model.is_null());
                let private = (*touched).private;
                let obstacle = Obstacle {
                    model,
                    frames: (&raw const (*private).frames).cast(),
                    skeleton: (&raw const (*private).skeleton).cast(),
                    size: (mins, maxs),
                    contents: obstacle::body(solidity),
                    matrix: &matrix,
                    inverse: &matrix.simple_inverse(),
                };
                let larger;
                let shape = match margin {
                    Some(margin) if scene.is_monster(touched) => {
                        larger = Shape::Box {
                            start: self.shape.start(),
                            end: self.shape.end(),
                            size: self.shape.larger(margin),
                        };
                        &larger
                    }
                    _ => self.shape,
                };
                self.add(shape, &obstacle, 0, touched, solidity == solid::MODEL);
            }
        }
    }
}

/// Where an entity of the client's program is. Only models are turned.
///
/// # Safety
///
/// The program must have this entity.
#[inline(always)]
unsafe fn place(scene: &Scene, entity: *mut Entity, is_turned: bool) -> Matrix {
    // SAFETY: the caller guarantees this.
    unsafe {
        let origin = scene.vector(entity, Field::Origin).map(f64::from);
        if is_turned {
            let angles = scene.vector(entity, Field::Angles).map(f64::from);
            Matrix::entity(origin, angles, 1.0)
        } else {
            Matrix::translation(origin)
        }
    }
}

/// Notes that a trace against the map was one.
fn mark_map(trace: &mut Trace, scene: &Scene) {
    trace.world_start_solid = trace.start_solid;
    trace.model_start_solid = trace.start_solid;
    if trace.start_solid || trace.fraction < 1.0 {
        trace.entity = NonNull::new(scene.world_entity().cast());
    }
}

/// Finds out what something hits on its way.
///
/// # Safety
///
/// The client's scene must be complete, `things.hit` null or writable, and `target.ignored`
/// null or an entity of the client's program.
#[inline(always)]
unsafe fn trace(shape: Shape, mut target: Target, things: Things) -> Trace {
    let scene = Scene::get();
    let mut result = MaybeUninit::uninit();
    // SAFETY: the caller guarantees this. Only the main thread changes settings.
    unsafe {
        if !things.hit.is_null() {
            *things.hit = 0;
        }
        let map = scene.map();
        shape.against_map(map, &target, result.as_mut_ptr());
        let best: &mut Trace = result.assume_init_mut();
        mark_map(best, scene);
        if target.kind != kind::WORLD_ONLY {
            let mut area = area(&shape, target.kind, map, best.end);
            if sv_debugmove.integer != 0 {
                area = EVERYWHERE;
            }
            if target.ignored == scene.world_entity() {
                target.ignored = null_mut();
            }
            let mover = (!target.ignored.is_null()).then(|| mover(scene, target.ignored));
            let mut search = Search {
                scene,
                shape: &shape,
                target: &target,
                hit: things.hit,
                area,
                best: &mut *best,
            };
            if things.map_models {
                search.map_models();
            }
            if things.players {
                search.players();
            }
            if things.own {
                search.own(mover);
            }
        }
        if difftest.state {
            record(best, &shape, &target);
        }
        result.assume_init()
    }
}

/// Where to look for things that a trace may hit.
///
/// # Safety
///
/// `map` must be null or completely loaded.
#[inline(always)]
unsafe fn area(shape: &Shape, kind: c_int, map: *mut Model, end: [f64; 3]) -> Area {
    if let Shape::Point(point) = shape {
        // As in the original, missiles are only larger if they move.
        return obstacle::beside(*point);
    }
    let usual = shape.size();
    let largest = shape
        .margin(kind)
        .map_or(usual, |margin| shape.larger(margin));
    let size = match shape {
        Shape::Point(_) | Shape::Line { .. } => largest,
        Shape::Box { .. } => {
            let mut rounded = usual;
            // SAFETY: the caller guarantees the map.
            unsafe {
                if let Some(round_up) = map.as_ref().and_then(|map| map.brush.round_up_box) {
                    let (mins, maxs) = (&mut rounded.0, &mut rounded.1);
                    round_up(map, &usual.0, &usual.1, mins, maxs);
                }
            }
            obstacle::around(rounded, largest)
        }
    };
    obstacle::area(shape.start(), end, size)
}

/// Who moves.
///
/// # Safety
///
/// `entity` must be one of the client's program. This may leave with `longjmp` if its owner
/// doesn't exist.
unsafe fn mover(scene: &Scene, entity: *mut Entity) -> Mover {
    // SAFETY: the caller guarantees this.
    unsafe {
        let owner = Program::integer(scene.program, entity, Field::Owner);
        // Only to check the number.
        Program::entity(scene.program, owner);
        Mover {
            number: scene.number(entity),
            owner,
            group: whole(scene.float(entity, Field::ClipGroup)),
        }
    }
}

/// Writes down a trace, to compare it with that of another build.
///
/// # Safety
///
/// Only the main thread may call it, while traces are recorded.
#[cold]
unsafe fn record(trace: &Trace, shape: &Shape, target: &Target) {
    let (mins, maxs) = shape.size();
    // SAFETY: the caller guarantees this.
    unsafe {
        Difftest_WriteTrace(
            CLIENT,
            trace,
            &shape.start(),
            &mins,
            &maxs,
            &shape.end(),
            target.kind,
            target.ignored,
            target.solid,
            target.skipped,
            target.skipped_materials,
            target.extend,
        );
    }
}

/// Finds out what is at a point. `hitnetworkentity` gets the number of the server's entity
/// that is there, or 0.
///
/// # Safety
///
/// The client's scene must be complete. `start` must be readable, `passedict` null or an
/// entity of the client's program, and `hitnetworkentity` null or writable. This may leave
/// with `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CL_TracePoint(
    start: *const Vec3,
    kind: c_int,
    passedict: *mut Entity,
    hitsupercontentsmask: c_int,
    skipsupercontentsmask: c_int,
    skipmaterialflagsmask: c_int,
    hitnetworkbrushmodels: bool,
    hitnetworkplayers: bool,
    hitnetworkentity: *mut c_int,
    hitcsqcentities: bool,
) -> Trace {
    let target = Target {
        kind,
        ignored: passedict,
        solid: hitsupercontentsmask,
        skipped: skipsupercontentsmask,
        skipped_materials: skipmaterialflagsmask,
        extend: 0.0,
    };
    let things = Things {
        map_models: hitnetworkbrushmodels,
        players: hitnetworkplayers,
        own: hitcsqcentities,
        hit: hitnetworkentity,
    };
    // SAFETY: the caller guarantees this.
    unsafe { trace(Shape::Point(*start), target, things) }
}

/// Finds out what a line hits first, or what is at a point if it has no length.
///
/// # Safety
///
/// As for [`CL_TracePoint`], and `end` must be readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CL_TraceLine(
    start: *const Vec3,
    end: *const Vec3,
    kind: c_int,
    passedict: *mut Entity,
    hitsupercontentsmask: c_int,
    skipsupercontentsmask: c_int,
    skipmaterialflagsmask: c_int,
    extend: f32,
    hitnetworkbrushmodels: bool,
    hitnetworkplayers: bool,
    hitnetworkentity: *mut c_int,
    hitcsqcentities: bool,
    hitsurfaces: bool,
) -> Trace {
    let target = Target {
        kind,
        ignored: passedict,
        solid: hitsupercontentsmask,
        skipped: skipsupercontentsmask,
        skipped_materials: skipmaterialflagsmask,
        extend,
    };
    let things = Things {
        map_models: hitnetworkbrushmodels,
        players: hitnetworkplayers,
        own: hitcsqcentities,
        hit: hitnetworkentity,
    };
    // SAFETY: the caller guarantees this.
    unsafe {
        let (start, end) = (*start, *end);
        if start == end {
            return trace(
                Shape::Point(start),
                Target {
                    extend: 0.0,
                    ..target
                },
                things,
            );
        }
        let shape = Shape::Line {
            start,
            end,
            surfaces: hitsurfaces,
        };
        trace(shape, target, things)
    }
}

/// Finds out what a box hits first. Without a size, it is a line or a point.
///
/// # Safety
///
/// As for [`CL_TraceLine`], and `mins` and `maxs` must be readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CL_TraceBox(
    start: *const Vec3,
    mins: *const Vec3,
    maxs: *const Vec3,
    end: *const Vec3,
    kind: c_int,
    passedict: *mut Entity,
    hitsupercontentsmask: c_int,
    skipsupercontentsmask: c_int,
    skipmaterialflagsmask: c_int,
    extend: f32,
    hitnetworkbrushmodels: bool,
    hitnetworkplayers: bool,
    hitnetworkentity: *mut c_int,
    hitcsqcentities: bool,
) -> Trace {
    // SAFETY: the caller guarantees this.
    unsafe {
        let (start, mins, maxs, end) = (*start, *mins, *maxs, *end);
        if mins == maxs {
            let moved = |v: Vec3| core::array::from_fn(|i| v[i] + mins[i]);
            let (from, to) = (moved(start), moved(end));
            let mut trace = if start == end {
                CL_TracePoint(
                    &from,
                    kind,
                    passedict,
                    hitsupercontentsmask,
                    skipsupercontentsmask,
                    skipmaterialflagsmask,
                    hitnetworkbrushmodels,
                    hitnetworkplayers,
                    hitnetworkentity,
                    hitcsqcentities,
                )
            } else {
                CL_TraceLine(
                    &from,
                    &to,
                    kind,
                    passedict,
                    hitsupercontentsmask,
                    skipsupercontentsmask,
                    skipmaterialflagsmask,
                    extend,
                    hitnetworkbrushmodels,
                    hitnetworkplayers,
                    hitnetworkentity,
                    hitcsqcentities,
                    false,
                )
            };
            for (end, offset) in trace.end.iter_mut().zip(mins) {
                *end -= f64::from(offset);
            }
            return trace;
        }
        let shape = Shape::Box {
            start,
            end,
            size: (mins, maxs),
        };
        let target = Target {
            kind,
            ignored: passedict,
            solid: hitsupercontentsmask,
            skipped: skipsupercontentsmask,
            skipped_materials: skipmaterialflagsmask,
            extend,
        };
        let things = Things {
            map_models: hitnetworkbrushmodels,
            players: hitnetworkplayers,
            own: hitcsqcentities,
            hit: hitnetworkentity,
        };
        trace(shape, target, things)
    }
}

/// Finds out what a line hits first of what is visible, or remembers it from the last frame.
/// Leaves out players, and models that are animated.
///
/// # Safety
///
/// Only the main thread may call it. The client's scene must be complete, and `start` and
/// `end` readable. This may leave with `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CL_Cache_TraceLineSurfaces(
    start: *const Vec3,
    end: *const Vec3,
    kind: c_int,
    hitsupercontentsmask: c_int,
    skipsupercontentsmask: c_int,
    skipmaterialflagsmask: c_int,
) -> Trace {
    let scene = Scene::get();
    // SAFETY: the caller guarantees this. The functions of the cache write the whole trace.
    unsafe {
        let (start, end) = (*start, *end);
        let mut trace = MaybeUninit::uninit();
        Collision_Cache_ClipLineToWorldSurfaces(
            trace.as_mut_ptr(),
            scene.map(),
            &start,
            &end,
            hitsupercontentsmask,
            skipsupercontentsmask,
            skipmaterialflagsmask,
        );
        let mut best: Trace = trace.assume_init();
        mark_map(&mut best, scene);
        if kind == kind::WORLD_ONLY {
            return best;
        }
        let area = obstacle::area(start, best.end, (ORIGIN, ORIGIN));
        let against = |model, matrix: *const Matrix, inverse: *const Matrix| {
            let mut trace = MaybeUninit::uninit();
            Collision_Cache_ClipLineToGenericEntitySurfaces(
                trace.as_mut_ptr(),
                model,
                matrix,
                inverse,
                &start,
                &end,
                hitsupercontentsmask,
                skipsupercontentsmask,
                skipmaterialflagsmask,
            );
            trace.assume_init()
        };

        let sent = scene.sent();
        for i in 0..crate::raw::length(*scene.map_model_count) {
            let Some(entity) = sent.entity(*(*scene.map_models).add(i)) else {
                continue;
            };
            let drawn = sent.drawn(entity);
            if boxes_touch(area, ((*drawn).mins, (*drawn).maxs)) {
                let matrix = &raw const (*drawn).matrix;
                let trace = against((*drawn).model, matrix, &raw const (*drawn).inverse);
                best.combine(&trace, None, true);
            }
        }

        let (list, count) = scene.search(area);
        for i in 0..count {
            let touched = *list.add(i);
            let model = CL_GetModelFromEdict(touched);
            if model.is_null() || is_animated(touched) {
                continue;
            }
            let solidity = scene.float(touched, Field::Solid);
            if kind == kind::NO_MONSTERS && solidity != solid::MODEL {
                continue;
            }
            let matrix = place(scene, touched, true);
            let trace = against(model, &matrix, &matrix.simple_inverse());
            best.combine(
                &trace,
                NonNull::new(touched.cast()),
                solidity == solid::MODEL,
            );
        }
        best
    }
}

/// Whether the model of an entity isn't just in its first frame.
///
/// # Safety
///
/// `entity` must be one of the client's program.
unsafe fn is_animated(entity: *mut Entity) -> bool {
    // SAFETY: the caller guarantees this.
    unsafe {
        let private = (*entity).private;
        let FramePart { frame, weight } = (&raw const (*private).frames).cast::<FramePart>().read();
        let [_, bones] = (*private).skeleton;
        weight != 1.0 || frame != 0 || bones != 0
    }
}

/// Finds what the player points at, and returns the part of the way to it. `impact` gets the
/// place, `normal` the direction of the surface, and `hitent` the number of the server's
/// entity, or 0.
///
/// # Safety
///
/// The client's scene must be complete, and `start` and `end` readable. Each of the next
/// three must be null or writable. `ignoreent` can be the entity to look through.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CL_SelectTraceLine(
    start: *const Vec3,
    end: *const Vec3,
    impact: *mut Vec3,
    normal: *mut Vec3,
    hitent: *mut c_int,
    ignoreent: *const Drawn,
) -> f32 {
    let scene = Scene::get();
    // SAFETY: the caller guarantees this. There are at least `count` entities.
    unsafe {
        let (start, end) = (*start, *end);
        let mut trace = Trace {
            end: end.map(f64::from),
            ..Trace::new()
        };
        let line =
            |model: *mut Model, frames, bones, trace: *mut Trace, start: &Vec3, end: &Vec3| {
                let function = model.as_ref().and_then(|model| model.trace_line);
                if let Some(trace_line) = function {
                    let to = trace.cast();
                    trace_line(model, frames, bones, to, start, end, contents::SOLID, 0, 0);
                }
            };
        if !hitent.is_null() {
            *hitent = 0;
        }
        line(scene.map(), null(), null(), &mut trace, &start, &end);
        if !normal.is_null() {
            *normal = trace.plane.normal;
        }
        let mut nearest = trace.fraction as f32;
        let way = (
            core::array::from_fn(|i| if start[i] < end[i] { start[i] } else { end[i] }),
            core::array::from_fn(|i| if start[i] > end[i] { start[i] } else { end[i] }),
        );

        let sent = scene.sent();
        for number in 0..*scene.count {
            let Some(entity) = sent.entity(number) else {
                break;
            };
            if !scene.is_active(number) {
                continue;
            }
            let drawn = sent.drawn(entity);
            let model = (*drawn).model;
            if !boxes_touch(((*drawn).mins, (*drawn).maxs), way)
                || model.is_null()
                || (*model).trace_line.is_none()
                || ((*drawn).flags & EXTERIOR != 0 && chase_active.integer == 0)
            {
                continue;
            }
            let is_transparent = (*drawn).alpha < 1.0
                || (*drawn).effects & (effect::ADDITIVE | effect::NO_DEPTH_TEST) != 0;
            let is_selectable = (*entity).current.effects & effect::SELECTABLE != 0;
            if (is_transparent && !is_selectable) || ptr::eq(drawn, ignoreent) {
                continue;
            }
            // First its box, and then exactly.
            let inverse = (*drawn).inverse;
            let (from, to) = (inverse.point(start), inverse.point(end));
            let size = (&raw const (*model).bounds).cast::<Bounds>();
            Collision_ClipTrace_Box(
                &mut trace,
                &raw const (*size).mins,
                &raw const (*size).maxs,
                &from,
                &ORIGIN,
                &ORIGIN,
                &to,
                contents::SOLID,
                0,
                0,
                contents::SOLID,
                0,
                None,
            );
            if f64::from(nearest) < trace.fraction {
                continue;
            }
            let frames = (&raw const (*drawn).frames).cast();
            line(model, frames, (*drawn).skeleton, &mut trace, &from, &to);
            if f64::from(nearest) > trace.fraction {
                if !hitent.is_null() {
                    *hitent = number;
                }
                nearest = trace.fraction as f32;
                if !normal.is_null() {
                    *normal = (*drawn).matrix.direction(trace.plane.normal);
                }
            }
        }
        // Not `clamp`, which keeps what isn't a number.
        let nearest = if nearest >= 0.0 {
            nearest.min(1.0)
        } else {
            0.0
        };
        if !impact.is_null() {
            *impact = core::array::from_fn(|i| start[i] + nearest * (end[i] - start[i]));
        }
        nearest
    }
}

/// Moves a point away from the walls of the map. Without a map, `out` stays as it is.
///
/// # Safety
///
/// The map must be complete, `in_` readable and `out` writable. Both can be the same.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CL_FindNonSolidLocation(in_: *const Vec3, out: *mut Vec3, radius: f32) {
    let map = Scene::get().map();
    // SAFETY: the caller guarantees this.
    unsafe {
        if let Some(find) = map.as_ref().and_then(|map| map.brush.find_free_place) {
            find(map, in_, out, radius);
        }
    }
}

/// The model with this number: from the server, or for negative ones from the client's
/// program. Null if there is none.
#[unsafe(no_mangle)]
pub extern "C" fn CL_GetModelByIndex(modelindex: c_int) -> *mut Model {
    Scene::get().model(modelindex)
}

/// The model of an entity, or null.
///
/// # Safety
///
/// `ed` must be null or an entity of the client's program.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CL_GetModelFromEdict(ed: *mut Entity) -> *mut Model {
    let scene = Scene::get();
    // SAFETY: the caller guarantees this.
    unsafe {
        if ed.is_null() || (*ed).free {
            return null_mut();
        }
        scene.model(whole(scene.float(ed, Field::ModelIndex)))
    }
}

/// Updates the box of an entity in the world, after it was moved or changed.
///
/// # Safety
///
/// `ent` must be an entity of the client's program, and the client's world complete.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CL_LinkEdict(ent: *mut Entity) {
    let scene = Scene::get();
    // SAFETY: the caller guarantees this, and the formats fit the arguments.
    unsafe {
        if ent == scene.world_entity() || (*ent).free {
            return;
        }
        let model = if scene.float(ent, Field::Solid) == solid::MODEL {
            let model = scene.model(whole(scene.float(ent, Field::ModelIndex)));
            // Programs may set the model later.
            if model.is_null() {
                let text = c"edict %i: SOLID_BSP with invalid modelindex!\n";
                engine::Con_Printf(text.as_ptr(), scene.number(ent));
            } else if (*model).trace_box.is_none() {
                let text = c"edict %i: SOLID_BSP with non-collidable model\n";
                engine::Con_DPrintf(text.as_ptr(), scene.number(ent));
            }
            model
        } else {
            null_mut()
        };
        let (mins, maxs) = if model.is_null() {
            let corner = |field| scene.vector(ent, field);
            (corner(Field::Mins), corner(Field::Maxs))
        } else {
            let angles = scene.vector(ent, Field::Angles);
            let turn = Turn::new(angles, scene.vector(ent, Field::AngularVelocity));
            let [still, yaw, any] = (*model).bounds;
            let bounds = match turn {
                Turn::None => still,
                Turn::Yaw => yaw,
                Turn::Any => any,
            };
            (bounds.mins, bounds.maxs)
        };
        let origin = scene.vector(ent, Field::Origin);
        let place = |corner: Vec3| core::array::from_fn(|i| origin[i] + corner[i]);
        let (mins, maxs): Area = (place(mins), place(maxs));
        Program::set_floats(scene.program, ent, Field::AbsMin, mins);
        Program::set_floats(scene.program, ent, Field::AbsMax, maxs);
        let link_all = cl_areagrid_link_SOLID_NOT.integer != 0;
        World_LinkEdict(scene.world, ent, &mins, &maxs, link_all);
    }
}

/// Which contents stop an entity.
///
/// # Safety
///
/// `passedict` must be null or an entity of the client's program.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CL_GenericHitSuperContentsMask(passedict: *const Entity) -> c_int {
    let scene = Scene::get();
    let entity = passedict.cast_mut();
    if entity.is_null() {
        return obstacle::stopped_by(None, || false);
    }
    // SAFETY: the caller guarantees this.
    unsafe {
        match whole(scene.float(entity, Field::HitContents)) {
            0 => {
                let solidity = scene.float(entity, Field::Solid);
                obstacle::stopped_by(Some(solidity), || scene.is_monster(entity))
            }
            chosen => chosen,
        }
    }
}
