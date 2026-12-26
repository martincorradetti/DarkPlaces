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
pub(crate) const OPEN_FILES: usize = 256;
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

/// `mdef_t`: a variable of a program, or a field of its entities.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Definition {
    /// What it contains (`etype_t`), and whether saved games have it.
    pub kind: u32,
    pub place: u32,
    pub name: c_int,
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
    /// When it was loaded.
    pub load_time: f64,
    /// When the program had finished its preparations.
    pub ready_time: f64,
    /// When `prvm_callprofile` was used for the last time.
    pub profile_time: f64,
    pub functions: *mut Function,
    /// How many of them were called, for `prvm_coverage`.
    pub functions_covered: c_int,
    pub strings: *mut c_char,
    pub strings_size: c_int,
    /// The fields of its entities, and its global variables.
    pub field_definitions: *mut Definition,
    pub global_definitions: *mut Definition,
    pub statements: *mut Statement,
    /// How many numbers the fields of an entity have.
    pub entity_size: c_int,
    /// How many those of all entities have.
    pub entity_area: c_int,
    /// Version and checksum of the file, and what it has: statements, names of global variables
    /// and of fields, functions, texts, global variables, and numbers of an entity.
    pub(crate) sizes_in_file: [c_int; 9],
    pub statement_count: c_int,
    pub global_definition_count: c_int,
    pub field_definition_count: c_int,
    pub function_count: c_int,
    pub(crate) string_count: c_int,
    pub global_count: c_int,
    /// Where each statement is in the source code, or null.
    pub lines: *mut c_int,
    pub columns: *mut c_int,
    /// How often each statement was run, if a setting says so.
    pub statement_counts: *mut f64,
    pub statements_covered: c_int,
    pub(crate) explicit_profile: *mut f64,
    pub explicit_covered: c_int,
    /// How often the program calls `coverage()`.
    pub explicit_count: c_int,
    /// The global variables, with arguments and results of functions at the start.
    pub globals: *mut f32,
    /// How many texts of the engine and texts that the program asked for there is space
    /// for.
    pub known_capacity: c_int,
    /// How many of these places were ever used.
    pub known_count: c_int,
    /// No place before this one is free.
    pub first_free: c_int,
    /// The texts, or null for free places.
    pub known_strings: *mut *const c_char,
    /// What each text is: 1 for one of the engine, 2 and 4 for the search for unused ones.
    pub known_flags: *mut u8,
    /// Where the program asked for each, if it tests for leaks.
    pub known_origins: *mut *const c_char,
    string_hash: *mut c_void,
    /// Lists of texts.
    pub string_buffers: ExpandableArray,
    /// `prvm_prog_garbagecollection_state_t`: how far the search for unused texts is.
    pub(crate) garbage_collection: [c_int; 5],
    /// The memory pool for everything that belongs to it.
    pub pool: *mut c_void,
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
    /// The checksum of the file.
    pub(crate) crc: c_ushort,
    /// Open files and searches for files, each with where the program has opened them.
    pub(crate) files: [[*mut c_void; OPEN_FILES]; 2],
    pub(crate) searches: [[*mut c_void; OPEN_SEARCHES]; 2],
    skeletons: [*mut c_void; MAX_ENTITIES],
    pub(crate) console: *mut c_void,
    /// Texts that are only for the current call from the engine.
    pub temporary_strings: Buffer,
    polygon_model: *mut c_void,
    /// Whether polygons are for the screen, if the program doesn't say so.
    pub polygon_is_flat: bool,
    polygon_texture: [c_char; MAX_PATH],
    polygon_numbers: [c_int; 3],
    polygon_vertices: *mut f32,
    /// How many entities are in use or were.
    pub entity_count: c_int,
    /// How many there is space for.
    pub max_entities: c_int,
    /// How many there can be.
    pub entity_limit: c_int,
    /// How many are always in use, besides the first.
    pub reserved_entities: c_int,
    pub entities: *mut Entity,
    /// Those of all entities, one after the other.
    pub entity_fields: *mut f32,
    pub(crate) entity_private: *mut c_void,
    /// The size of what the engine knows about an entity.
    pub entity_private_size: c_int,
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
    /// The names of what it can use, and a null pointer after them.
    pub extensions: *const *const c_char,
    /// Whether the next entity of a map is the first one, which is the world.
    pub loads_into_world: bool,
    pub loaded: bool,
    /// Whether it remembers where memory was asked for.
    pub tests_leaks: bool,
    translation: *mut c_void,
    /// What the engine is doing, for messages, or null.
    pub state: *const c_char,
    model_cache: *mut c_void,
    self_definition: *mut c_void,
    /// Called before and after the entities get a new place, because there are more.
    pub before_growth: Option<unsafe extern "C" fn(*mut Self)>,
    pub after_growth: Option<unsafe extern "C" fn(*mut Self)>,
    /// Called for a new entity, and one that isn't used anymore.
    pub prepare_entity: Option<unsafe extern "C" fn(*mut Self, *mut Entity)>,
    pub free_entity: Option<unsafe extern "C" fn(*mut Self, *mut Entity)>,
    /// Prints how many there are.
    pub count_entities: Option<unsafe extern "C" fn(*mut Self)>,
    /// Whether to load an entity of a map.
    pub wants_entity: Option<unsafe extern "C" fn(*mut Self, *mut Entity) -> bool>,
    /// Called when the program is loaded, and when it isn't used anymore.
    pub start: Option<unsafe extern "C" fn(*mut Self)>,
    pub stop: Option<unsafe extern "C" fn(*mut Self)>,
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
    /// How opaque it is.
    Alpha = 6,
    Angles = 18,
    /// How fast its angles change.
    AngularVelocity = 21,
    /// The function that says what a camera sees.
    CameraTransform = 44,
    /// What kind of entity it is.
    ClassName = 46,
    /// The members of a group don't collide.
    ClipGroup = 50,
    /// The colors of its shirt and pants, or the number of the player who has them.
    ColorMap = 52,
    /// Multiplied with the color of its model.
    ColorMod = 53,
    /// Whether it is dead.
    DeadFlag = 68,
    /// Whether the recorded demo of a player isn't needed.
    DiscardableDemo = 70,
    /// Which contents stop it, or 0 for the usual ones.
    HitContents = 74,
    /// `EF_` bits: how it looks.
    Effects = 77,
    /// The entity that it fights.
    Enemy = 78,
    /// Its number on the server.
    EntNum = 79,
    /// Bits such as whether it stands on the ground.
    Flags = 82,
    /// Which frame of its model it shows.
    Frame = 84,
    /// Multiplied with the color of what glows.
    GlowMod = 96,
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
    /// The name of its model.
    Model = 123,
    /// The number of its model.
    ModelIndex = 125,
    /// How it moves.
    MoveType = 128,
    /// When the program does something with it again.
    NextThink = 132,
    Origin = 139,
    /// The entity that it belongs to, and doesn't collide with.
    Owner = 140,
    /// The function that is called before it is drawn.
    PreDraw = 150,
    /// `RF_` bits: more about how it looks.
    RenderFlags = 154,
    Scale = 155,
    /// Since when it has its model.
    ShaderTime = 158,
    Skin = 161,
    /// How others collide with the entity.
    Solid = 162,
    /// Whether it can be hurt.
    TakeDamage = 168,
    /// The name of what it activates, and its own name for others.
    Target = 169,
    TargetName = 170,
    /// The function for that.
    Think = 173,
    /// Four numbers for the formulas in its shaders.
    WaveParameter0 = 177,
    WaveParameter1 = 178,
    WaveParameter2 = 179,
    WaveParameter3 = 180,
    /// Where a player looks.
    ViewAngles = 181,
    Velocity = 182,
    /// How it is lit, if the program chooses it.
    AmbientLight = 183,
    DiffuseLight = 184,
    LightDirection = 185,
    /// Where its eyes are, seen from its origin.
    ViewOffset = 186,
}

