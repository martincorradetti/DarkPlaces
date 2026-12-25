//! Finds texts and entities that a program doesn't use anymore. Texts are freed after a while,
//! and `prvm_leaktest` prints what is left when a program ends.

use core::ffi::{CStr, c_char, c_int, c_void};
use core::ptr;

use dp_physics::whole;
use dp_script::program::{Definition, kind};

use super::Bridge_Loader;
use super::settings::{
    prvm_garbagecollection_enable, prvm_garbagecollection_notify,
    prvm_garbagecollection_scan_limit, prvm_garbagecollection_strings,
    prvm_leaktest_follow_targetname, prvm_leaktest_ignore_classnames,
};
use crate::engine;
use crate::program::{
    Entity, ExpandableArray, Field, PRVM_GetString, Program, client_program, server_program,
};
use crate::prvm_edict::entities::PRVM_ED_Print;
use crate::prvm_edict::strings::KNOWN;
use crate::raw;

/// `KNOWNSTRINGFLAG_ENGINE`: the text belongs to the engine.
const ENGINE: u8 = 1;
/// `KNOWNSTRINGFLAG_GCMARK`: it was used since the last search.
const USED: u8 = 2;
/// `KNOWNSTRINGFLAG_GCPRUNE`: the last search didn't find a use.
const UNUSED: u8 = 4;

/// `prvm_stringbuffer_t`: a list of texts that belongs to a game.
#[repr(C)]
pub(super) struct TextList {
    counts: [c_int; 2],
    texts: *mut *mut c_char,
    /// Where the program has made it, or null.
    origin: *const c_char,
    flags: u8,
}

unsafe extern "C" {
    fn strstr(text: *const c_char, part: *const c_char) -> *const c_char;
    fn Mem_ExpandableArray_IndexRange(array: *const ExpandableArray) -> usize;
    fn Mem_ExpandableArray_RecordAtIndex(
        array: *const ExpandableArray,
        index: usize,
    ) -> *mut c_void;
}

/// Where the variables of a type are, among global variables or fields.
///
/// # Safety
///
/// `definitions` must be null or have `count` definitions that stay the same meanwhile.
unsafe fn places<'a>(
    definitions: *mut c_void,
    count: c_int,
    kind: u32,
) -> impl Iterator<Item = &'a Definition> + 'a {
    let count = usize::try_from(count).unwrap_or(0);
    // SAFETY: the caller guarantees this.
    let definitions = unsafe { raw::slice(definitions.cast::<Definition>(), count) };
    definitions.iter().filter(move |x| x.plain_kind() == kind)
}

/// The global variables of a type.
///
/// # Safety
///
/// `program` must be loaded.
unsafe fn globals<'a>(program: *mut Program, kind: u32) -> impl Iterator<Item = &'a Definition> {
    // SAFETY: the caller guarantees this.
    unsafe {
        places(
            (*program).global_definitions.cast(),
            (*program).global_definition_count,
            kind,
        )
    }
}

/// The fields of a type.
///
/// # Safety
///
/// `program` must be loaded.
unsafe fn fields<'a>(program: *mut Program, kind: u32) -> impl Iterator<Item = &'a Definition> {
    // SAFETY: the caller guarantees this.
    unsafe {
        places(
            (*program).field_definitions.cast(),
            (*program).field_definition_count,
            kind,
        )
    }
}

/// Whether a global variable or an entity has this text.
///
/// # Safety
///
/// `program` must be loaded.
unsafe fn has_text(program: *mut Program, text: c_int) -> bool {
    // SAFETY: the caller guarantees this. The loader has checked the places.
    unsafe {
        let is_at = |start: *mut f32, x: &Definition| {
            start.add(x.place as usize).cast::<c_int>().read() == text
        };
        let start = (*program).globals;
        if globals(program, kind::STRING).any(|x| is_at(start, x)) {
            return true;
        }
        (0..(*program).entity_count).any(|number| {
            let entity = Program::entity(program, number);
            !(*entity).free && fields(program, kind::STRING).any(|x| is_at((*entity).fields, x))
        })
    }
}

