//! Replaces `world.c`; declared in `world.h`.
//!
//! Which entities are near each other. Each one is in the lists of the grid's cells
//! that it touches. The lists go through memory that C code owns: their starts are in
//! `world_t`, everything else in the entities. That is why this file works with raw
//! pointers.
//!
//! The physics engine ODE isn't supported. With it, the makefile uses the C file.

use core::ffi::{c_char, c_int, c_void};
use core::ptr;

use dp_collision::grid::{Cells, Grid, SIDE};
use dp_math::vector::Vec3;

use crate::engine;
use crate::program::{ENTITY_CELLS, Entity, Field, Link, Program};

/// `world_t`, up to the state of the physics engine.
#[repr(C)]
#[derive(Debug)]
pub struct World {
    /// The name of the map.
    pub name: [c_char; 128],
    /// The size of the map.
    pub mins: Vec3,
    /// The size of the map.
    pub maxs: Vec3,
    /// Whose entities these are.
    pub program: *mut Program,
    /// How many searches there were.
    pub searches: c_int,
    /// Always 0 (bug 22 in `KNOWN_BUGS.md`).
    pub searched_cells: c_int,
    /// How many entries were looked at.
    pub searched_entities: c_int,
    /// The starts of the cells' lists.
    pub cells: [Link; SIDE * SIDE],
    /// The start of the list of entities that don't fit into the grid.
    pub outside: Link,
    /// Where the cells are.
    pub grid: Grid,
    /// The number of the last search.
    pub mark: c_int,
}

/// `solid` of entities that nothing collides with.
const SOLID_NOT: f32 = 0.0;

impl Link {
    /// Makes this the start of an empty list.
    ///
    /// # Safety
    ///
    /// `link` must be writable.
    unsafe fn clear(link: *mut Self) {
        // SAFETY: the caller guarantees this.
        unsafe {
            *link = Self {
                previous: link,
                next: link,
                entity: 0,
            };
        }
    }

    /// Adds this to the end of a list.
    ///
    /// # Safety
    ///
    /// `link` must be writable and not in a list, and `start` the start of one, or have
    /// null pointers.
    unsafe fn append(link: *mut Self, start: *mut Self, entity: c_int) {
        // SAFETY: the caller guarantees this, and all links in a list are writable.
        unsafe {
            if (*start).previous.is_null() {
                Self::clear(start);
            }
            let last = (*start).previous;
            *link = Self {
                previous: last,
                next: start,
                entity,
            };
            (*start).previous = link;
            (*last).next = link;
        }
    }

    /// Takes this out of its list, if it is in one.
    ///
    /// # Safety
    ///
    /// `link` must be part of a complete list or have null pointers.
    unsafe fn remove(link: *mut Self) {
        // SAFETY: the caller guarantees this.
        unsafe {
            let Self { previous, next, .. } = *link;
            if !previous.is_null() {
                (*next).previous = previous;
                (*previous).next = next;
                (*link).previous = ptr::null_mut();
                (*link).next = ptr::null_mut();
            }
        }
    }

    /// The first entity in a list, if there is any. A start that was never cleared
    /// counts as an empty list.
    ///
    /// # Safety
    ///
    /// `start` must be the start of a list, or have null pointers.
    unsafe fn first(start: *const Self) -> Option<c_int> {
        // SAFETY: the caller guarantees this.
        unsafe {
            let first = (*start).next;
            (!first.is_null() && !ptr::eq(first, start)).then(|| (*first).entity)
        }
    }
}

/// An entity by its number. A wrong number ends the program.
///
/// # Safety
///
/// `program` must be loaded. This may leave with `longjmp`.
unsafe fn entity(program: *mut Program, number: c_int) -> *mut Entity {
    // SAFETY: the caller guarantees this, and the number is checked.
    unsafe {
        let mut number = number as u32;
        if number >= (*program).max_entities as u32 {
            let line = line!() as c_int;
            number =
                engine::PRVM_EDICT_NUM_ERROR(program.cast(), number, c"world.rs".as_ptr(), line);
        }
        (*program).entities.add(number as usize)
    }
}

/// Prepares what the world needs.
///
/// # Safety
///
/// Only the main thread may call this, once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn World_Init() {
    // SAFETY: the caller guarantees this.
    unsafe { engine::Collision_Init() };
}

/// Does nothing: only the physics engine needs it.
#[unsafe(no_mangle)]
pub extern "C" fn World_Shutdown() {}

/// Does nothing: only the physics engine needs it.
#[unsafe(no_mangle)]
pub extern "C" fn World_Start(_world: *mut World) {}