/// The place of a global variable in [`Program::global_places`], in the same way.
#[derive(Clone, Copy, Debug)]
pub enum Global {
    /// The number of the player's next movement.
    ClientCommandFrame = 1,
    /// The time of the computer.
    ClientTime = 2,
    /// Whether players play together.
    Coop = 3,
    /// Whether they play against each other.
    Deathmatch = 4,
    DamageOrigin = 5,
    /// How much of the damage the armor took.
    DamageSaved = 6,
    DamageTaken = 7,
    FrameTime = 12,
    InputAngles = 22,
    InputButtons = 23,
    InputMovement = 24,
    /// Whether the level is over, for the client.
    ClientIntermission = 26,
    /// Whether the level is over.
    Intermission = 27,
    /// How many monsters were killed.
    KilledMonsters = 28,
    /// The name of the map.
    MapName = 29,
    MaxClients = 30,
    /// The number of the entity from whose eyes the player sees.
    LocalEntity = 92,
    /// The number of the player, starting with 0.
    LocalPlayer = 93,
    MoveInWater = 94,
    MoveOnGround = 97,
    /// Where the player is.
    MoveOrigin = 100,
    MoveVelocity = 101,
    /// Whether functions that make entities of a map need a prefix in their name.
    RequireSpawnPrefix = 102,
    ShowScores = 103,
    /// The entity that the program is working on.
    Current = 104,
    /// The number of the last movement that the server knows about.
    ServerCommandFrame = 105,
    /// The time between the last two messages of the server.
    ServerDeltaTime = 106,
    ServerPreviousTime = 108,
    ServerTime = 109,
    /// The time of the game.
    Time = 111,
    TotalMonsters = 112,
    TraceEnd = 119,
    /// The number of the server's entity that a trace has hit.
    TraceNetworkEntity = 124,
    /// How much further away an entity is for the order of transparent things.
    TransparentOffset = 128,
    Forward = 129,
    Right = 130,
    Up = 131,
    ViewAngles = 132,
    ViewPunchAngle = 133,
    ViewPunchVector = 134,
}

