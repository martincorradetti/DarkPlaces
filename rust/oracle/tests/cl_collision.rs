//! `cl_collision.c` against its Rust replacement, in made-up scenes of boxes: the same
//! traces against models with the same numbers, and the same results.

use std::cell::Cell;
use std::ffi::c_int;
use std::mem::offset_of;
use std::ptr::{null, null_mut};
use std::sync::{Mutex, PoisonError};

use dp_collision::obstacle::{contents, kind, solid};
use dp_ffi::cl_collision::*;
use dp_ffi::collision::{Collision_Cache_Reset, Collision_Init};
use dp_ffi::model::Model;
use dp_ffi::program::{Entity, Field, FramePart, Private, Program};
use dp_math::vector::Vec3;
use dp_oracle::cl_collision::*;
use dp_oracle::cl_ents_nq::oracle_free_view;
use dp_oracle::collision::{c_Collision_Cache_Reset, c_Collision_Init, settings};
use dp_oracle::meshqueue::oracle_catch_call;
use dp_oracle::r_lightning::oracle_change_value;
use dp_oracle::{Rng, console};

/// The client is the same for all threads.
static CLIENT: Mutex<()> = Mutex::new(());

/// `EF_`, `RENDER_` and `FL_` bits.
const ADDITIVE: c_int = 32;
const NO_DEPTH_TEST: c_int = 8192;
const SELECTABLE: c_int = 16384;
const EXTERIOR: c_int = 8;
const MONSTER: c_int = 32;

#[test]
fn layouts_match() {
    let mut c = [0; 100];
    // SAFETY: there is enough space.
    let count = unsafe { oracle_scene_layout(c.as_mut_ptr()) };
    let place = |field: Field| offset_of!(Program, fields) + field as usize * size_of::<c_int>();
    let bounds = |i: usize| offset_of!(Model, bounds) + i * 24;
    let rust = [
        offset_of!(Drawn, matrix),
        offset_of!(Drawn, inverse),
        offset_of!(Drawn, alpha),
        offset_of!(Drawn, model),
        offset_of!(Drawn, effects),
        offset_of!(Drawn, flags),
        offset_of!(Drawn, mins),
        offset_of!(Drawn, maxs),
        offset_of!(Drawn, frames),
        offset_of!(Drawn, skeleton),
        offset_of!(Score, name),
        offset_of!(Score, points),
        size_of::<FramePart>(),
        offset_of!(Private, frames),
        offset_of!(Private, skeleton),
        offset_of!(Model, brush.find_free_place),
        offset_of!(Model, brush.round_up_box),
        bounds(0),
        bounds(1),
        bounds(2),
        offset_of!(Model, trace_box),
        offset_of!(Model, trace_line),
        place(Field::AbsMax),
        place(Field::AbsMin),
        place(Field::AngularVelocity),
        place(Field::ClipGroup),
        place(Field::HitContents),
        place(Field::ModelIndex),
        place(Field::Owner),
        size_of::<Difftest>(),
        offset_of!(Difftest, state),
        size_of::<Trace>(),
        32768,
        8192,
        5,
        32,
        MONSTER as usize,
        EXTERIOR as usize,
        ADDITIVE as usize,
        NO_DEPTH_TEST as usize,
        SELECTABLE as usize,
        kind::NO_MONSTERS as usize,
        kind::MISSILE as usize,
        kind::WORLD_ONLY as usize,
        kind::HIT_MODEL as usize,
        solid::TRIGGER as usize,
        solid::BOX as usize,
        solid::SLIDE_BOX as usize,
        solid::MODEL as usize,
        solid::CORPSE as usize,
        contents::SOLID as usize,
        contents::BODY as usize,
        contents::CORPSE as usize,
        contents::PLAYER_CLIP as usize,
        contents::MONSTER_CLIP as usize,
        1, // DIFFTEST_CLIENT
    ];
    assert_eq!(c[..count], rust);
}

/// A client with all it knows.
struct World {
    scene: Scene,
    bricks: Vec<Brick>,
    things: Vec<Thing>,
    bodies: Vec<Body>,
    fields: Vec<f32>,
}

/// What a trace looks for.
#[derive(Clone, Copy, Debug)]
struct Target {
    kind: c_int,
    /// The number of the entity that moves, or -1.
    ignored: c_int,
    masks: [c_int; 3],
    extend: f32,
    models: bool,
    players: bool,
    own: bool,
    surfaces: bool,
    /// Whether the number of the entity that was hit is wanted.
    wants_hit: bool,
}