/// Does nothing: only the physics engine needs it.
#[unsafe(no_mangle)]
pub extern "C" fn World_End(_world: *mut World) {}

/// Prints how much work the searches were, and starts counting again.
///
/// # Safety
///
/// `world` must be writable and `worldname` a string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn World_PrintAreaStats(world: *mut World, worldname: *const c_char) {
    // SAFETY: the caller guarantees both, and the format fits the arguments.
    unsafe {
        let world = &mut *world;
        let calls = f64::from(world.searches);
        engine::Con_Printf(
            c"%s areagrid check stats: %d calls %d nodes (%f per call) %d entities (%f per call)\n"
                .as_ptr(),
            worldname,
            world.searches,
            world.searched_cells,
            f64::from(world.searched_cells) / calls,
            world.searched_entities,
            f64::from(world.searched_entities) / calls,
        );
        world.searches = 0;
        world.searched_cells = 0;
        world.searched_entities = 0;
    }
}

/// Starts with an empty grid for a map.
///
/// # Safety
///
/// `world` must be writable, `filename` a string, and `mins` and `maxs` readable. No
/// entity may be in the grid, unless its memory is cleared before it is used again.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn World_SetSize(
    world: *mut World,
    filename: *const c_char,
    mins: *const Vec3,
    maxs: *const Vec3,
    prog: *mut Program,
) {
    // SAFETY: the caller guarantees this. The size of the name is right.
    unsafe {
        let name = &raw mut (*world).name;
        engine::dp__strlcpy(
            name.cast(),
            filename,
            size_of_val(&*name),
            c"World_SetSize".as_ptr(),
            line!(),
        );
        (*world).mins = *mins;
        (*world).maxs = *maxs;
        (*world).program = prog;
        // Entities that were never seen have the mark 0.
        (*world).mark = (*world).mark.max(1);
        let smallest = engine::sv_areagrid_mingridsize.value;
        let grid = Grid::new((*world).mins, (*world).maxs, smallest);
        (*world).grid = grid;

        Link::clear(&raw mut (*world).outside);
        let cells = (&raw mut (*world).cells).cast::<Link>();
        for i in 0..SIDE * SIDE {
            Link::clear(cells.add(i));
        }

        if engine::developer_extra.integer != 0 {
            let [mins, maxs, size] = [grid.mins, grid.maxs, grid.size].map(|v| v.map(f64::from));
            let cell = grid.scale.map(|scale| f64::from(1.0 / scale));
            engine::Con_DPrintf(
                c"areagrid settings: divisions %ix%ix1 : box %f %f %f : %f %f %f size %f %f %f grid %f %f %f (mingrid %f)\n"
                    .as_ptr(),
                SIDE as c_int,
                SIDE as c_int,
                mins[0],
                mins[1],
                mins[2],
                maxs[0],
                maxs[1],
                maxs[2],
                size[0],
                size[1],
                size[2],
                cell[0],
                cell[1],
                cell[2],
                f64::from(smallest),
            );
        }
    }
}

/// Takes all entities out of the grid. Needed before their memory moves.
///
/// # Safety
///
/// `world` must be complete, and its program loaded if there are any entities in it.
/// This may leave with `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn World_UnlinkAll(world: *mut World) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let program = (*world).program;
        let cells = (&raw mut (*world).cells).cast::<Link>();
        let outside = &raw mut (*world).outside;
        for start in core::iter::once(outside).chain((0..SIDE * SIDE).map(|i| cells.add(i))) {
            while let Some(number) = Link::first(start) {
                World_UnlinkEdict(entity(program, number));
            }
        }
    }
}

/// Takes an entity out of the grid, if it is in there.
///
/// # Safety
///
/// `ent` must be an entity of the server's or the client's program.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn World_UnlinkEdict(ent: *mut Entity) {
    // SAFETY: the caller guarantees this. `links` has this many.
    unsafe {
        let links = (&raw mut (*(*ent).private).links).cast::<Link>();
        for i in 0..ENTITY_CELLS {
            Link::remove(links.add(i));
        }
    }
}