/// The place of a function in [`Program::function_places`], in the same way.
#[derive(Clone, Copy, Debug)]
pub enum Known {
    ConsoleCommand = 0,
    EntityRemove = 1,
    EntitySpawn = 2,
    EntityUpdate = 3,
    EventSound = 5,
    Init = 6,
    InputEvent = 7,
    ParseCenterPrint = 8,
    ParsePrint = 9,
    ParseCommand = 10,
    ParseTempEntity = 11,
    Shutdown = 12,
    UpdateView = 13,
    DrawHud = 14,
    DrawScores = 15,
    /// A command of the console for the program.
    GameCommand = 21,
    /// Called for an entity of a map if there is no function to make it.
    NoSpawnFunction = 27,
    /// Called after and before each entity of a map is made.
    PostSpawnFunction = 28,
    PreSpawnFunction = 29,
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
    /// When it was freed or made.
    pub free_time: f64,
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
    pub(crate) leak_mark: c_int,
    /// Where the program made it, if it tests for leaks, or null.
    pub origin: *const c_char,
    /// Whether it moved before.
    pub moved: bool,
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
    /// The animations of its model that are mixed.
    pub animations: [FrameBlend; 4],
    /// The frames of its model that are mixed (`frameblend_t`).
    pub frames: [FramePart; 8],
    /// Addresses of the model and the bones, if QuakeC controls them.
    pub skeleton: [usize; 2],
}

unsafe extern "C" {
    /// `prvm_prog_list`, the programs of the server, the client and the menu. The first
    /// is the server's.
    static mut prvm_prog_list: [Program; 3];
    /// The text that belongs to a string in QuakeC.
    pub(crate) fn PRVM_GetString(program: *mut Program, string: c_int) -> *const c_char;
}

/// The server's program.
#[allow(dead_code, reason = "which ones are used depends on the features")]
pub(crate) fn server_program() -> *mut Program {
    (&raw mut prvm_prog_list).cast()
}

/// The client's program.
#[allow(dead_code, reason = "which ones are used depends on the features")]
pub(crate) fn client_program() -> *mut Program {
    server_program().wrapping_add(1)
}

