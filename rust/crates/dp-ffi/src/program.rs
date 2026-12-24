//! `prvm_prog_t`, a loaded QuakeC program, and its entities (`prvm_edict_t`), for
//! all modules that read them.
//!
//! The fields that no Rust code uses yet are only here for their size. The oracle
//! compares the layout with what the C compiler makes of the headers.

#![allow(missing_docs, reason = "see progsvm.h and progs.h")]

use core::ffi::{c_char, c_int, c_uint, c_ushort, c_void};

use dp_net::entity::{EntityState, FrameBlend};

use crate::engine;

type Vec3 = [f32; 3];

const STACK: usize = 1024;
const LOCALS: usize = 16384;
const OPEN_FILES: usize = 256;
const OPEN_SEARCHES: usize = 128;
const MAX_ENTITIES: usize = 32768;
const MAX_PATH: usize = 128;
/// How many fields, global variables and functions of programs the engine knows.
const FIELDS: usize = 195;
const GLOBALS: usize = 138;
const FUNCTIONS: usize = 47;

/// `memexpandablearray_t`
#[repr(C)]
#[derive(Debug)]
pub struct ExpandableArray {
    pool: *mut c_void,
    sizes: [usize; 4],
    arrays: *mut c_void,
}

/// `mstatement_t`: an instruction and what it works on, which are global variables or places to
/// go to.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Statement {
    pub op: c_uint,
    pub operands: [c_int; 3],
}

/// `mfunction_t`: a function of a program, or one of the engine that it can call.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Function {
    /// Below 0 for a function of the engine.
    pub first_statement: c_int,
    /// The global variables that it uses for itself, starting with its arguments.
    pub first_local: c_int,
    pub locals: c_int,
    /// How much time it took, without the functions that it called.
    pub time: f64,
    /// The time of the engine's functions that it called.
    pub builtin_time: f64,
    /// How many statements it ran.
    pub statements: f64,
    /// How often it called the engine.
    pub builtins: f64,
    /// How often it was called.
    pub calls: f64,
    /// The time of all calls that came from the engine.
    pub engine_time: f64,
    /// The same as above, with the functions that it called.
    pub total_time: f64,
    pub total_statements: f64,
    pub total_builtins: f64,
    /// How many calls of it aren't finished.
    pub recursion: c_int,
    pub name: c_int,
    pub file: c_int,
    pub parameter_count: c_int,
    /// How many numbers each one has.
    pub parameter_sizes: [u8; 8],
}

/// `prvm_eval_t`: a number, a vector, a text and so on.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Value(pub [f32; 3]);

/// `prvm_builtin_t`: a function of the engine.
pub type Builtin = unsafe extern "C" fn(*mut Program);

/// `prvm_stack_t`: a function that waits for another one.
#[repr(C)]
#[derive(Debug)]
pub struct StackFrame {
    /// The one that called the other function.
    pub statement: c_int,
    pub function: *mut Function,
    // What the functions that it called have cost.
    pub time: f64,
    pub statements: f64,
    pub builtins: f64,
}

/// `sizebuf_t`
#[repr(C)]
#[derive(Debug)]
pub struct Buffer {
    flags: [bool; 2],
    pub data: *mut u8,
    pub capacity: c_int,
    pub size: c_int,
    read: c_int,
    bad_read: bool,
}

