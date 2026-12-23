//! `sv_ents_csqc.c` against its Rust replacement: the same messages, calls of the game and
//! history for a client, while entities change, come and go, and frames get lost.

use std::ffi::c_int;
use std::mem::offset_of;
use std::sync::{Mutex, PoisonError};

use dp_ffi::message::Message;
use dp_ffi::server::Client;
use dp_ffi::sv_ents_csqc::*;
use dp_net::entity::EntityState;
use dp_net::shared::{FRAMES, SentFrame, SharedEntities, scope};
use dp_oracle::com_ents4::oracle_set_verbosity;
use dp_oracle::com_msg::{oracle_catch, oracle_message, oracle_message_state};
use dp_oracle::fractalnoise::srand;
use dp_oracle::protocol::oracle_set_protocol;
use dp_oracle::sv_ents_nq::{oracle_set_entity, oracle_use_program};
use dp_oracle::world::{oracle_free_program, oracle_program};
use dp_oracle::{Rng, console, sv_ents_csqc::*};

/// The server is the same for all threads.
static SERVER: Mutex<()> = Mutex::new(());

fn layout() -> Vec<usize> {
    let mut c = [0; 32];
    // SAFETY: there is enough space.
    let count = unsafe { oracle_shared_layout(c.as_mut_ptr()) };
    c[..count].to_vec()
}

#[test]
fn layout_matches() {
    let start = offset_of!(Client, shared);
    let rust = [
        start + offset_of!(SharedEntities, count),
        start + offset_of!(SharedEntities, scope),
        start + offset_of!(SharedEntities, changes),
        start + offset_of!(SharedEntities, frames),
        start + offset_of!(SharedEntities, next),
        start + offset_of!(SharedEntities, last_reset),
        size_of::<SentFrame>(),
        offset_of!(SentFrame, count),
        offset_of!(SentFrame, entities),
        offset_of!(SentFrame, changes),
        7,
        scope::REMOVE.into(),
        scope::UPDATE.into(),
        scope::EXISTED.into(),
        scope::EXISTS.into(),
    ];
    assert_eq!(layout()[1..], rust);
}

struct Call {
    rust: bool,
    capacity: c_int,
    visible: *const [u16],
    frame: c_int,
    result: bool,
}

extern "C" fn write(message: *mut Message, _: u32, call: u64) {
    let call = call as *mut Call;
    // SAFETY: the test passes a complete `Call`.
    unsafe {
        let write = if (*call).rust {
            EntityFrameCSQC_WriteFrame
        } else {
            c_EntityFrameCSQC_WriteFrame
        };
        let visible = &*(*call).visible;
        let (count, numbers) = (visible.len() as c_int, visible.as_ptr());
        (*call).result = write(message, (*call).capacity, count, numbers, (*call).frame);
    }
}

/// What the game has, and whether it is sent by the game itself.
#[derive(Clone, Debug, PartialEq)]
struct Game {
    count: c_int,
    send: Vec<c_int>,
}

struct Settings {
    seed: u32,
    players: c_int,
    shuffle: c_int,
    space: c_int,
    surprises: c_int,
    capacity: c_int,
    used: c_int,
}

/// All that a frame leaves behind.
#[derive(Debug, PartialEq)]
struct Outcome {
    result: bool,
    stopped: bool,
    printed: String,
    state: [c_int; 5],
    may_overflow: bool,
    bytes: Vec<u8>,
    game: Game,
}

/// One of two servers that do the same.
struct Side {
    rust: bool,
    clients: *mut std::ffi::c_void,
    client: *mut Client,
}

impl Side {
    fn new(rust: bool) -> Self {
        // SAFETY: there are two clients of this size.
        unsafe {
            let clients = oracle_clients();
            let client = clients.byte_add(layout()[0]).cast();
            Self {
                rust,
                clients,
                client,
            }
        }
    }

    fn known(&mut self) -> &mut SharedEntities {
        // SAFETY: the client is valid and nothing else uses it.
        unsafe { &mut (*self.client).shared }
    }

    fn write(
        &mut self,
        game: &Game,
        settings: &Settings,
        visible: &[u16],
        frame: c_int,
    ) -> Outcome {
        let mut data = vec![0; 1_500];
        let mut call = Call {
            rust: self.rust,
            capacity: settings.capacity,
            visible,
            frame,
            result: false,
        };
        let mut state = [0; 5];
        let may_overflow;
        let mut after = game.clone();
        // SAFETY: the program has these entities, and only this thread uses the server.
        let stopped = unsafe {
            let mut message: Message = std::mem::zeroed();
            oracle_message(&mut message, data.as_mut_ptr(), 1_400, false);
            message.size = settings.used;
            for (number, &send) in game.send.iter().enumerate() {
                let class = [0, 1, 9][number % 3];
                oracle_set_entity(number as c_int, send, class, &EntityState::DEFAULT);
            }
            oracle_share(
                self.clients,
                &mut message,
                settings.seed,
                game.count,
                settings.players,
                settings.shuffle,
                settings.space,
                settings.surprises,
                false,
            );
            srand(settings.seed);
            let stopped = oracle_catch(write, &mut message, 0, &raw mut call as u64);
            oracle_message_state(&message, &mut state);
            may_overflow = message.may_overflow;
            after.count = oracle_shared(after.send.as_mut_ptr());
            stopped
        };
        Outcome {
            result: call.result,
            stopped,
            printed: String::from_utf8(console()).unwrap(),
            state,
            may_overflow,
            bytes: data,
            game: after,
        }
    }