/// The place of `size` numbers that one of the lists in [`Program`] names, if it is one of `count`.
/// Otherwise prints a message and gives none.
#[allow(dead_code, reason = "which ones are used depends on the features")]
#[inline(always)]
pub(crate) fn known_place(place: c_int, size: usize, count: c_int) -> Option<usize> {
    // A negative one becomes one that is too large.
    let place = place as c_uint;
    if u64::from(place) + size as u64 <= count.max(0) as u64 {
        return Some(place as usize);
    }
    // SAFETY: the format fits the value.
    unsafe { engine::Con_Printf(c"Invalid fieldoffset at program.rs:%i\n".as_ptr(), line!()) };
    None
}

impl Program {
    /// Where the `N` numbers of a field of an entity are. If the program doesn't have the field,
    /// prints a message and gives none, but the engine adds all fields it knows.
    ///
    /// # Safety
    ///
    /// `program` must be loaded, and `entity` one of its entities.
    #[inline(always)]
    unsafe fn place<const N: usize>(
        program: *mut Self,
        entity: *mut Entity,
        field: Field,
    ) -> Option<*mut [f32; N]> {
        // SAFETY: the caller guarantees this, and each entity has `entity_size` numbers.
        unsafe {
            let place = known_place((*program).fields[field as usize], N, (*program).entity_size)?;
            Some((*entity).fields.add(place).cast())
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
            Self::place::<1>(program, entity, field).map_or(0, |place| place.cast::<c_int>().read())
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
            if let Some(place) = Self::place::<1>(program, entity, field) {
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
        unsafe { Self::place(program, entity, field).map_or([0.0; N], |place| place.read()) }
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
                place.write(value);
            }
        }
    }

    /// Where the `N` numbers of a global variable are, in the same way as [`place`](Self::place).
    ///
    /// # Safety
    ///
    /// `program` must be loaded.
    #[inline(always)]
    unsafe fn global_place<const N: usize>(
        program: *mut Self,
        global: Global,
    ) -> Option<*mut [f32; N]> {
        // SAFETY: the caller guarantees this, and there are `global_count` variables.
        unsafe {
            let place = (*program).global_places[global as usize];
            let place = known_place(place, N, (*program).global_count)?;
            Some((*program).globals.add(place).cast())
        }
    }

    /// The number in a global variable of the type `float`, or 0 if there is no such
    /// variable. The engine adds all that it knows.
    ///
    /// # Safety
    ///
    /// `program` must be loaded.
    pub(crate) unsafe fn global_float(program: *mut Self, global: Global) -> f32 {
        // SAFETY: the caller guarantees this.
        let [value] = unsafe { Self::global_floats(program, global) };
        value
    }

    /// The `N` numbers in a global variable: 1 for `float` and 3 for `vector`.
    ///
    /// # Safety
    ///
    /// `program` must be loaded, and the variable must have that type.
    #[inline(always)]
    pub(crate) unsafe fn global_floats<const N: usize>(
        program: *mut Self,
        global: Global,
    ) -> [f32; N] {
        // SAFETY: the caller guarantees this.
        unsafe { Self::global_place(program, global).map_or([0.0; N], |place| place.read()) }
    }

    /// Changes such a variable.
    ///
    /// # Safety
    ///
    /// As for [`global_floats`](Self::global_floats).
    #[inline(always)]
    pub(crate) unsafe fn set_global<const N: usize>(
        program: *mut Self,
        global: Global,
        value: [f32; N],
    ) {
        // SAFETY: the caller guarantees this.
        unsafe {
            if let Some(place) = Self::global_place(program, global) {
                place.write(value);
            }
        }
    }

    /// The number in a global variable that has a type other than `float`, or 0.
    ///
    /// # Safety
    ///
    /// `program` must be loaded.
    #[inline(always)]
    pub(crate) unsafe fn global_integer(program: *mut Self, global: Global) -> c_int {
        // SAFETY: the caller guarantees this.
        unsafe {
            Self::global_place::<1>(program, global).map_or(0, |place| place.cast::<c_int>().read())
        }
    }

    /// Changes such a variable.
    ///
    /// # Safety
    ///
    /// `program` must be loaded.
    #[inline(always)]
    pub(crate) unsafe fn set_global_integer(program: *mut Self, global: Global, value: c_int) {
        // SAFETY: the caller guarantees this.
        unsafe {
            if let Some(place) = Self::global_place::<1>(program, global) {
                place.cast::<c_int>().write(value);
            }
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
