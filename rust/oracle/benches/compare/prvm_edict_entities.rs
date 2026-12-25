use std::ffi::{CStr, CString, c_char, c_int};
use std::fmt::Write as _;
use std::hint::black_box;
use std::ptr::{null, null_mut};

use dp_ffi::program::{Definition, Entity, Function, Program};
use dp_ffi::prvm_edict::PRVM_FreeString;
use dp_oracle::console;
use dp_oracle::prvm_edict_entities::*;

use crate::Bench;

const KNOWN: c_int = 0x4000_0000;
/// How many entities the map has.
const ENTITIES: usize = 500;
const SPACE: c_int = 1000;

/// A text of a program.
fn name(strings: &mut Vec<u8>, name: &str) -> c_int {
    let place = strings.len() as c_int;
    strings.extend(name.as_bytes());
    strings.push(0);
    place
}

/// Frees all entities and the texts of the program.
///
/// # Safety
///
/// `p` must be a program without other users.
unsafe fn empty(p: *mut Program) {
    // SAFETY: the caller guarantees this, and the numbers are in the lists.
    unsafe {
        for number in 0..(*p).known_count {
            if !(*(*p).known_strings.add(number as usize)).is_null() {
                PRVM_FreeString(p, KNOWN + number);
            }
        }
        (*p).entity_count = 1;
    }
    console();
}

