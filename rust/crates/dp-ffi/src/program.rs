//! `prvm_prog_t`, a loaded QuakeC program, and its entities (`prvm_edict_t`), for
//! all modules that read them.
//!
//! The fields that no Rust code uses yet are only here for their size. The oracle
//! compares the layout with what the C compiler makes of the headers.

#![allow(missing_docs, reason = "see progsvm.h and progs.h")]

use core::ffi::{c_char, c_int, c_ushort, c_void};

use dp_net::entity::EntityState;

use crate::engine;

type Vec3 = [f32; 3];

const STACK: usize = 1024;
const LOCALS: usize = 16384;
const OPEN_FILES: usize = 256;
const OPEN_SEARCHES: usize = 128;
const MAX_ENTITIES: usize = 32768;
const MAX_PATH: usize = 128;

/// `memexpandablearray_t`
#[repr(C)]
#[derive(Debug)]
struct ExpandableArray {
    pool: *mut c_void,
    sizes: [usize; 4],
    arrays: *mut c_void,
}

/// `prvm_stack_t`
#[repr(C)]
#[derive(Debug)]
struct StackFrame {
    statement: c_int,
    function: *mut c_void,
    profile: [f64; 3],
}

/// `sizebuf_t`
#[repr(C)]
#[derive(Debug)]
struct Buffer {
    flags: [bool; 2],
    data: *mut u8,
    numbers: [c_int; 3],
    bad_read: bool,
}

/// `prvm_prog_t`, up to the places of the fields that the engine knows. C code
/// allocates it.
#[repr(C)]
#[derive(Debug)]
pub struct Program {
    times: [f64; 3],
    functions: *mut c_void,
    functions_covered: c_int,
    strings: *mut c_char,
    strings_size: c_int,
    definitions: [*mut c_void; 3],
    sizes: [c_int; 17],
    statement_places: [*mut c_int; 2],
    statement_profile: *mut f64,
    statements_covered: c_int,
    explicit_profile: *mut f64,
    explicit_covered: [c_int; 2],
    globals: *mut f32,
    known_string_counts: [c_int; 3],
    known_strings: [*mut c_void; 4],
    string_buffers: ExpandableArray,
    garbage_collection: [c_int; 5],
    pool: *mut c_void,
    builtins: *mut c_void,
    builtin_count: c_int,
    argument_count: c_int,
    debugging: [c_int; 5],
    watched_global: [f32; 3],
    watched: [c_int; 3],
    watched_field: [f32; 3],
    function: *mut c_void,
    statement: c_int,
    stack: [StackFrame; STACK + 1],
    depth: c_int,
    locals: [c_int; LOCALS],
    locals_used: c_int,
    crc: c_ushort,
    files: [[*mut c_void; OPEN_FILES]; 2],
    searches: [[*mut c_void; OPEN_SEARCHES]; 2],
    skeletons: [*mut c_void; MAX_ENTITIES],
    console: *mut c_void,
    temporary_strings: Buffer,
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
    entity_fields: *mut f32,
    entity_private: *mut c_void,
    entity_private_size: c_int,
    /// Where each field that the engine knows is in an entity, or -1.
    pub fields: [c_int; Field::COUNT],
}

/// The place of a field in [`Program::fields`], which is in the order of
/// `prvm_offsets.h`.
#[derive(Clone, Copy, Debug)]
pub enum Field {
    /// The function that sends the entity, for clients with a program of their own.
    SendEntity = 0,
    /// What kind of entity it is.
    ClassName = 46,
    /// How others collide with the entity.
    Solid = 162,
}

impl Field {
    /// Up to the last one that is used here.
    const COUNT: usize = Self::Solid as usize + 1;
}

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

/// `edict_engineprivate_t`, up to what the grid needs. Menu programs have less.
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
}

unsafe extern "C" {
    /// `prvm_prog_list`, the programs of the server, the client and the menu. The first
    /// is the server's.
    static mut prvm_prog_list: Program;
    /// The text that belongs to a string in QuakeC.
    fn PRVM_GetString(program: *mut Program, string: c_int) -> *const c_char;
}

/// The server's program.
#[allow(dead_code, reason = "which ones are used depends on the features")]
pub(crate) fn server_program() -> *mut Program {
    &raw mut prvm_prog_list
}

#[allow(dead_code, reason = "which ones are used depends on the features")]
impl Program {
    /// The number in a field of an entity that has a type other than `float`. If the
    /// program doesn't have the field, prints a message and gives 0, but the engine adds
    /// all fields it knows.
    ///
    /// # Safety
    ///
    /// `program` must be loaded, and `entity` one of its entities.
    pub(crate) unsafe fn integer(program: *mut Self, entity: *mut Entity, field: Field) -> c_int {
        // SAFETY: the caller guarantees this, and the engine sets the places of all fields.
        unsafe {
            let place = (*program).fields[field as usize];
            if place < 0 {
                engine::Con_Printf(c"Invalid fieldoffset at program.rs:%i\n".as_ptr(), line!());
                return 0;
            }
            (*entity).fields.cast::<c_int>().add(place as usize).read()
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
