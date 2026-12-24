use std::ffi::c_int;
use std::ptr::null;

use dp_ffi::program::{Field, Global, Program};
use dp_oracle::cl_ents_nq::cl_message;
use dp_oracle::csprogs::*;

use crate::Bench;

const ENTITIES: usize = 12;

unsafe extern "C" {
    static mut prvm_prog_list: [Program; 3];
}

pub fn run(bench: &Bench) {
    let mut layout = [0; 200];
    // SAFETY: there is enough space.
    let count = unsafe { oracle_csqc_layout(layout.as_mut_ptr()) };
    let [.., fields, globals, _] = layout[..count] else {
        unreachable!()
    };
    let mut globals = vec![0.0; globals];
    globals[40 + 3 * Global::Time as usize] = 50.0;
    let function = f32::from_bits(5);
    let entity = |number: usize| {
        let mut entity = vec![0.0; fields];
        entity[3 * Field::ModelIndex as usize] = 1.0 + (number % 4) as f32;
        entity[3 * Field::Alpha as usize] = 1.0;
        entity[3 * Field::Effects as usize] = 8.0;
        entity[3 * Field::PreDraw as usize] = function;
        entity[3 * Field::Think as usize] = function;
        entity[3 * Field::CameraTransform as usize] = function;
        entity
    };
    let entities: Vec<f32> = (0..ENTITIES).flat_map(entity).collect();
    let free = [false; ENTITIES];
    // Six entities, which the program knows after the first time.
    let mut message: Vec<u8> = (1..7_u16).flat_map(u16::to_le_bytes).collect();
    message.extend([0; 2]);
    let mut functions = [5; 16];
    // CSQC_Ent_Spawn: then the engine makes the entities.
    functions[2] = 0;
    let setup = Setup {
        seed: 1,
        patience: 0,
        quiet: true,
        loaded: true,
        loads: true,
        world: false,
        showscores: false,
        onground: true,
        inwater: false,
        demoplayback: false,
        demorecording: false,
        players: true,
        functions,
        time: 50.0,
        realtime: 70.0,
        playerentity: 1,
        viewentity: 1,
        realplayerentity: 1,
        maxclients: 4,
        gametype: 1,
        islocalgame: 0,
        intermission: 0,
        health: 100,
        protocol: 1,
        key_dest: 0,
        numentities: 0,
        maxentities: 8,
        numtempentities: 0,
        usedemoprogs: 0,
        lowres: 0,
        conwidth: 640,
        conheight: 480,
        deathscoreboard: 0,
        noplayershadow: 0,
        fullbright: 0,
        width: 1920,
        height: 1080,
        progcrc: 0,
        progsize: 0,
        servermovesequence: 5,
        sequence: 7,
        buttons: 1,
        text_length: 0,
        missing: 0,
        recorded_size: 0,
        recorded_crc: 0,
        caught: null(),
        caught_size: 0,
        functionnames: c"".as_ptr(),
        globals: globals.as_ptr(),
        fields: entities.as_ptr(),
        free: free.as_ptr(),
        message: message.as_mut_ptr(),
        message_size: message.len() as c_int,
    };
    // SAFETY: only this thread uses the client, and all that the setup points to is still
    // there.
    unsafe {
        oracle_shared_client(&setup);
        let frame = |f: &Functions| {
            (f.CL_VM_UpdateView)(0.01);
            for number in 1..9 {
                let entity = oracle_shared_entity(number);
                (f.CSQC_Think)(entity);
                (f.CSQC_Predraw)(entity);
                (f.CSQC_AddRenderEdict)(entity, number);
            }
        };
        bench.compare(
            "CSQC_AddRenderEdict, a frame with 8 entities",
            &mut || frame(&C),
            &mut || frame(&RUST),
        );
        bench.compare(
            "CL_VM_UpdateView, without the program",
            &mut || _ = (C.CL_VM_UpdateView)(0.01),
            &mut || _ = (RUST.CL_VM_UpdateView)(0.01),
        );
        let read = |f: &Functions| {
            cl_message.position = 0;
            (f.CSQC_ReadEntities)();
        };
        bench.compare(
            "CSQC_ReadEntities, 6 entities, without the program",
            &mut || read(&C),
            &mut || read(&RUST),
        );
        let origin = [1.0, 2.0, 3.0];
        let program = (&raw mut prvm_prog_list).cast::<Program>().add(1);
        let used = (*program).temporary_strings.size;
        let sound = |f: &Functions| {
            // The name of each sound stays in the buffer.
            (*program).temporary_strings.size = used;
            (f.CL_VM_Event_Sound)(2, 1.0, 1, 0.5, 3, &origin, 0, 1.0);
        };
        bench.compare(
            "CL_VM_Event_Sound, without the program",
            &mut || sound(&C),
            &mut || sound(&RUST),
        );
    }
}