#[derive(Clone, Copy, Debug)]
enum Action {
    Point(Vec3, Target),
    Line(Vec3, Vec3, Target),
    Box(Vec3, Vec3, [Vec3; 2], Target),
    Cached(Vec3, Vec3, Target),
    /// The last is the entity to leave out, or -1. Bits for which results are wanted.
    Select(Vec3, Vec3, c_int, usize),
    /// Whether the result replaces the place.
    FindPlace(Vec3, f32, bool),
    ModelByNumber(c_int),
    /// The entity, or -1.
    ModelOf(c_int),
    HitBy(c_int),
    Link(c_int),
}

#[derive(Clone, Copy, Debug)]
#[allow(dead_code, reason = "compared as text")]
enum Answer {
    None,
    Trace(Trace, c_int),
    Selected(f32, Vec3, Vec3, c_int),
    Place(Vec3),
    Number(c_int),
}

#[derive(Clone, Copy)]
struct Call {
    rust: bool,
    program: *mut Program,
    action: Action,
    answer: Answer,
}

thread_local! {
    /// The function for `call`, which can't have a parameter.
    static CALL: Cell<Call> = const { Cell::new(Call {
        rust: false,
        program: null_mut(),
        action: Action::ModelByNumber(0),
        answer: Answer::None,
    }) };
}

/// Does the action. It may leave with `longjmp`, so nothing here has a destructor.
unsafe extern "C" fn call() {
    let mut call = CALL.get();
    let entity = |number: c_int| -> *mut Entity {
        // SAFETY: the program has this entity.
        unsafe {
            match number {
                0.. => (*call.program).entities.add(number as usize),
                _ => null_mut(),
            }
        }
    };
    let mut hit = -7;
    let to = &raw mut hit;
    let wanted = |target: &Target| if target.wants_hit { to } else { null_mut() };
    let rust = call.rust;
    // SAFETY: the caller has made a scene.
    call.answer = unsafe {
        match call.action {
            Action::Point(start, t) => {
                let [solid, skip, materials] = t.masks;
                let trace = if rust { CL_TracePoint } else { c_CL_TracePoint };
                let result = trace(
                    &start,
                    t.kind,
                    entity(t.ignored),
                    solid,
                    skip,
                    materials,
                    t.models,
                    t.players,
                    wanted(&t),
                    t.own,
                );
                Answer::Trace(result, hit)
            }
            Action::Line(start, end, t) => {
                let [solid, skip, materials] = t.masks;
                let trace = if rust { CL_TraceLine } else { c_CL_TraceLine };
                let result = trace(
                    &start,
                    &end,
                    t.kind,
                    entity(t.ignored),
                    solid,
                    skip,
                    materials,
                    t.extend,
                    t.models,
                    t.players,
                    wanted(&t),
                    t.own,
                    t.surfaces,
                );
                Answer::Trace(result, hit)
            }
            Action::Box(start, end, [mins, maxs], t) => {
                let [solid, skip, materials] = t.masks;
                let trace = if rust { CL_TraceBox } else { c_CL_TraceBox };
                let result = trace(
                    &start,
                    &mins,
                    &maxs,
                    &end,
                    t.kind,
                    entity(t.ignored),
                    solid,
                    skip,
                    materials,
                    t.extend,
                    t.models,
                    t.players,
                    wanted(&t),
                    t.own,
                );
                Answer::Trace(result, hit)
            }
            Action::Cached(start, end, t) => {
                let [solid, skip, materials] = t.masks;
                let trace = if rust {
                    CL_Cache_TraceLineSurfaces
                } else {
                    c_CL_Cache_TraceLineSurfaces
                };
                Answer::Trace(trace(&start, &end, t.kind, solid, skip, materials), 0)
            }
            Action::Select(start, end, ignored, wanted) => {
                let ignored: *const Drawn = match ignored {
                    0.. => oracle_scene_thing(ignored),
                    _ => null(),
                };
                let [mut impact, mut normal] = [[-7.0; 3]; 2];
                let vector = |bit: usize, to: *mut Vec3| match wanted & bit {
                    0 => null_mut(),
                    _ => to,
                };
                let select = if rust {
                    CL_SelectTraceLine
                } else {
                    c_CL_SelectTraceLine
                };
                let fraction = select(
                    &start,
                    &end,
                    vector(1, &raw mut impact),
                    vector(2, &raw mut normal),
                    if wanted & 4 != 0 { to } else { null_mut() },
                    ignored,
                );
                Answer::Selected(fraction, impact, normal, hit)
            }
            Action::FindPlace(start, radius, same) => {
                let find = if rust {
                    CL_FindNonSolidLocation
                } else {
                    c_CL_FindNonSolidLocation
                };
                let [mut from, mut to] = [start, [-7.0; 3]];
                let place = &raw mut from;
                find(place, if same { place } else { &raw mut to }, radius);
                Answer::Place(if same { *place } else { to })
            }
            Action::ModelByNumber(number) => {
                let model = if rust {
                    CL_GetModelByIndex(number)
                } else {
                    c_CL_GetModelByIndex(number)
                };
                Answer::Number(oracle_scene_model(model))
            }
            Action::ModelOf(number) => {
                let get = if rust {
                    CL_GetModelFromEdict
                } else {
                    c_CL_GetModelFromEdict
                };
                Answer::Number(oracle_scene_model(get(entity(number))))
            }
            Action::HitBy(number) => {
                let get = if rust {
                    CL_GenericHitSuperContentsMask
                } else {
                    c_CL_GenericHitSuperContentsMask
                };
                Answer::Number(get(entity(number)))
            }
            Action::Link(number) => {
                let link = if rust { CL_LinkEdict } else { c_CL_LinkEdict };
                link(entity(number));
                Answer::None
            }
        }
    };
    CALL.set(call);
}