    fn lose(&mut self, frame: c_int) -> String {
        // SAFETY: the client is valid, and the program loaded.
        unsafe {
            if self.rust {
                EntityFrameCSQC_LostFrame(self.client, frame);
            } else {
                c_EntityFrameCSQC_LostFrame(self.client, frame);
            }
        }
        String::from_utf8(console()).unwrap()
    }
}

impl Drop for Side {
    fn drop(&mut self) {
        // SAFETY: nothing uses the clients any more.
        unsafe { oracle_free_clients(self.clients) };
    }
}

fn assert_same(c: &mut Side, rust: &mut Side, what: &str) {
    let (c, rust) = (c.known(), rust.known());
    let numbers = |known: &SharedEntities| [known.count, known.next, known.last_reset];
    assert_eq!(numbers(c), numbers(rust), "{what}");
    assert!(c.scope == rust.scope, "{what}: scope");
    assert!(c.changes == rust.changes, "{what}: changes");
    for (place, (c, rust)) in c.frames.iter().zip(&rust.frames).enumerate() {
        assert_eq!((c.number, c.count), (rust.number, rust.count), "{what}");
        assert!(
            c.entities == rust.entities && c.changes == rust.changes,
            "{what}: frame {place}"
        );
    }
}

#[test]
fn frames_match() {
    let _lock = SERVER.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(31);
    let [mut written, mut full, mut stopped, mut removed, mut refused] = [0; 5];
    let [mut too_old, mut misplaced, mut handled, mut crowded] = [0; 4];
    for round in 0..400 {
        let space = [4, 30, 300, 700][rng.below(4)] + rng.below(4);
        let mut game = Game {
            count: (space / 2 + rng.below(space / 2 + 1)).max(2) as c_int,
            send: (0..space).map(|_| c_int::from(rng.below(5) > 0)).collect(),
        };
        // SAFETY: freed below, and only this thread uses the server.
        let program = unsafe { oracle_program(space as c_int) };
        // SAFETY: as above.
        unsafe {
            oracle_use_program(program);
            oracle_set_protocol(7);
            oracle_set_verbosity([0, 0, 2][round % 3]);
        }
        let mut c = Side::new(false);
        let mut rust = Side::new(true);
        // Without DP5, all frames have the number 0.
        let numbered = rng.below(8) > 0;
        let mut frame = 0;
        for _ in 0..[20, 100, 600][rng.below(3)] {
            frame += c_int::from(numbered) * (1 + rng.below(8) as c_int / 7);
            for _ in 0..rng.below(4) {
                game.send[rng.below(space)] = rng.below(3) as c_int;
            }
            if rng.below(10) == 0 {
                game.count = (game.count + 1).min(space as c_int);
            }
            for _ in 0..rng.below(20) {
                // As the engine does when something of an entity changes.
                let entity = rng.below(space);
                let changes = [1 << rng.below(24), 0xff_ffff, 0x8000_0000][rng.below(20) / 9];
                c.known().changes[entity] |= changes;
                rust.known().changes[entity] |= changes;
            }
            let often = 1 + rng.below(4);
            let visible: Vec<u16> = (1..game.count as u16)
                .filter(|_| rng.below(often) == 0)
                .collect();
            let settings = Settings {
                seed: rng.bits() as u32,
                players: [1, 4, 16][rng.below(3)],
                shuffle: rng.below(2) as c_int,
                space: [0, 3, 31, 31, 255, 1_023][rng.below(6)],
                surprises: [0, 0, 0, 40][rng.below(4)],
                capacity: [1_400, 1_400, 300, 60, 40][rng.below(5)],
                used: rng.below(30) as c_int,
            };
            let outcome = rust.write(&game, &settings, &visible, frame);
            let original = c.write(&game, &settings, &visible, frame);
            assert!(outcome == original, "C {original:?}\nRust {outcome:?}");
            assert_same(&mut c, &mut rust, "written");

            let known = rust.known();
            let sent = &known.frames[(known.next + 255) as usize % FRAMES];
            let count = sent.count.max(0) as usize;
            written += usize::from(outcome.result);
            removed += usize::from(sent.changes[..count].contains(&-1));
            crowded += usize::from(count == 256);
            full += usize::from(outcome.state[2] + 40 > settings.capacity);
            stopped += usize::from(outcome.stopped);
            refused += outcome.printed.matches("size 2 ").count();
            game = outcome.game;

            if rng.below(150) == 0 {
                // A history as it shouldn't be.
                let place = rng.below(FRAMES);
                let number = rng.below(frame as usize + 1) as c_int;
                c.known().frames[place].number = number;
                rust.known().frames[place].number = number;
            }
            if rng.below(5) == 0 {
                let back = [5, 5, 400, 800][rng.below(4)];
                let lost = frame - rng.below(back) as c_int;
                let printed = rust.lose(lost);
                assert_eq!(c.lose(lost), printed);
                assert_same(&mut c, &mut rust, "lost");
                too_old += usize::from(printed.contains("too early"));
                misplaced += usize::from(printed.contains("from the past"));
                handled += usize::from(printed.is_empty());
            }
        }
        // SAFETY: nothing uses it any more.
        unsafe { oracle_free_program(program) };
    }
    // The comparison is only worth something if these happened.
    let counts = [
        written, full, stopped, removed, refused, too_old, misplaced, handled, crowded,
    ];
    assert!(
        counts.iter().all(|&count| count > 100),
        "written, full, stopped, removed, refused, too old, misplaced, handled, crowded: {counts:?}"
    );
}