/// Whether the class of an entity is one of those in `prvm_leaktest_ignore_classnames`.
///
/// # Safety
///
/// `program` must be loaded, and `entity` one of its entities.
unsafe fn is_ignored(program: *mut Program, entity: *mut Entity) -> bool {
    // SAFETY: the caller guarantees this. Both texts end with a zero, also if they are cut off.
    unsafe {
        let ignored = prvm_leaktest_ignore_classnames.string();
        if *ignored == 0 {
            return false;
        }
        let class = Program::integer(program, entity, Field::ClassName);
        let class = PRVM_GetString(program, class);
        let [mut all, mut one] = [[0; 1024]; 2];
        engine::dpsnprintf(all.as_mut_ptr(), all.len(), c" %s ".as_ptr(), ignored);
        engine::dpsnprintf(one.as_mut_ptr(), one.len(), c" %s ".as_ptr(), class);
        !strstr(all.as_ptr(), one.as_ptr()).is_null()
    }
}

/// Whether an entity does something by itself, so that nothing else has to know about it.
///
/// # Safety
///
/// `program` must be loaded, and have an entity with this number.
unsafe fn is_relevant(program: *mut Program, number: c_int, entity: *mut Entity) -> bool {
    // SAFETY: the caller guarantees this.
    unsafe {
        let is_set = |field| {
            let [value] = Program::floats::<1>(program, entity, field);
            value != 0.0
        };
        let waits = || {
            let [time] = Program::floats::<1>(program, entity, Field::NextThink);
            time > 0.0
        };
        let thinks = || Program::integer(program, entity, Field::Think) != 0 && waits();
        // The world, players, and what was there from the start.
        if number <= (*program).reserved_entities || (*entity).free_time <= (*program).ready_time {
            return true;
        }
        if program == server_program() {
            is_set(Field::Solid)
                || is_set(Field::ModelIndex)
                || is_set(Field::Effects)
                || thinks()
                || is_set(Field::TakeDamage)
                || is_ignored(program, entity)
        } else if program == client_program() {
            is_set(Field::EntNum)
                || is_set(Field::ModelIndex)
                || is_set(Field::Effects)
                || thinks()
                || is_ignored(program, entity)
        } else {
            false
        }
    }
}

/// Whether an entity that has at least this mark knows another one.
///
/// # Safety
///
/// `program` must be loaded, and have an entity with this number.
unsafe fn is_known(program: *mut Program, number: c_int, entity: *mut Entity, mark: c_int) -> bool {
    // SAFETY: the caller guarantees this. The loader has checked the places, and the texts stay
    // where they are.
    unsafe {
        let text = |entity, field| {
            let text = Program::integer(program, entity, field);
            CStr::from_ptr(PRVM_GetString(program, text))
        };
        let follows = program == server_program() && prvm_leaktest_follow_targetname.integer() != 0;
        let name = follows.then(|| text(entity, Field::TargetName));
        let name = name.filter(|name| !name.is_empty());
        (0..(*program).entity_count).any(|other| {
            let other = Program::entity(program, other);
            if (*(*other).private).leak_mark < mark || other == entity {
                return false;
            }
            name.is_some_and(|name| text(other, Field::Target) == name)
                || fields(program, kind::ENTITY)
                    .any(|x| (*other).fields.add(x.place as usize).cast::<c_int>().read() == number)
        })
    }
}

/// Marks all entities that something uses. The others have 0.
///
/// # Safety
///
/// `program` must be loaded. A wrong number in a global variable can leave this with `longjmp`.
unsafe fn mark_used(program: *mut Program) {
    // SAFETY: the caller guarantees this.
    unsafe {
        for number in 0..(*program).entity_count {
            let entity = Program::entity(program, number);
            if !(*entity).free {
                let mark = is_relevant(program, number, entity).into();
                (*(*entity).private).leak_mark = mark;
            }
        }
        for definition in globals(program, kind::ENTITY) {
            let place = (*program).globals.add(definition.place as usize);
            let number = place.cast::<c_int>().read();
            if number >= (*program).max_entities {
                engine::Con_Printf(
                    c"Invalid entity reference from global %s.\n".as_ptr(),
                    PRVM_GetString(program, definition.name),
                );
                continue;
            }
            let entity = Program::entity(program, number);
            (*(*entity).private).leak_mark = 1;
        }

        // What an entity of the last stage knows is the next stage.
        let mut stage = 1;
        loop {
            let mut has_new = false;
            for number in 0..(*program).entity_count {
                let entity = Program::entity(program, number);
                if !(*entity).free
                    && (*(*entity).private).leak_mark == 0
                    && is_known(program, number, entity, stage)
                {
                    (*(*entity).private).leak_mark = stage + 1;
                    has_new = true;
                }
            }
            stage += 1;
            if !has_new {
                break;
            }
        }
        let format = c"leak check used %d stages to find all references\n";
        engine::Con_DPrintf(format.as_ptr(), stage);
    }
}