/// Does an action. Returns the answer, whether the frame was abandoned, and what was printed.
fn run(
    program: *mut Program,
    action: Action,
    rust: bool,
    patience: c_int,
) -> (Answer, bool, String) {
    CALL.set(Call {
        rust,
        program,
        action,
        answer: Answer::None,
    });
    // SAFETY: the test has the client, and made a scene.
    let stopped = unsafe {
        oracle_scene_patience(patience);
        oracle_catch_call(call)
    };
    let printed = String::from_utf8(console()).unwrap();
    (CALL.get().answer, stopped, printed)
}

/// The same action with both versions.
fn compare(program: *mut Program, action: Action, patience: c_int) -> (Answer, bool, String) {
    let [c, rust] = [false, true].map(|rust| {
        let mut result = run(program, action, rust, patience);
        // Different kinds of what isn't a number don't matter.
        result.2 = result.2.replace("-nan", "nan").replace("nan(ind)", "nan");
        result
    });
    // This text is different for each number, except those that aren't one.
    let text = |(answer, stopped, printed): &_| format!("{stopped} {answer:?}\n{printed}");
    assert_eq!(text(&rust), text(&c), "{action:?}");
    rust
}

impl World {
    /// Makes this the scene of the client, with nothing in the program's world.
    ///
    /// # Safety
    ///
    /// The caller must have the client. `self` must exist while the program is used.
    unsafe fn begin(&mut self) -> *mut Program {
        // SAFETY: the caller guarantees this, and the numbers fit.
        unsafe {
            oracle_scene_models(self.bricks.as_ptr(), self.bricks.len() as c_int);
            let program = oracle_scene(
                &self.scene,
                self.things.as_ptr(),
                self.bodies.as_ptr(),
                self.fields.as_mut_ptr(),
            );
            c_Collision_Cache_Reset(true);
            Collision_Cache_Reset(true);
            console();
            program
        }
    }

    fn field(&self, body: usize, place: usize) -> f32 {
        self.fields[body * place::COUNT + place]
    }
}

/// Makes a world, and puts all its entities into it with one version. Returns the program,
/// what was printed, and all fields. The text also tells which entities can be found.
unsafe fn fill(world: &mut World, rust: bool) -> (*mut Program, String, Vec<u32>) {
    let fields = world.fields.clone();
    // SAFETY: the caller guarantees this.
    let program = unsafe { world.begin() };
    let mut printed = String::new();
    for i in 0..world.bodies.len() {
        let (_, stopped, text) = run(program, Action::Link(i as c_int), rust, 0);
        assert!(!stopped);
        printed += &text;
        // SAFETY: the program has this entity.
        let found = unsafe {
            let private = (*(*program).entities.add(i)).private;
            (*private).links[0].next as usize != 0
        };
        printed += if found { "found\n" } else { "not found\n" };
    }
    let result = world.fields.iter().map(|x| x.to_bits()).collect();
    if !rust {
        world.fields = fields;
    }
    (program, printed, result)
}