pub fn run(bench: &Bench) {
    // As large as in a real game.
    let mut strings = vec![0];
    let mut fields = vec![Definition {
        kind: 0,
        place: 0,
        name: 0,
    }];
    let mut size = 1;
    for index in 0..300 {
        let known = [
            "classname",
            "origin",
            "angles",
            "model",
            "spawnflags",
            "target",
            "targetname",
            "light_lev",
            "message",
        ];
        let (name, kind) = match index % 33 {
            0 if index / 33 < known.len() => {
                let kind = [1, 3, 3, 1, 2, 1, 1, 2, 1][index / 33];
                (name(&mut strings, known[index / 33]), kind)
            }
            other => {
                let text = format!("field_number_{index}");
                (name(&mut strings, &text), [2, 3, 1, 4, 6][other % 5])
            }
        };
        fields.push(Definition {
            kind,
            place: size,
            name,
        });
        size += if kind == 3 { 3 } else { 1 };
    }
    let mut globals = vec![Definition {
        kind: 0,
        place: 0,
        name: 0,
    }];
    for index in 0..1000 {
        let name = name(&mut strings, &format!("global_number_{index}"));
        let kind = [2, 4, 1 | 1 << 15, 2 | 1 << 15][index % 4];
        globals.push(Definition {
            kind,
            place: 30 + index as u32 % 30,
            name,
        });
    }
    let mut functions = Vec::new();
    for index in 0..2000 {
        // SAFETY: all of it is numbers.
        let mut function: Function = unsafe { std::mem::zeroed() };
        function.name = match index {
            0 => 0,
            1500 => name(&mut strings, "spawnfunc_light"),
            1600 => name(&mut strings, "info_player_deathmatch"),
            _ => name(&mut strings, &format!("function_number_{index}")),
        };
        functions.push(function);
    }
    let mut map = String::new();
    for index in 0..ENTITIES {
        let class = ["light", "info_player_deathmatch"][index % 2];
        let _ = write!(
            map,
            "{{\n\"classname\" \"{class}\"\n\"origin\" \"{} {} 24\"\n\"angle\" \"{}\"\n\
             \"targetname\" \"t{index}\"\n\"spawnflags\" \"{}\"\n\"light\" \"300\"\n}}\n",
            index * 32,
            -(index as i64) * 7,
            index % 360,
            index % 4,
        );
    }
    let map = CString::new(map).unwrap();

    // SAFETY: only this thread uses the program, and what it consists of stays until the end.
    unsafe {
        let game = Game {
            strings: strings.as_ptr().cast(),
            strings_size: strings.len() as c_int,
            fields: fields.as_mut_ptr(),
            field_count: fields.len() as c_int,
            globals: globals.as_mut_ptr(),
            global_count: globals.len() as c_int,
            functions: functions.as_mut_ptr(),
            function_count: functions.len() as c_int,
            entity_size: size as c_int,
            globals_size: 64,
            entities: [1, SPACE, SPACE, 0],
            class_name: 1,
            prefix: 8,
            known: [0; 4],
            depth: 0,
            seed: 1,
            leaks: false,
            errors: false,
            world: false,
            make: RUST.PRVM_ED_Alloc,
            remove: RUST.PRVM_ED_Free,
        };
        let p = oracle_entity_game(0, &game);
        oracle_quiet_entities();
        oracle_entity_settings(10.0, 5.0, 0, 0, false, 2.0, false, c"wad".as_ptr());

        let load = |f: &Functions| {
            empty(p);
            (f.PRVM_ED_LoadFromFile)(p, map.as_ptr());
        };
        bench.compare("entities: load 500", &mut || load(&C), &mut || load(&RUST));

        // They have been freed too recently, so that all are looked at.
        let make = |f: &Functions| {
            (*p).entity_count = 1;
            for _ in 0..ENTITIES {
                black_box((f.PRVM_ED_Alloc)(p));
            }
        };
        bench.compare("entities: make 500", &mut || make(&C), &mut || make(&RUST));
        for number in 1..ENTITIES {
            (RUST.PRVM_ED_Free)(p, (*p).entities.add(number));
        }
        oracle_entity_settings(10.5, 5.0, 0, 0, false, 2.0, false, c"wad".as_ptr());
        let make_one = |f: &Functions| {
            let entity: *mut Entity = (f.PRVM_ED_Alloc)(p);
            (f.PRVM_ED_Free)(p, entity);
            (*p).entity_count = ENTITIES as c_int;
        };
        bench.compare(
            "entities: make and free one, 500 freed",
            &mut || make_one(&C),
            &mut || make_one(&RUST),
        );

        let names: [&CStr; 4] = [c"classname", c"message", c"field_number_299", c"missing"];
        let find = |f: &Functions| {
            for name in names {
                black_box((f.PRVM_ED_FindField)(p, name.as_ptr()));
                black_box((f.PRVM_ED_FindGlobal)(p, name.as_ptr()));
                black_box((f.PRVM_ED_FindFunction)(p, name.as_ptr()));
            }
        };
        bench.compare("entities: find 12 names", &mut || find(&C), &mut || {
            find(&RUST)
        });

        load(&RUST);
        let write = |f: &Functions| {
            let mut length = 0;
            for number in 1..100 {
                (f.PRVM_ED_Write)(p, null_mut(), (*p).entities.add(number));
            }
            (f.PRVM_ED_WriteGlobals)(p, null_mut());
            black_box(oracle_written(&mut length));
        };
        bench.compare("entities: write 99", &mut || write(&C), &mut || {
            write(&RUST)
        });

        let print = |f: &Functions| {
            for number in 1..100 {
                (f.PRVM_ED_PrintNum)(p, number, null());
            }
            black_box(console());
        };
        bench.compare("entities: print 99", &mut || print(&C), &mut || {
            print(&RUST)
        });

        // C finds the program in a list of its own.
        let own = oracle_entity_game(
            0,
            &Game {
                make: C.PRVM_ED_Alloc,
                remove: C.PRVM_ED_Free,
                ..game
            },
        );
        oracle_quiet_entities();
        (C.PRVM_ED_LoadFromFile)(own, map.as_ptr());
        load(&RUST);
        let words: [*const c_char; 2] = [c"prvm_fields".as_ptr(), c"server".as_ptr()];
        let count = |f: &Functions| {
            (f.PRVM_Fields_f)(oracle_entity_command(2, words.as_ptr(), null()));
            black_box(console());
        };
        bench.compare("entities: prvm_fields", &mut || count(&C), &mut || {
            count(&RUST)
        });
        empty(own);
        // Other benchmarks use the list, too.
        own.write_bytes(0, 1);
        empty(p);
    }
}
