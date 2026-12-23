//! `sv_move.c` against its Rust replacement, in a made-up landscape of steps, cliffs and
//! water: the same calls of the engine with the same numbers, and the same entities
//! afterwards, also when the game changes something meanwhile.

use std::ffi::c_int;
use std::ptr::null_mut;
use std::sync::{Mutex, PoisonError};

use dp_ffi::message::Message;
use dp_ffi::program::{ARGUMENT, Program, RETURN};
use dp_ffi::sv_move::*;
use dp_oracle::com_msg::oracle_catch;
use dp_oracle::fractalnoise::srand;
use dp_oracle::{Rng, console, sv_move::*};

/// The server is the same for all threads.
static SERVER: Mutex<()> = Mutex::new(());

const COUNT: usize = 5;

/// All numbers of a program.
#[derive(Clone)]
struct Game {
    fields: [f32; COUNT * FIELDS],
    globals: [f32; GLOBALS],
}

impl Game {
    fn entity(&mut self, number: usize) -> &mut [f32] {
        &mut self.fields[number * FIELDS..][..FIELDS]
    }

    /// The sign and contents of something that isn't a number don't matter.
    fn bits(&self) -> Vec<u32> {
        let all = self.fields.iter().chain(&self.globals);
        all.map(|x| if x.is_nan() { f32::NAN } else { *x }.to_bits())
            .collect()
    }
}

/// The number of an entity is stored as an integer.
fn reference(number: i32) -> f32 {
    f32::from_bits(number as u32)
}

#[derive(Clone, Copy, Debug)]
enum Action {
    Check,
    Step {
        distance: [f32; 3],
        link: bool,
        no_enemy: bool,
    },
    ToGoal,
}

struct Call {
    program: *mut Program,
    action: Action,
    rust: bool,
    result: bool,
}

extern "C" fn run(_: *mut Message, _: u32, call: u64) {
    let call = call as *mut Call;
    // SAFETY: the test passes a complete `Call`, and the program has the entity 1.
    unsafe {
        let Call {
            program,
            action,
            rust,
            ..
        } = *call;
        let entity = oracle_walker(1);
        (*call).result = match action {
            Action::Check => [c_SV_CheckBottom, SV_CheckBottom][usize::from(rust)](entity),
            Action::Step {
                distance,
                link,
                no_enemy,
            } => [c_SV_movestep, SV_movestep][usize::from(rust)](
                entity, &distance, link, no_enemy, false,
            ),
            Action::ToGoal => {
                [c_VM_SV_MoveToGoal, VM_SV_MoveToGoal][usize::from(rust)](program);
                true
            }
        };
    }
}

struct Settings {
    seed: u32,
    step: f32,
    avoid_slopes: bool,
    surprises: c_int,
    arguments: c_int,
}

/// What an action does: the calls, whether the program was stopped, the result and all
/// numbers.
fn act(game: &Game, settings: &Settings, action: Action, rust: bool) -> (String, bool, bool, Game) {
    let mut game = game.clone();
    let mut call = Call {
        program: null_mut(),
        action,
        rust,
        result: false,
    };
    // SAFETY: only this thread uses the server, and the memory is there long enough.
    let stopped = unsafe {
        let (fields, globals) = (game.fields.as_mut_ptr(), game.globals.as_mut_ptr());
        call.program = oracle_walkers(COUNT as c_int, fields, globals);
        oracle_set_argument_count(settings.arguments);
        let slopes = settings.avoid_slopes.into();
        oracle_landscape(
            settings.seed,
            settings.step,
            slopes,
            settings.surprises,
            false,
        );
        srand(settings.seed);
        oracle_catch(run, null_mut(), 0, &raw mut call as u64)
    };
    let calls = String::from_utf8(console()).unwrap();
    // Windows also prints different kinds of these.
    let calls = calls.replace("-nan", "nan").replace("nan(ind)", "nan");
    (calls, stopped, call.result, game)
}

fn compare(game: &Game, settings: &Settings, action: Action) -> (String, bool, bool, Game) {
    let c = act(game, settings, action, false);
    let rust = act(game, settings, action, true);
    assert_eq!(c.0, rust.0, "{action:?}");
    assert_eq!((c.1, c.2), (rust.1, rust.2), "{action:?}, after\n{}", c.0);
    assert_eq!(c.3.bits(), rust.3.bits(), "{action:?}, after\n{}", c.0);
    rust
}