/// Finds the entities whose boxes touch a box. Writes up to `maxlist` of them, and
/// returns how many there are.
///
/// # Safety
///
/// `world` must be complete, `requestmins` and `requestmaxs` readable, and `list`
/// writable for `maxlist` entities. This may leave with `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn World_EntitiesInBox(
    world: *mut World,
    requestmins: *const Vec3,
    requestmaxs: *const Vec3,
    maxlist: c_int,
    list: *mut *mut Entity,
) -> c_int {
    // SAFETY: the caller guarantees this, and `search` only gives cells that exist.
    unsafe {
        let program = (*world).program;
        // On a level change, this can be called before there are any entities.
        if program.is_null() || (*program).entity_count < 1 {
            return 0;
        }
        let (mins, maxs) = (*requestmins, *requestmaxs);
        (*world).searches = (*world).searches.wrapping_add(1);
        let mark = (*world).mark.wrapping_add(1);
        (*world).mark = mark;

        let entities = (*program).entities;
        let count = (*program).max_entities as u32;
        let mut found = 0;
        // Looks at an entry of a list. Returns whether it is an entity that wasn't seen
        // before.
        let mut look = |link: *const Link| {
            let number = (*link).entity;
            let entity = if (number as u32) < count {
                entities.add(number as usize)
            } else {
                entity(program, number)
            };
            let private = (*entity).private;
            if (*private).mark == mark {
                return false;
            }
            (*private).mark = mark;
            if !(*entity).free && touch(&mins, &maxs, &(*private).mins, &(*private).maxs) {
                if found < maxlist {
                    *list.add(found as usize) = entity;
                }
                found += 1;
            }
            true
        };

        let mut checked: c_int = 0;
        let outside = &raw const (*world).outside;
        let mut link: *const Link = (*outside).next;
        while !link.is_null() && !ptr::eq(link, outside) {
            checked += c_int::from(look(link));
            link = (*link).next;
        }
        let cells = (&raw const (*world).cells).cast::<Link>();
        let Cells { columns, rows } = (*world).grid.search(&mins, &maxs);
        for row in rows {
            // Faster than one loop over all of them.
            let row = cells.add(row as usize * SIDE);
            for column in columns.clone() {
                let start = row.add(column as usize);
                let mut link: *const Link = (*start).next;
                while !link.is_null() && !ptr::eq(link, start) {
                    look(link);
                    // Counted each time, unlike those outside.
                    checked += 1;
                    link = (*link).next;
                }
            }
        }
        (*world).searched_entities = (*world).searched_entities.wrapping_add(checked);
        found
    }
}

/// Whether two boxes touch.
fn touch(mins: &Vec3, maxs: &Vec3, other_mins: &Vec3, other_maxs: &Vec3) -> bool {
    (0..3).all(|i| mins[i] <= other_maxs[i] && maxs[i] >= other_mins[i])
}

/// Puts an entity into the grid, or moves it there. Leaves out the world itself, free
/// entities and, unless `link_solid_not` is set, those that nothing collides with.
///
/// # Safety
///
/// `world` must be complete and its program loaded, `ent` one of that program's
/// entities, and `mins` and `maxs` readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn World_LinkEdict(
    world: *mut World,
    ent: *mut Entity,
    mins: *const Vec3,
    maxs: *const Vec3,
    link_solid_not: bool,
) {
    // SAFETY: the caller guarantees this. `place` only gives cells that exist, at most one for each link.
    unsafe {
        let program = (*world).program;
        let private = (*ent).private;
        let links = (&raw mut (*private).links).cast::<Link>();
        if !(*links).previous.is_null() {
            World_UnlinkEdict(ent);
        }

        if !link_solid_not {
            // Programs without this field are possible, but not useful.
            let solid = (*program).fields[Field::Solid as usize];
            if solid < 0 {
                engine::Con_Printf(c"Invalid fieldoffset at world.rs:%i\n".as_ptr(), line!());
                return;
            }
            if *(*ent).fields.add(solid as usize) == SOLID_NOT {
                return;
            }
        }
        let entities = (*program).entities;
        if ptr::eq(ent, entities) || (*ent).free {
            return;
        }

        (*private).mins = *mins;
        (*private).maxs = *maxs;

        let distance = (ent as isize).wrapping_sub(entities as isize);
        let number = (distance / size_of::<Entity>() as isize) as c_int;
        if number <= 0
            || number >= (*program).max_entities
            || !ptr::eq(entities.add(number as usize), ent)
        {
            engine::Con_Printf(
                c"World_LinkEdict_AreaGrid: invalid edict %p (edicts is %p, edict compared to prog->edicts is %i)\n"
                    .as_ptr(),
                ent.cast::<c_void>(),
                entities.cast::<c_void>(),
                number,
            );
            return;
        }

        let grid = &raw const (*world).grid;
        match (*grid).place(&(*private).mins, &(*private).maxs, ENTITY_CELLS as i64) {
            None => Link::append(links, &raw mut (*world).outside, number),
            Some(places) => {
                let cells = (&raw mut (*world).cells).cast::<Link>();
                for (i, cell) in places.iter().enumerate() {
                    Link::append(links.add(i), cells.add(cell), number);
                }
            }
        }
    }
}