fn pick<T: Copy>(rng: &mut Rng, list: &[T]) -> T {
    list[rng.below(list.len())]
}

fn vector(rng: &mut Rng, size: f64) -> Vec3 {
    // Often even numbers, which things have in common.
    let even = rng.below(2) == 0;
    std::array::from_fn(|_| {
        let x = (rng.signed() * size) as f32;
        if even { (x / 16.0).round() * 16.0 } else { x }
    })
}

fn angles(rng: &mut Rng) -> Vec3 {
    let mut angle = || (rng.signed() * 180.0) as f32;
    let any = [angle(), angle(), angle()];
    pick(
        rng,
        &[
            [0.0; 3],
            [0.0, any[1], 0.0],
            [0.0, 90.0, 0.0],
            [0.0, 0.0, any[2]],
            any,
        ],
    )
}

fn size(rng: &mut Rng, largest: f64) -> [Vec3; 2] {
    let mut side = || (rng.signed().abs() * largest) as f32;
    let (mins, maxs) = ([side(), side(), side()], [side(), side(), side()]);
    [mins.map(|x| -x), maxs]
}

fn some_contents(rng: &mut Rng) -> c_int {
    use contents::*;
    pick(
        rng,
        &[SOLID, SOLID, BODY, PLAYER_CLIP, MONSTER_CLIP | SOLID],
    )
}

fn some_world(rng: &mut Rng) -> World {
    let mut brick = |i: usize| {
        let large = if i == 0 { 150.0 } else { 40.0 };
        Brick {
            bounds: [
                size(rng, large),
                size(rng, large * 1.5),
                size(rng, large * 2.0),
            ],
            contents: some_contents(rng),
            // Most have all of them.
            functions: if rng.below(3) > 0 {
                0x3f
            } else {
                rng.below(0x40) as c_int
            },
        }
    };
    let bricks: Vec<_> = (0..6).map(&mut brick).collect();
    let players = rng.below(6);
    let things = (0..players + 1 + rng.below(10))
        .map(|i| {
            let bits = [ADDITIVE, NO_DEPTH_TEST, 1, 0, 0, 0, 0, 0];
            Thing {
                model: rng.below(7) as c_int - 1,
                origin: vector(rng, 150.0),
                angles: angles(rng),
                alpha: pick(rng, &[1.0, 1.0, 1.0, 0.5]),
                effects: pick(rng, &bits),
                flags: pick(rng, &[0, 1, EXTERIOR]),
                sent_effects: pick(rng, &[0, 1, SELECTABLE]),
                frame: rng.below(4) as c_int,
                points: pick(rng, &[0, 7, -666, -616]),
                active: rng.below(6) > 0,
                map: i > players && rng.below(2) == 0,
                named: rng.below(6) > 0,
            }
        })
        .collect::<Vec<_>>();
    let bodies: Vec<_> = (0..1 + rng.below(16))
        .map(|i| Body {
            frame: pick(rng, &[0, 0, 0, 2]),
            weight: pick(rng, &[1.0, 1.0, 1.0, 0.5]),
            bones: pick(rng, &[0, 0, 0, i as c_int + 1]),
            free: i > 0 && rng.below(10) == 0,
        })
        .collect();
    let mut fields = vec![0.0; bodies.len() * place::COUNT];
    for body in fields.chunks_exact_mut(place::COUNT) {
        let mut vectors = |place: usize, v: Vec3| body[place..][..3].copy_from_slice(&v);
        let [mins, maxs] = match rng.below(4) {
            0 => [[0.0; 3]; 2],
            1 => [[8.0, 0.0, -8.0]; 2],
            _ => size(rng, 40.0),
        };
        vectors(place::MINS, mins);
        vectors(place::MAXS, maxs);
        vectors(place::ORIGIN, vector(rng, 150.0));
        vectors(place::ANGLES, angles(rng));
        let speed = angles(rng);
        vectors(place::SPEED, pick(rng, &[[0.0; 3], speed]));
        let kinds = [0.0, 1.0, 2.0, 2.5, 3.0, 3.0, 4.0, 4.0, 4.5, 5.0];
        body[place::SOLID] = pick(rng, &kinds);
        body[place::FLAGS] = pick(rng, &[0.0, MONSTER as f32, 32.5, 1.0, 40.0]);
        let owner = rng.below(bodies.len());
        // The last doesn't exist, which is an error.
        let owner = pick(rng, &[0, 0, 0, 0, 0, 0, owner, owner, owner, 100]);
        body[place::OWNER] = f32::from_bits(owner as u32);
        body[place::GROUP] = pick(rng, &[0.0, 0.0, 0.0, 0.5, 1.0, 1.5, 2.0]);
        // Some models don't exist.
        body[place::MODEL] = (rng.below(18) as f32) - 8.0 + pick(rng, &[0.0, 0.25]);
        body[place::HIT_CONTENTS] = pick(rng, &[0.0, 0.0, 0.0, 0.5, 33.0]);
    }
    let game = pick(rng, &[0, 0, 5, 32, 6]);
    let this_player = match rng.below(players + 1) {
        // These games always have one.
        0 if [5, 32].contains(&game) => 1,
        number => number,
    };
    World {
        scene: Scene {
            world: rng.below(7) as c_int - 1,
            things: things.len() as c_int,
            bodies: bodies.len() as c_int,
            players: players as c_int,
            this_player: this_player as c_int,
            game,
            debug: (rng.below(8) == 0).into(),
            chase: rng.below(2) as c_int,
            link_all: rng.below(2) as c_int,
            patience: 0,
            quiet: false,
            player: size(rng, 32.0),
        },
        bricks,
        things,
        bodies,
        fields,
    }
}