/// `prvm_prog_t`, up to the function for errors. C code allocates it.
#[repr(C)]
#[derive(Debug)]
pub struct Program {
    times: [f64; 2],
    /// When `prvm_callprofile` was used for the last time.
    pub profile_time: f64,
    pub functions: *mut Function,
    /// How many of them were called, for `prvm_coverage`.
    pub functions_covered: c_int,
    pub strings: *mut c_char,
    pub strings_size: c_int,
    definitions: [*mut c_void; 2],
    pub statements: *mut Statement,
    /// How many numbers the fields of an entity have.
    pub entity_size: c_int,
    /// How many those of all entities have.
    pub entity_area: c_int,
    sizes_in_file: [c_int; 9],
    pub statement_count: c_int,
    definition_counts: [c_int; 2],
    pub function_count: c_int,
    string_count: c_int,
    pub global_count: c_int,
    /// Where each statement is in the source code, or null.
    pub lines: *mut c_int,
    pub columns: *mut c_int,
    /// How often each statement was run, if a setting says so.
    pub statement_counts: *mut f64,
    pub statements_covered: c_int,
    explicit_profile: *mut f64,
    pub explicit_covered: c_int,
    /// How often the program calls `coverage()`.
    pub explicit_count: c_int,
    /// The global variables, with arguments and results of functions at the start.
    pub globals: *mut f32,
    known_string_counts: [c_int; 3],
    known_strings: [*mut c_void; 4],
    /// Lists of texts.
    pub string_buffers: ExpandableArray,
    garbage_collection: [c_int; 5],
    pool: *mut c_void,
    pub builtins: *mut Option<Builtin>,
    pub builtin_count: c_int,
    /// How many arguments the program gave to a function of the engine.
    pub argument_count: c_int,
    /// Whether to print each statement.
    pub trace: c_int,
    /// Where to print a message and go on, or -1.
    pub break_statement: c_int,
    pub break_level: c_int,
    /// A global variable for messages when it changes. Its kind is 0 if there is none.
    pub watched_global: c_int,
    pub watched_global_kind: c_int,
    pub watched_global_value: Value,
    /// The same for a field of an entity.
    pub watched_entity: c_int,
    pub watched_field: c_int,
    pub watched_field_kind: c_int,
    pub watched_field_value: Value,
    /// Where the program is.
    pub function: *mut Function,
    pub statement: c_int,
    /// The functions that wait for others. The last one is only for messages.
    pub stack: [StackFrame; STACK + 1],
    pub depth: c_int,
    /// Global variables of the functions that wait, if others use the same ones.
    pub locals: [c_int; LOCALS],
    pub locals_used: c_int,
    crc: c_ushort,
    files: [[*mut c_void; OPEN_FILES]; 2],
    searches: [[*mut c_void; OPEN_SEARCHES]; 2],
    skeletons: [*mut c_void; MAX_ENTITIES],
    console: *mut c_void,
    /// Texts that are only for the current call from the engine.
    pub temporary_strings: Buffer,
    polygon_model: *mut c_void,
    polygon_is_flat: bool,
    polygon_texture: [c_char; MAX_PATH],
    polygon_numbers: [c_int; 3],
    polygon_vertices: *mut f32,
    /// How many entities are in use or were.
    pub entity_count: c_int,
    /// How many there is space for.
    pub max_entities: c_int,
    entity_limits: [c_int; 2],
    pub entities: *mut Entity,
    /// Those of all entities, one after the other.
    pub entity_fields: *mut f32,
    entity_private: *mut c_void,
    entity_private_size: c_int,
    /// Where each field that the engine knows is in an entity, or -1.
    pub fields: [c_int; FIELDS],
    /// The same for the global variables.
    pub global_places: [c_int; GLOBALS],
    /// The global variables with the functions that the engine knows, or -1.
    pub function_places: [c_int; FUNCTIONS],
    /// Whether it may change the first entity, which is the world.
    pub allows_world_writes: bool,
    /// "server", "client" or "menu".
    pub name: *const c_char,
    pub flag: c_uint,
    extensions: *mut c_void,
    loads_into_world: bool,
    pub loaded: bool,
    tests_leaks: bool,
    translation: *mut c_void,
    /// What the engine is doing, for messages, or null.
    pub state: *const c_char,
    model_cache: *mut c_void,
    self_definition: *mut c_void,
    hooks: [*mut c_void; 8],
    /// Stops the program with a message, and leaves with `longjmp`.
    pub error: unsafe extern "C" fn(*const c_char, ...) -> !,
    /// Runs a function of the game. The text is for the error if there is none.
    pub execute: unsafe extern "C" fn(*mut Self, c_int, *const c_char),
}

/// The place of a field in [`Program::fields`], which is in the order of
/// `prvm_offsets.h`.
#[derive(Clone, Copy, Debug)]
pub enum Field {
    /// The function that sends the entity, for clients with a program of their own.
    SendEntity = 0,
    /// Its box in the world.
    AbsMax = 3,
    AbsMin = 4,
    Angles = 18,
    /// How fast its angles change.
    AngularVelocity = 21,
    /// What kind of entity it is.
    ClassName = 46,
    /// The members of a group don't collide.
    ClipGroup = 50,
    /// Whether it is dead.
    DeadFlag = 68,
    /// Whether the recorded demo of a player isn't needed.
    DiscardableDemo = 70,
    /// Which contents stop it, or 0 for the usual ones.
    HitContents = 74,
    /// The entity that it fights.
    Enemy = 78,
    /// Bits such as whether it stands on the ground.
    Flags = 82,
    /// Which frame of its model it shows.
    Frame = 84,
    /// The entity that it walks to.
    Goal = 97,
    /// The entity that it stands on.
    Ground = 99,
    /// The direction that it turns to.
    IdealYaw = 101,
    Maxs = 120,
    /// A text for the player. In the first entity, the name of the map.
    Message = 121,
    Mins = 122,
    /// The number of its model.
    ModelIndex = 125,
    /// How it moves.
    MoveType = 128,
    /// When the program does something with it again.
    NextThink = 132,
    Origin = 139,
    /// The entity that it belongs to, and doesn't collide with.
    Owner = 140,
    /// How others collide with the entity.
    Solid = 162,
    /// The function for that.
    Think = 173,
    /// Where a player looks.
    ViewAngles = 181,
    Velocity = 182,
    /// Where its eyes are, seen from its origin.
    ViewOffset = 186,
}