fn some_game(rng: &mut Rng) -> Game {
    let mut game = Game {
        fields: [0.0; COUNT * FIELDS],
        globals: [0.0; GLOBALS],
    };
    for number in 0..COUNT {
        let entity = game.entity(number);
        let height = [0.0, 0.0, 0.0, 8.0, 16.0, 18.5, 30.0, 70.0][rng.below(8)];
        for i in 0..3 {
            entity[ORIGIN + i] = (rng.signed() * 150.0) as f32;
            entity[ANGLES + i] = (rng.signed().abs() * 360.0) as f32;
        }
        entity[ORIGIN + 2] = height;
        if rng.below(4) == 0 {
            entity[ORIGIN + 2] += rng.signed() as f32 * 20.0;
        }
        let width = [4.0, 16.0, 16.0, 32.0][rng.below(4)];
        entity[MINS..][..2].fill(-width);
        entity[MAXS..][..2].fill(width);
        entity[MAXS + 2] = 40.0;
        if rng.below(3) == 0 {
            entity[MINS + 2] = -24.0;
            entity[ORIGIN + 2] += 24.0;
        }
        // Flying, swimming, on the ground, partly.
        let flags = [512, 512, 512, 512 | 1024, 1, 2, 2 | 512, 0, 1024][rng.below(9)];
        entity[FLAGS] = flags as f32 + [0.0, 0.0, 0.5][rng.below(3)];
        let other = |rng: &mut Rng| reference([0, 0, 2, 3, 4][rng.below(5)]);
        entity[ENEMY] = other(rng);
        entity[GOAL] = other(rng);
        entity[IDEAL_YAW] = match rng.below(6) {
            0 => (rng.signed() * 800.0) as f32,
            1 => (rng.signed().abs() * 360.0) as f32,
            _ => rng.below(8) as f32 * 45.0,
        };
        entity[YAW_SPEED] = [20.0, 90.0, 180.0, 360.0][rng.below(4)];
    }
    game.globals[CURRENT] = reference(1);
    game.globals[ARGUMENT] = [4.0, 8.0, 12.5, 30.0, -8.0][rng.below(5)];
    game.globals[RETURN] = 77.0;
    game
}

fn some_settings(rng: &mut Rng) -> Settings {
    Settings {
        seed: rng.bits() as u32,
        step: [18.0, 18.0, 8.0, 0.0][rng.below(4)],
        avoid_slopes: rng.below(2) == 0,
        surprises: [0, 0, 8, 2][rng.below(4)],
        arguments: 1,
    }
}

#[test]
fn walking_matches() {
    let _lock = SERVER.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(12);
    let [
        mut supported,
        mut moved,
        mut stopped,
        mut long,
        mut returned,
    ] = [0; 5];
    for _ in 0..60_000 {
        let mut game = some_game(&mut rng);
        let settings = some_settings(&mut rng);
        if rng.below(20) == 0 {
            // The number of an entity that there isn't.
            let field = [ENEMY, GOAL][rng.below(2)];
            game.entity(1)[field] = reference([-1, COUNT as i32, i32::MIN][rng.below(3)]);
        }
        let (.., yes, _) = compare(&game, &settings, Action::Check);
        supported += usize::from(yes);
        let distance = [(); 2].map(|()| rng.signed() as f32 * 30.0);
        let action = Action::Step {
            distance: [
                distance[0],
                distance[1],
                [0.0, 0.0, 5.0, -5.0][rng.below(4)],
            ],
            link: rng.below(2) == 0,
            no_enemy: rng.below(2) == 0,
        };
        let (_, _, yes, _) = compare(&game, &settings, action);
        moved += usize::from(yes);
        let (calls, leaves, _, after) = compare(&game, &settings, Action::ToGoal);
        stopped += usize::from(leaves);
        long += usize::from(calls.matches("turn").count() > 8);
        returned += usize::from(after.globals[RETURN] == 0.0);
    }
    // The comparison is only worth something if these happened.
    let counts = [supported, moved, stopped, long, returned];
    assert!(
        counts.iter().all(|&count| count > 1_000),
        "supported, moved, stopped, long search, didn't stand: {counts:?}"
    );
}

/// Whether C defines what happens: these numbers have to fit into an `int`.
fn defined(game: &mut Game) -> bool {
    let entity = game.entity(1);
    [entity[FLAGS], entity[IDEAL_YAW]]
        .iter()
        .all(|x| x.abs() < 2e9)
}

/// Numbers that don't fit, are infinite, or aren't any.
#[test]
fn strange_numbers_match() {
    let _lock = SERVER.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(13);
    let mut compared = 0;
    let strange = [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        1e30,
        -1e10,
        -0.0,
    ];
    for _ in 0..20_000 {
        let mut game = some_game(&mut rng);
        let settings = some_settings(&mut rng);
        for _ in 0..1 + rng.below(3) {
            let places = [
                ANGLES + 1,
                FLAGS,
                IDEAL_YAW,
                MAXS,
                MINS + 2,
                ORIGIN,
                ORIGIN + 2,
            ];
            let entity = 1 + rng.below(3);
            game.entity(entity)[places[rng.below(places.len())]] = strange[rng.below(6)];
        }
        if rng.below(5) == 0 {
            game.globals[ARGUMENT] = strange[rng.below(6)];
        }
        let defined = defined(&mut game);
        let action = Action::Step {
            distance: [strange[rng.below(6)], 1.0, 0.0],
            link: true,
            no_enemy: false,
        };
        for action in [Action::ToGoal, action] {
            if defined {
                compare(&game, &settings, action);
                compared += 1;
            } else {
                // Only has to come back.
                act(&game, &settings, action, true);
            }
        }
    }
    assert!((15_000..35_000).contains(&compared), "{compared}");
}

#[test]
fn wrong_arguments_stop_the_program() {
    let _lock = SERVER.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(14);
    for arguments in [0, 2, 8] {
        let settings = Settings {
            arguments,
            ..some_settings(&mut rng)
        };
        let (message, stopped, ..) = compare(&some_game(&mut rng), &settings, Action::ToGoal);
        assert!(stopped && message.contains("wrong parameter count"));
    }
}