fn some_target(rng: &mut Rng, bodies: usize) -> Target {
    use contents::*;
    let kinds = [0, 1, 2, 2, 3, 4];
    let mut often = |n: usize| rng.below(n) > 0;
    let [models, players, own, surfaces, wants_hit] =
        [often(4), often(3), often(5), often(2), often(4)];
    Target {
        kind: if often(8) {
            pick(rng, &[0, 1, 2, 2, 4])
        } else {
            pick(rng, &kinds)
        },
        ignored: rng.below(bodies + 2) as c_int - 1 - c_int::from(rng.below(bodies + 2) == 0),
        masks: [
            pick(rng, &[SOLID, SOLID | BODY, SOLID | BODY | CORPSE, -1, 0]),
            pick(rng, &[0, 0, 0, 0, PLAYER_CLIP, BODY]),
            pick(rng, &[0, 0, 0, 1]),
        ],
        extend: pick(rng, &[0.0, 16.0, 16.0, -1.0]),
        models,
        players,
        own,
        surfaces,
        wants_hit,
    }
}

impl World {
    /// The start and end of a trace, which usually comes near something.
    fn way(&self, rng: &mut Rng) -> [Vec3; 2] {
        let body = rng.below(self.bodies.len()) * place::COUNT + place::ORIGIN;
        let origin = match rng.below(3) {
            0 => vector(rng, 200.0),
            1 => self.things[rng.below(self.things.len())].origin,
            _ => std::array::from_fn(|i| self.fields[body + i]),
        };
        let [start, end] = way(rng);
        if rng.below(2) == 0 {
            [start, origin]
        } else {
            [start, end].map(|v| std::array::from_fn(|i| v[i] - start[i] + origin[i]))
        }
    }
}

fn way(rng: &mut Rng) -> [Vec3; 2] {
    let start = vector(rng, 200.0);
    match rng.below(8) {
        0 => [start; 2],
        1 => [start, start.map(|x| x + 1.0)],
        2 => [start, [start[0], start[1], start[2] - 200.0]],
        _ => [start, vector(rng, 200.0)],
    }
}

fn some_trace(rng: &mut Rng, world: &World) -> Action {
    let bodies = world.bodies.len();
    let mut target = some_target(rng, bodies);
    target.ignored = target.ignored.min(bodies as c_int - 1).max(-1);
    let [start, end] = world.way(rng);
    match rng.below(8) {
        0 | 1 => Action::Point(start, target),
        2 | 3 => Action::Line(start, end, target),
        4..7 => {
            let size = match rng.below(6) {
                0 => [[0.0; 3]; 2],
                1 => [[-3.0, 0.0, 24.1]; 2],
                2 => [[0.0; 3], [0.0, 0.0, 16.0]],
                _ => size(rng, 24.0),
            };
            Action::Box(start, end, size, target)
        }
        _ => Action::Cached(start, end, target),
    }
}

