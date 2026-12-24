use std::ffi::{c_int, c_uint};
use std::ptr;

use dp_ffi::program::{Builtin, Entity, Field, Function, Global, Program, Statement};
use dp_oracle::prvm_exec::*;

use crate::Bench;

const ENTITIES: usize = 16;
const FIELDS: usize = 32;
const COUNTER: c_int = 20;
const ONE: c_int = 21;
const GOES_ON: c_int = 22;
const ROUNDS: c_int = 23;
const FUNCTION: c_int = 24;
const NUMBERS: c_int = 30;
const VECTORS: c_int = 40;
const ENTITY: c_int = 60;
const FIELD: c_int = 61;
const ADDRESS: c_int = 62;
const LOCALS: c_int = 70;

unsafe extern "C" fn nothing(_: *mut Program) {}

/// Functions of a program that repeat something 200 times.
fn loops() -> Vec<(&'static str, Vec<[c_int; 4]>)> {
    let [a, b, c, d] = [NUMBERS, NUMBERS + 1, NUMBERS + 2, NUMBERS + 3];
    let [u, v, w] = [VECTORS, VECTORS + 3, VECTORS + 6];
    vec![
        (
            "numbers",
            vec![
                // Add, multiply, subtract, compare, store and divide.
                [6, a, b, c],
                [1, c, b, d],
                [8, d, a, c],
                [18, c, d, a],
                [31, b, d, -1],
                [5, c, b, d],
            ],
        ),
        (
            "vectors",
            vec![
                // Add, length, scale, subtract and store.
                [7, u, v, w],
                [2, u, w, a],
                [3, b, v, w],
                [9, w, u, w],
                [32, w, u, -1],
            ],
        ),
        (
            "fields of entities",
            vec![
                // Load a number and a vector, get an address and store both.
                [24, ENTITY, FIELD, a],
                [25, ENTITY, FIELD, u],
                [30, ENTITY, FIELD, ADDRESS],
                [37, a, ADDRESS, -1],
                [38, u, ADDRESS, -1],
            ],
        ),
        ("calls", vec![[52, FUNCTION, -1, -1]]),
        ("calls of the engine", vec![[52, FUNCTION + 1, -1, -1]]),
    ]
}

pub fn run(bench: &Bench) {
    let statement = |[op, a, b, c]: [c_int; 4]| Statement {
        op: op as c_uint,
        operands: [a, b, c],
    };
    let builtins: [Option<Builtin>; 2] = [None, Some(nothing)];
    let empty = Function {
        first_statement: 0,
        first_local: LOCALS,
        locals: 0,
        time: 0.0,
        builtin_time: 0.0,
        statements: 0.0,
        builtins: 0.0,
        calls: 0.0,
        engine_time: 0.0,
        total_time: 0.0,
        total_statements: 0.0,
        total_builtins: 0.0,
        recursion: 0,
        name: 0,
        file: 0,
        parameter_count: 1,
        parameter_sizes: [1, 0, 0, 0, 0, 0, 0, 0],
    };
    for (name, code) in loops() {
        // The first statement ends a function that is called.
        let mut statements = vec![[43, NUMBERS, -1, -1], [31, ROUNDS, COUNTER, -1]];
        let length = code.len() as c_int;
        statements.extend(code);
        statements.extend([
            [8, COUNTER, ONE, COUNTER],
            [49, COUNTER, -length - 1, -1],
            [43, NUMBERS, -1, -1],
        ]);
        let mut statements: Vec<_> = statements.into_iter().map(statement).collect();
        let mut functions = vec![empty; 4];
        functions[1].first_statement = 1;
        functions[2].locals = 8;
        functions[3].first_statement = -1;
        let mut globals = vec![0_u32; 100];
        for (i, value) in globals[NUMBERS as usize..ENTITY as usize]
            .iter_mut()
            .enumerate()
        {
            *value = (0.5 + i as f32 / 64.0).to_bits();
        }
        globals[ONE as usize] = 1_f32.to_bits();
        globals[GOES_ON as usize] = 0;
        globals[ROUNDS as usize] = 200_f32.to_bits();
        globals[FUNCTION as usize..][..2].copy_from_slice(&[2, 3]);
        globals[ENTITY as usize..][..2].copy_from_slice(&[5, 8]);
        let mut fields = vec![1_f32.to_bits(); ENTITIES * FIELDS];
        // SAFETY: only the pointers in it are read, and there are none.
        let mut entities: Vec<Entity> = (0..ENTITIES)
            .map(|_| unsafe { std::mem::zeroed() })
            .collect();
        for (i, entity) in entities.iter_mut().enumerate() {
            entity.fields = fields[i * FIELDS..].as_mut_ptr().cast();
        }
        let mut counts = vec![0.0; statements.len()];
        // SAFETY: everything that the program uses stays until the end, and only this thread
        // uses it.
        unsafe {
            oracle_program_settings([0, 0, 0, 0, 0, 0, 0, 1].as_ptr());
            let program = oracle_fresh_program(0);
            let p = &mut *program;
            p.max_entities = ENTITIES as c_int;
            p.entity_count = ENTITIES as c_int;
            p.entities = entities.as_mut_ptr();
            p.entity_fields = fields.as_mut_ptr().cast();
            p.entity_size = FIELDS as c_int;
            p.entity_area = (ENTITIES * FIELDS) as c_int;
            p.strings = c"".as_ptr().cast_mut();
            p.strings_size = 1;
            p.statements = statements.as_mut_ptr();
            p.statement_count = statements.len() as c_int;
            p.functions = functions.as_mut_ptr();
            p.function_count = functions.len() as c_int;
            p.globals = globals.as_mut_ptr().cast();
            p.global_count = globals.len() as c_int;
            p.statement_counts = counts.as_mut_ptr();
            p.builtins = builtins.as_ptr().cast_mut();
            p.builtin_count = builtins.len() as c_int;
            p.break_statement = -1;
            p.fields[Field::Frame as usize] = 4;
            p.global_places[Global::Time as usize] = 26;
            let run = |f: &Functions| {
                (f.SVVM_ExecuteProgram)(program, 1, ptr::null());
                // The clock leaves a message here.
                dp_oracle::console();
            };
            bench.compare(
                &format!("SVVM_ExecuteProgram, {name}"),
                &mut || run(&C),
                &mut || run(&RUST),
            );
            oracle_fresh_program(0);
        }
    }
}