/// The place of a global variable in [`Program::global_places`], in the same way.
#[derive(Clone, Copy, Debug)]
pub enum Global {
    /// Whether the level is over.
    Intermission = 27,
    /// How many monsters were killed.
    KilledMonsters = 28,
    /// The entity that the program is working on.
    Current = 104,
    /// The time of the game.
    Time = 111,
    TotalMonsters = 112,
}

/// Where the program stores what a function of the engine returns, and its first argument.
pub const RETURN: usize = 1;
pub const ARGUMENT: usize = 4;

/// `prvm_edict_t`
#[repr(C)]
#[derive(Debug)]
pub struct Entity {
    /// Whether it isn't in use.
    pub free: bool,
    free_time: f64,
    pub private: *mut Private,
    /// The fields that QuakeC sees.
    pub fields: *mut f32,
}

/// `link_t`, a place in a list that goes in a circle. The start of the list is one
/// of these, too. Both pointers are null if it isn't part of any.
#[repr(C)]
#[derive(Debug)]
pub struct Link {
    pub previous: *mut Link,
    pub next: *mut Link,
    /// Which entity it belongs to, or 0 for the start.
    pub entity: c_int,
}

/// `ENTITYGRIDAREAS`: how many cells of the grid an entity can be in.
pub const ENTITY_CELLS: usize = 16;

/// `frameblend_t`: a frame of a model, and how much it counts.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FramePart {
    pub frame: c_int,
    pub weight: f32,
}

/// `edict_engineprivate_t`, up to the skeleton. Menu programs have less.
#[repr(C)]
#[derive(Debug)]
pub struct Private {
    leak_mark: c_int,
    origin: *const c_char,
    moved: bool,
    visible_bounds: [Vec3; 2],
    cluster_count: c_int,
    clusters: [c_int; 16],
    /// Its places in the lists of the grid's cells.
    pub links: [Link; ENTITY_CELLS],
    /// The last search that has seen it.
    pub mark: c_int,
    /// Its box when it was put into the grid.
    pub mins: Vec3,
    pub maxs: Vec3,
    /// What clients of old protocols know about it since they joined.
    pub baseline: EntityState,
    in_air: c_int,
    water_changes: bool,
    water_origin: Vec3,
    moved_from: [Vec3; 2],
    blend: [FrameBlend; 4],
    /// The frames of its model that are mixed (`frameblend_t`).
    pub frames: [FramePart; 8],
    /// Addresses of the model and the bones, if QuakeC controls them.
    pub skeleton: [usize; 2],
}

unsafe extern "C" {
    /// `prvm_prog_list`, the programs of the server, the client and the menu. The first
    /// is the server's.
    static mut prvm_prog_list: Program;
    /// The text that belongs to a string in QuakeC.
    pub(crate) fn PRVM_GetString(program: *mut Program, string: c_int) -> *const c_char;
}

/// The server's program.
#[allow(dead_code, reason = "which ones are used depends on the features")]
pub(crate) fn server_program() -> *mut Program {
    &raw mut prvm_prog_list
}

#[allow(dead_code, reason = "which ones are used depends on the features")]
impl Program {
    /// Where a field of an entity is. If the program doesn't have the field, prints a
    /// message and gives none, but the engine adds all fields it knows.
    ///
    /// # Safety
    ///
    /// `program` must be loaded, and `entity` one of its entities.
    #[inline(always)]
    unsafe fn place(program: *mut Self, entity: *mut Entity, field: Field) -> Option<*mut f32> {
        // SAFETY: the caller guarantees this, and the engine sets the places of all fields.
        unsafe {
            let place = usize::try_from((*program).fields[field as usize]);
            if place.is_err() {
                engine::Con_Printf(c"Invalid fieldoffset at program.rs:%i\n".as_ptr(), line!());
            }
            Some((*entity).fields.add(place.ok()?))
        }
    }