/// Adds the name of something that happened.
type Happened<'a> = &'a mut dyn FnMut(&'static str);

/// Notes what a trace has shown.
fn describe(world: &World, action: Action, result: &(Answer, bool, String), did: Happened<'_>) {
    let &(Answer::Trace(trace, hit), false, ref printed) = result else {
        return did("abandoned");
    };
    let (target, name) = match action {
        Action::Point(_, target) => (target, "point"),
        Action::Line(_, _, target) => (target, "line"),
        Action::Box(_, _, [mins, maxs], target) if mins != maxs => (target, "box"),
        Action::Box(_, _, _, target) => (target, "box without size"),
        Action::Cached(_, _, target) => (target, "cached"),
        _ => unreachable!(),
    };
    did(name);
    let first: *mut Entity = CALL.get().program.cast();
    assert!(!first.is_null());
    if trace.start_solid {
        did("starts in something");
        if trace.world_start_solid {
            did("starts in the map");
        } else if trace.model_start_solid {
            did("starts in a model");
        }
    } else if trace.fraction < 1.0 {
        did("hits");
    }
    if hit > 0 {
        let thing = &world.things[hit as usize];
        did(if hit <= world.scene.players && !thing.map {
            "hits a player"
        } else {
            "hits a part of the map"
        });
    }
    if printed.contains("bad entity") {
        did("bad owner");
    }
    if printed.contains("round up") {
        did("rounds up");
    }
    if printed.contains("surfaces ") {
        did("uses surfaces");
    }
    if printed.contains("bones 100") {
        did("sent bones");
    }
    // SAFETY: the program still exists.
    let first = unsafe { (*CALL.get().program).entities };
    let Some(entity) = trace.entity else {
        return;
    };
    let number = (entity.as_ptr() as usize - first as usize) / size_of::<Entity>();
    if number == 0 {
        return did("hits the map");
    }
    did("hits an entity");
    assert!(hit <= 0);
    let field = |place| world.field(number, place);
    did(match field(place::SOLID) {
        solid::MODEL => "hits a model",
        4.5 => "almost a model",
        solid::CORPSE => "hits a corpse",
        2.5 => "almost solid",
        _ => "hits a box",
    });
    let is_monster = field(place::FLAGS) as c_int & MONSTER != 0;
    if is_monster && target.kind == kind::MISSILE {
        did("a missile hits a monster");
        if (0..3).all(|i| field(place::MINS + i) == field(place::MAXS + i)) && target.ignored > 0 {
            did("a missile hits a small monster");
        }
    }
    if target.kind == kind::HIT_MODEL && printed.contains(&format!("bones {}", number + 1)) {
        did("entity with bones");
    }
    if target.ignored > 0 {
        did("somebody hits an entity");
    }
}

/// Counts how often things happened.
#[derive(Default)]
struct Counts(std::collections::BTreeMap<&'static str, usize>);

impl Counts {
    fn add(&mut self, name: &'static str) {
        *self.0.entry(name).or_default() += 1;
    }

    fn check(&self, expected: &[(&str, usize)]) {
        for (name, least) in expected {
            let count = self.0.get(name).copied().unwrap_or(0);
            assert!(count >= *least, "{name}: {count}\n{:#?}", self.0);
        }
    }
}

/// Prepares the cache, and the settings for how far traces look.
fn prepare() {
    // SAFETY: the caller has the client.
    unsafe {
        c_Collision_Init();
        Collision_Init();
    }
    for (i, value) in [(0, 0.031_25), (1, 16.0), (2, 0.0), (3, 0.0), (5, 1.0)] {
        for setting in settings()[i] {
            // SAFETY: both are settings.
            unsafe { oracle_change_value(setting, value) };
        }
    }
}

#[test]
fn traces_match() {
    let _lock = CLIENT.lock().unwrap_or_else(PoisonError::into_inner);
    prepare();
    let mut rng = Rng(51);
    let mut counts = Counts::default();
    for _ in 0..6_000 {
        let mut world = some_world(&mut rng);
        // SAFETY: this thread has the client, and the world stays until the next one.
        let program = unsafe {
            let c = fill(&mut world, false);
            let rust = fill(&mut world, true);
            assert_eq!(rust.1, c.1);
            assert_eq!(rust.2, c.2);
            for (text, name) in [
                ("invalid modelindex", "linked without a model"),
                ("debug: edict", "linked with a useless model"),
                ("not found", "not linked"),
            ] {
                if rust.1.contains(text) {
                    counts.add(name);
                }
            }
            rust.0
        };
        for _ in 0..60 {
            let action = some_trace(&mut rng, &world);
            let patience = pick(&mut rng, &[0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 3]);
            let result = compare(program, action, patience);
            let was_recorded = result.2.contains("client: ");
            let is_cached = matches!(action, Action::Cached(..));
            assert_eq!(was_recorded, !is_cached && !result.1);
            describe(&world, action, &result, &mut |name| counts.add(name));
        }
    }
    // SAFETY: nothing uses it any more.
    unsafe { oracle_free_view() };
    counts.check(&[
        ("linked without a model", 1_000),
        ("linked with a useless model", 300),
        ("not linked", 1_000),
        ("point", 20_000),
        ("line", 20_000),
        ("box", 20_000),
        ("box without size", 5_000),
        ("cached", 10_000),
        ("abandoned", 2_000),
        ("starts in the map", 1_000),
        ("starts in a model", 2_000),
        ("hits", 10_000),
        ("hits a player", 500),
        ("hits a part of the map", 1_000),
        ("hits the map", 5_000),
        ("hits a model", 1_000),
        ("almost a model", 300),
        ("hits a corpse", 300),
        ("almost solid", 300),
        ("hits a box", 1_000),
        ("a missile hits a monster", 500),
        ("a missile hits a small monster", 500),
        ("somebody hits an entity", 1_000),
        ("entity with bones", 100),
        ("sent bones", 1_000),
        ("rounds up", 5_000),
        ("bad owner", 500),
        ("uses surfaces", 5_000),
    ]);
}

/// Numbers that are too large, infinite, or aren't any.
#[test]
fn strange_numbers_match() {
    let _lock = CLIENT.lock().unwrap_or_else(PoisonError::into_inner);
    prepare();
    let mut rng = Rng(52);
    let strange = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 1e30, -1e5, -0.0];
    for _ in 0..1_000 {
        let mut world = some_world(&mut rng);
        // SAFETY: as above.
        let program = unsafe { fill(&mut world, true).0 };
        for _ in 0..30 {
            let mut action = some_trace(&mut rng, &world);
            let number = pick(&mut rng, &strange);
            let place = rng.below(3);
            match &mut action {
                Action::Point(start, _) => start[place] = number,
                Action::Line(start, end, _) | Action::Cached(start, end, _) => {
                    [start, end][rng.below(2)][place] = number;
                }
                Action::Box(start, end, [mins, maxs], _) => {
                    [start, end, mins, maxs][rng.below(4)][place] = number;
                }
                _ => unreachable!(),
            }
            // The original can't find entities so far away. What it does depends on the
            // compiler.
            if number.is_nan() || number.abs() > 1e6 {
                match &mut action {
                    Action::Point(_, target)
                    | Action::Line(_, _, target)
                    | Action::Box(_, _, _, target) => target.own = false,
                    _ => continue,
                }
            }
            compare(program, action, 0);
            let [mut start, end] = world.way(&mut rng);
            start[rng.below(3)] = pick(&mut rng, &strange);
            compare(program, Action::Select(start, end, -1, 7), 0);
        }
    }
    // SAFETY: as above.
    unsafe { oracle_free_view() };
}

#[test]
fn selections_match() {
    let _lock = CLIENT.lock().unwrap_or_else(PoisonError::into_inner);
    prepare();
    let mut rng = Rng(53);
    let mut counts = Counts::default();
    for _ in 0..12_000 {
        let mut world = some_world(&mut rng);
        // SAFETY: as above.
        let program = unsafe { world.begin() };
        for _ in 0..20 {
            let [start, end] = world.way(&mut rng);
            let ignored = rng.below(world.things.len() + 1) as c_int - 1;
            let action = Action::Select(start, end, ignored, 7 - rng.below(8) / 5);
            let patience = pick(&mut rng, &[0, 0, 0, 0, 0, 0, 0, 1, 2]);
            let (answer, stopped, _) = compare(program, action, patience);
            let Answer::Selected(fraction, _, _, hit) = answer else {
                assert!(stopped);
                counts.add("abandoned");
                continue;
            };
            if hit <= 0 {
                counts.add(if fraction < 1.0 { "map" } else { "nothing" });
                continue;
            }
            let thing = &world.things[hit as usize];
            assert!(thing.active && hit != ignored);
            counts.add("thing");
            if thing.flags & EXTERIOR != 0 {
                counts.add("from outside");
            }
            if thing.alpha < 1.0 || thing.effects > 1 {
                counts.add("selectable");
            }
        }
    }
    // SAFETY: as above.
    unsafe { oracle_free_view() };
    counts.check(&[
        ("abandoned", 5_000),
        ("map", 5_000),
        ("nothing", 50_000),
        ("thing", 5_000),
        ("from outside", 1_000),
        ("selectable", 1_000),
    ]);
}

#[test]
fn small_functions_match() {
    let _lock = CLIENT.lock().unwrap_or_else(PoisonError::into_inner);
    prepare();
    let mut rng = Rng(54);
    let mut free = 0;
    let mut masks = std::collections::BTreeSet::new();
    let mut models = std::collections::BTreeSet::new();
    let numbers = [
        -8193, -8192, -8191, -7, -6, -1, 0, 1, 6, 7, 8191, 8192, 8193,
    ];
    for _ in 0..1_000 {
        let mut world = some_world(&mut rng);
        // SAFETY: as above.
        let program = unsafe { world.begin() };
        for i in -1..world.bodies.len() as c_int {
            compare(program, Action::ModelOf(i), 0);
            let (mask, ..) = compare(program, Action::HitBy(i), 0);
            let Answer::Number(mask) = mask else {
                unreachable!()
            };
            masks.insert(mask);
        }
        for number in numbers.into_iter().chain([c_int::MAX, c_int::MIN + 1]) {
            let (model, ..) = compare(program, Action::ModelByNumber(number), 0);
            let Answer::Number(model) = model else {
                unreachable!()
            };
            models.insert((number, model));
        }
        let start = vector(&mut rng, 100.0);
        for same in [false, true] {
            let (_, _, printed) = compare(program, Action::FindPlace(start, 5.5, same), 0);
            free += usize::from(!printed.is_empty());
        }
    }
    // SAFETY: as above.
    unsafe { oracle_free_view() };
    use contents::*;
    let usual = SOLID | BODY;
    let expected = [
        usual,
        usual | CORPSE,
        usual | PLAYER_CLIP,
        usual | MONSTER_CLIP,
        33,
    ];
    assert_eq!(masks, expected.into_iter().collect());
    let model = |number| models.iter().find(|(n, _)| *n == number).unwrap().1;
    assert_eq!(
        numbers.map(model),
        [-1, 0, -1, -1, 0, 5, -1, 0, 5, -1, 0, -1, -1]
    );
    assert!(free > 1_000);
}

/// Lights are traced in threads that have less memory for their stack.
#[test]
fn other_threads_can_trace() {
    let _lock = CLIENT.lock().unwrap_or_else(PoisonError::into_inner);
    prepare();
    let mut rng = Rng(55);
    for _ in 0..50 {
        let mut world = some_world(&mut rng);
        // SAFETY: as above.
        let program = unsafe { fill(&mut world, true).0 };
        let mut actions: Vec<_> = (0..20).map(|_| some_trace(&mut rng, &world)).collect();
        // The second time, these would be in the cache.
        actions.retain(|action| !matches!(action, Action::Cached(..)));
        let program = program as usize;
        let trace = |actions: Vec<Action>| -> Vec<String> {
            let trace = |action| format!("{:?}", run(program as *mut Program, action, true, 0));
            actions.into_iter().map(trace).collect()
        };
        let here = trace(actions.clone());
        let there = std::thread::scope(|scope| {
            let builder = std::thread::Builder::new().stack_size(128 * 1024);
            let thread = builder.spawn_scoped(scope, || trace(actions));
            thread.unwrap().join().unwrap()
        });
        assert!(here == there);
    }
    // SAFETY: as above.
    unsafe { oracle_free_view() };
}