/// Prints which texts, entities, lists of texts and files a program has forgotten.
///
/// # Safety
///
/// `prog` must be loaded, or not test for leaks.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn PRVM_LeakTest(prog: *mut Program) {
    // SAFETY: the caller guarantees this. All lists have the lengths that the program names.
    unsafe {
        if !(*prog).tests_leaks {
            return;
        }
        let mut has_leaks = false;
        for place in 0..(*prog).known_count {
            let index = place as usize;
            let text = *(*prog).known_strings.add(index);
            if text.is_null() || *(*prog).known_flags.add(index) == 0 {
                continue;
            }
            let origin = *(*prog).known_origins.add(index);
            if !origin.is_null() && !has_text(prog, KNOWN + place) {
                let format = c"Unreferenced string found!\n  Value: %s\n  Origin: %s\n";
                engine::Con_Printf(format.as_ptr(), text, origin);
                has_leaks = true;
            }
        }

        mark_used(prog);
        for number in 0..(*prog).entity_count {
            let entity = Program::entity(prog, number);
            if (*entity).free {
                continue;
            }
            let private = (*entity).private;
            if (*private).leak_mark == 0 && !(*private).origin.is_null() {
                let format = c"Unreferenced edict found!\n  Allocated at: %s\n";
                engine::Con_Printf(format.as_ptr(), (*private).origin);
                PRVM_ED_Print(prog, entity, ptr::null());
                engine::Con_Print(c"\n".as_ptr());
                has_leaks = true;
            }
            (*private).leak_mark = 0;
        }

        let lists = &raw const (*prog).string_buffers;
        // Their number is an `int` in C, too.
        for index in 0..Mem_ExpandableArray_IndexRange(lists) as c_int {
            let list = Mem_ExpandableArray_RecordAtIndex(lists, index as usize).cast::<TextList>();
            if !list.is_null() && !(*list).origin.is_null() {
                let format = c"Open string buffer handle found!\n  Allocated at: %s\n";
                engine::Con_Printf(format.as_ptr(), (*list).origin);
                has_leaks = true;
            }
        }

        let mut open = |handles: &[*mut c_void], origins: &[*mut c_void], format: &CStr| {
            for (handle, origin) in handles.iter().zip(origins) {
                if !handle.is_null() && !origin.is_null() {
                    engine::Con_Printf(format.as_ptr(), *origin);
                    has_leaks = true;
                }
            }
        };
        let [files, origins] = (*prog).files;
        let format = c"Open file handle found!\n  Allocated at: %s\n";
        open(&files, &origins, format);
        let [searches, origins] = (*prog).searches;
        let format = c"Open search handle found!\n  Allocated at: %s\n";
        open(&searches, &origins, format);

        if !has_leaks {
            engine::Con_Printf(c"Congratulations. No leaks found.\n".as_ptr());
        }
    }
}

/// What the search for unused texts does next. The steps are those of C, as numbers.
mod stage {
    use core::ffi::c_int;

    pub const START: c_int = 0;
    pub const GLOBALS: c_int = 1;
    pub const FIELDS: c_int = 2;
    pub const TEXTS: c_int = 3;
}

/// Marks a text as used, if the number in a variable is one of a single text that the list has.
/// Returns whether it was freed.
///
/// # Safety
///
/// `program` must be loaded.
unsafe fn mark(program: *mut Program, text: c_int) -> bool {
    // SAFETY: the caller guarantees this, and the place is in the lists.
    unsafe {
        let place = text.wrapping_sub(KNOWN);
        if text & KNOWN == 0 || !(0..(*program).known_count).contains(&place) {
            return false;
        }
        if (*(*program).known_strings.add(place as usize)).is_null() {
            return true;
        }
        let flags = (*program).known_flags.add(place as usize);
        *flags = *flags & !UNUSED | USED;
        false
    }
}