    /// The number in a field of an entity that has a type other than `float`, or 0 if
    /// there is no such field.
    ///
    /// # Safety
    ///
    /// `program` must be loaded, and `entity` one of its entities.
    pub(crate) unsafe fn integer(program: *mut Self, entity: *mut Entity, field: Field) -> c_int {
        // SAFETY: the caller guarantees this.
        unsafe {
            Self::place(program, entity, field).map_or(0, |place| place.cast::<c_int>().read())
        }
    }

    /// Changes such a field.
    ///
    /// # Safety
    ///
    /// As for [`integer`](Self::integer).
    pub(crate) unsafe fn set_integer(
        program: *mut Self,
        entity: *mut Entity,
        field: Field,
        value: c_int,
    ) {
        // SAFETY: the caller guarantees this.
        unsafe {
            if let Some(place) = Self::place(program, entity, field) {
                place.cast::<c_int>().write(value);
            }
        }
    }

    /// The `N` numbers in a field: 1 for `float` and 3 for `vector`.
    ///
    /// # Safety
    ///
    /// As for [`integer`](Self::integer), and the field must have that type.
    pub(crate) unsafe fn floats<const N: usize>(
        program: *mut Self,
        entity: *mut Entity,
        field: Field,
    ) -> [f32; N] {
        // SAFETY: the caller guarantees this.
        unsafe {
            Self::place(program, entity, field)
                .map_or([0.0; N], |place| place.cast::<[f32; N]>().read())
        }
    }

    /// Changes such a field.
    ///
    /// # Safety
    ///
    /// As for [`floats`](Self::floats).
    pub(crate) unsafe fn set_floats<const N: usize>(
        program: *mut Self,
        entity: *mut Entity,
        field: Field,
        value: [f32; N],
    ) {
        // SAFETY: the caller guarantees this.
        unsafe {
            if let Some(place) = Self::place(program, entity, field) {
                place.cast::<[f32; N]>().write(value);
            }
        }
    }

    /// The number in a global variable of the type `float`, or 0 if there is no such
    /// variable. The engine adds all that it knows.
    ///
    /// # Safety
    ///
    /// `program` must be loaded.
    pub(crate) unsafe fn global_float(program: *mut Self, global: Global) -> f32 {
        // SAFETY: the caller guarantees this, and the engine sets the places of all
        // variables.
        unsafe {
            let place = usize::try_from((*program).global_places[global as usize]);
            if place.is_err() {
                engine::Con_Printf(c"Invalid fieldoffset at program.rs:%i\n".as_ptr(), line!());
            }
            place.map_or(0.0, |place| (*program).globals.add(place).read())
        }
    }

    /// The entity with this number. If there is none, this stops the program and leaves
    /// with `longjmp`.
    ///
    /// # Safety
    ///
    /// `program` must be loaded.
    pub(crate) unsafe fn entity(program: *mut Self, number: c_int) -> *mut Entity {
        // SAFETY: the caller guarantees this, and the engine checks the other numbers.
        unsafe {
            let number = if (0..(*program).max_entities).contains(&number) {
                number as c_uint
            } else {
                let file = c"program.rs".as_ptr();
                engine::PRVM_EDICT_NUM_ERROR(
                    program.cast(),
                    number as c_uint,
                    file,
                    line!() as c_int,
                )
            };
            (*program).entities.add(number as usize)
        }
    }

    /// Whether the game sends an entity itself, to clients with a program of their own.
    ///
    /// # Safety
    ///
    /// `program` must be loaded.
    pub(crate) unsafe fn is_shared(program: *mut Self, entity: usize) -> bool {
        // SAFETY: the caller guarantees this, and the number is checked.
        unsafe {
            let space = usize::try_from((*program).max_entities).unwrap_or(0);
            entity < space
                && Self::integer(program, (*program).entities.add(entity), Field::SendEntity) != 0
        }
    }

    /// Prints that an entity was sent, for `developer_networkentities 2`.
    ///
    /// # Safety
    ///
    /// `program` must be loaded and have this entity.
    pub(crate) unsafe fn report_update(program: *mut Self, number: u16, size: c_int, flags: c_int) {
        // SAFETY: the caller guarantees this, and the format fits the arguments.
        unsafe {
            let entity = (*program).entities.add(number.into());
            let class = match Self::integer(program, entity, Field::ClassName) {
                0 => c"(no classname)".as_ptr(),
                class => PRVM_GetString(program, class),
            };
            engine::Con_Printf(
                c"sent entity update of size %u for %d classname %s flags %d\n".as_ptr(),
                size,
                c_int::from(number),
                class,
                flags,
            );
        }
    }
}
