use dp_ffi::message::Message;
use dp_ffi::server::Client;
use dp_ffi::sv_ents_csqc::*;
use dp_net::entity::EntityState;
use dp_oracle::com_ents4::oracle_set_verbosity;
use dp_oracle::com_msg::oracle_message;
use dp_oracle::protocol::oracle_set_protocol;
use dp_oracle::sv_ents_csqc::*;
use dp_oracle::sv_ents_nq::{oracle_set_entity, oracle_use_program};
use dp_oracle::world::{oracle_free_program, oracle_program};

use crate::Bench;

pub fn run(bench: &Bench) {
    // A game with 400 entities, of which a player sees 60 that all change in each frame.
    let visible: Vec<u16> = (0..60).map(|i| i * 5 + 1).collect();
    let mut data = vec![0; 1_400];
    // SAFETY: the program has all these entities, the message enough space, and only this
    // thread uses the server.
    unsafe {
        let program = oracle_program(400);
        oracle_use_program(program);
        for number in 0..400 {
            oracle_set_entity(number, 1, 1, &EntityState::DEFAULT);
        }
        oracle_set_verbosity(0);
        oracle_set_protocol(7);
        let mut layout = [0; 32];
        oracle_shared_layout(layout.as_mut_ptr());
        let clients = oracle_clients();
        let client: *mut Client = clients.byte_add(layout[0]).cast();
        let mut message: Message = std::mem::zeroed();
        oracle_message(&mut message, data.as_mut_ptr(), 1_400, false);
        let message = &raw mut message;
        oracle_share(clients, message, 1, 400, 16, 0, 7, 0, true);
        let mut number = 0;
        let mut frame = |write: unsafe extern "C" fn(_, _, _, _, _) -> bool| {
            for &entity in &visible {
                (*client).shared.changes[usize::from(entity)] = 1;
            }
            (*message).size = 0;
            number += 1;
            write(message, 1_400, 60, visible.as_ptr(), number);
        };
        // One after the other, because both need `frame`.
        let frame = std::cell::RefCell::new(&mut frame);
        bench.compare(
            "EntityFrameCSQC_WriteFrame",
            &mut || frame.borrow_mut()(c_EntityFrameCSQC_WriteFrame),
            &mut || frame.borrow_mut()(EntityFrameCSQC_WriteFrame),
        );
        let lost = || (*client).shared.frames[(*client).shared.next as usize].number + 200;
        bench.compare(
            "EntityFrameCSQC_LostFrame, 50 back",
            &mut || c_EntityFrameCSQC_LostFrame(client, lost()),
            &mut || EntityFrameCSQC_LostFrame(client, lost()),
        );
        oracle_free_clients(clients);
        oracle_free_program(program);
    }
}