/// Searches for texts that no variable has, and frees those that weren't used for two rounds. Each
/// call only does a part of the work, so that no frame takes much longer.
///
/// # Safety
///
/// `prog` must be loaded.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn PRVM_GarbageCollection(prog: *mut Program) {
    if prvm_garbagecollection_enable.integer() == 0 {
        return;
    }
    // SAFETY: the caller guarantees this. The loader has checked the places.
    unsafe {
        let limit = f64::from(prvm_garbagecollection_scan_limit.integer());
        let mut limit = whole(limit * Bridge_Loader(prog).frame_time);
        // Copied, because reading a name can print something.
        let [step, mut global, mut field, mut entity, mut text] = (*prog).garbage_collection;
        let global_count = (*prog).global_definition_count;
        let field_count = (*prog).field_definition_count;
        let lists = [(*prog).field_definitions, (*prog).global_definitions];
        let definition = |list: usize, place: c_int| -> Definition {
            *lists[list].cast::<Definition>().add(place as usize)
        };
        let is_done = match step {
            stage::START => true,
            stage::GLOBALS => {
                while global < global_count && limit > 0 {
                    limit -= 1;
                    let definition = definition(1, global);
                    global += 1;
                    if definition.kind != kind::STRING {
                        continue;
                    }
                    let place = (*prog)
                        .globals
                        .add(definition.place as usize)
                        .cast::<c_int>();
                    if mark(prog, *place) {
                        engine::Con_DPrintf(
                            c"PRVM_GarbageCollection: Found bogus strzone reference in global %i (global name: \"%s\"), erasing reference".as_ptr(),
                            definition.place,
                            PRVM_GetString(prog, definition.name),
                        );
                        *place = 0;
                    }
                }
                global >= global_count
            }
            stage::FIELDS => {
                while field < field_count && limit > 0 {
                    let definition = definition(0, field);
                    if definition.kind == kind::STRING {
                        while entity < (*prog).entity_count && limit > 0 {
                            limit -= 1;
                            let place = entity as usize * (*prog).entity_size as usize
                                + definition.place as usize;
                            let place = (*prog).entity_fields.add(place).cast::<c_int>();
                            if mark(prog, *place) {
                                engine::Con_DPrintf(
                                    c"PRVM_GarbageCollection: Found bogus strzone reference in edict %i field %i (field name: \"%s\"), erasing reference".as_ptr(),
                                    entity,
                                    definition.place,
                                    PRVM_GetString(prog, definition.name),
                                );
                                *place = 0;
                            }
                            entity += 1;
                        }
                        if entity < (*prog).entity_count {
                            break;
                        }
                    }
                    entity = 0;
                    field += 1;
                }
                field >= field_count
            }
            stage::TEXTS if prvm_garbagecollection_strings.integer() == 0 => true,
            stage::TEXTS => {
                while text < (*prog).known_count && limit > 0 {
                    limit -= 1;
                    free_unused(prog, text);
                    text += 1;
                }
                text >= (*prog).known_count
            }
            // The next round.
            _ => {
                (*prog).garbage_collection = [0; 5];
                return;
            }
        };
        let step = step + c_int::from(is_done);
        (*prog).garbage_collection = [step, global, field, entity, text];
    }
}

/// Frees a text if this round and the one before didn't find a use for it.
///
/// # Safety
///
/// `program` must be loaded and have this place in its list.
unsafe fn free_unused(program: *mut Program, place: c_int) {
    // SAFETY: the caller guarantees this. The text was allocated, because it isn't the engine's.
    unsafe {
        let text = (*program).known_strings.add(place as usize);
        let flags = (*program).known_flags.add(place as usize);
        if (*text).is_null() || *flags & (USED | ENGINE) != 0 {
            return;
        }
        if *flags & UNUSED == 0 {
            *flags |= UNUSED;
            return;
        }
        if prvm_garbagecollection_notify.integer() != 0 {
            engine::Con_DPrintf(
                c"prvm_garbagecollection_notify: %s: freeing unreferenced string %i: \"%s\"\n"
                    .as_ptr(),
                (*program).name,
                place,
                *text,
            );
        }
        engine::free(
            (*text).cast_mut().cast(),
            c"prvm_edict/loader/cleanup.rs",
            line!(),
        );
        *text = ptr::null();
        *flags = 0;
        (*program).first_free = (*program).first_free.min(place);
    }
}
