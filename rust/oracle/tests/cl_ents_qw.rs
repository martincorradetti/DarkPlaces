//! `cl_ents_qw.c` against its Rust replacement: the same players and entities from the same
//! messages.

use std::ffi::{CStr, c_int};
use std::mem::offset_of;
use std::ptr::null_mut;
use std::sync::{Mutex, PoisonError};

use dp_ffi::cl_ents_qw::*;
use dp_ffi::message::Message;
use dp_net::entity::{EntityState, MAX_ENTITIES};
use dp_net::quakeworld::{MAX_STATES, SNAPSHOTS, Snapshot, part};
use dp_oracle::cl_ents_nq::*;
use dp_oracle::cl_ents5::oracle_view_skeletons;
use dp_oracle::com_ents4::{oracle_allocations, oracle_set_verbosity};
use dp_oracle::com_msg::{oracle_catch, oracle_error, oracle_message, oracle_message_state};
use dp_oracle::updates::are_equal;
use dp_oracle::{Rng, cl_ents_qw::*, console};

/// How many entities the client starts with space for.
const SPACE: usize = 512;
const REMOVE: u16 = part::REMOVE as u16;
/// The number of the protocol.
const QUAKEWORLD: c_int = 12;

/// The client is the same for all threads.
static CLIENT: Mutex<()> = Mutex::new(());

fn float(rng: &mut Rng) -> f32 {
    match rng.below(4) {
        0 => [0.0, -0.0, 1.0, 90.0][rng.below(4)],
        _ => rng.signed() as f32 * 400.0,
    }
}

fn vector(rng: &mut Rng) -> [f32; 3] {
    [(); 3].map(|()| float(rng))
}

fn state(rng: &mut Rng, number: usize) -> EntityState {
    let mut state = EntityState::DEFAULT;
    state.number = number as u16;
    state.active = [0, 1, 1, 2][rng.below(4)];
    (state.origin, state.angles) = (vector(rng), vector(rng));
    state.effects = rng.bits() as i32;
    (state.model, state.frame) = (rng.bits() as u16, rng.bits() as u16);
    (state.skin, state.colormap) = (rng.bits() as u8, rng.bits() as u8);
    (state.internal_effects, state.alpha) = (rng.bits() as u8, rng.bits() as u8);
    state.time = rng.signed();
    state
}

fn client(rng: &mut Rng) -> Client {
    let pair = |rng: &mut Rng| [vector(rng), vector(rng)];
    Client {
        maxclients: [32, 32, 32, 1, 8, 255][rng.below(6)],
        playerentity: rng.below(12) as c_int,
        modelindex_player: [rng.below(256), rng.bits() as usize][rng.below(8) / 7] as c_int,
        incoming_sequence: 1,
        outgoing_sequence: 1,
        validsequence: 0,
        deltasequence: [u32::MAX; SNAPSHOTS],
        stats: [(); 256].map(|()| rng.bits() as c_int),
        viewangles: vector(rng),
        mpunchangle: pair(rng),
        mpunchvector: pair(rng),
        mvelocity: pair(rng),
        mviewzoom: [float(rng), float(rng)],
        idealpitch: float(rng),
        roll: [[2.0, 200.0], [0.0, 0.0], [-3.5, 0.5], [10.0, 40_000.0]][rng.below(4)],
    }
}

/// The update of a player, with the parts that its flags say.
fn player(rng: &mut Rng) -> Vec<u8> {
    let slot = [rng.below(12), rng.below(255)][rng.below(8) / 7];
    let flags = (rng.bits() as u16) | [0, rng.bits() as u16][rng.below(2)];
    let has = |bit: u32| usize::from(flags >> bit & 1);
    let mut bytes = vec![slot as u8];
    bytes.extend(flags.to_le_bytes());
    bytes.extend(rng.bytes(7 + has(0)));
    if has(1) == 1 {
        let command = rng.bits() as u8;
        let has = |bit: u32| usize::from(command >> bit & 1);
        bytes.push(command);
        let shorts: usize = [0, 1, 2, 3, 4, 7].map(has).iter().sum();
        bytes.extend(rng.bytes(2 * shorts + has(5) + has(6) + 1));
    }
    let shorts: usize = [2, 3, 4].map(has).iter().sum();
    let single: usize = [5, 6, 7, 8].map(has).iter().sum();
    bytes.extend(rng.bytes(2 * shorts + single));
    bytes
}

/// The update of an entity, with the parts that its flags say.
fn entity(rng: &mut Rng, number: usize, bytes: &mut Vec<u8>) {
    let mut word = (rng.bits() as u16 & 0xfe00 & !REMOVE) | number as u16;
    if word == 0 {
        word = 1 << 9;
    }
    bytes.extend(word.to_le_bytes());
    let mut length = [9, 9, 10, 10, 11, 11, 12, 13]
        .iter()
        .filter(|&&bit| word >> bit & 1 != 0)
        .count();
    if word >> 15 != 0 {
        let more = rng.bits() as u8;
        bytes.push(more);
        length += (more & 0x3f).count_ones() as usize;
    }
    bytes.extend(rng.bytes(length));
}

/// The entities of a snapshot, as changes since the ones in `old`. Returns which ones it has.
fn snapshot(rng: &mut Rng, old: &[usize], space: usize, bytes: &mut Vec<u8>) -> Vec<usize> {
    let mut known = old.to_vec();
    // Most of them have changes.
    let changed = |number: &usize| *number < space && rng.below(3) > 0;
    let mut numbers: Vec<_> = old.iter().copied().filter(changed).collect();
    let new = match rng.below(40) {
        0 => 70,
        _ => rng.below(12),
    };
    let first = [30, 0][rng.below(12) / 11];
    numbers.extend((0..new).map(|_| first + rng.below(space - first)));
    numbers.sort_unstable();
    numbers.dedup();
    if rng.below(30) == 0 && numbers.len() > 1 {
        let [a, b] = [(); 2].map(|()| rng.below(numbers.len()));
        numbers.swap(a, b);
    }
    for number in numbers {
        let is_known = known.contains(&number);
        if number > 0 && rng.below(if is_known { 5 } else { 60 }) == 0 {
            bytes.extend((number as u16 | REMOVE).to_le_bytes());
            known.retain(|&other| other != number);
        } else {
            entity(rng, number, bytes);
            if !is_known {
                known.push(number);
            }
        }
    }
    bytes.extend([0; 2]);
    known.sort_unstable();
    known
}

/// What the client gets.
#[derive(Clone, Debug)]
enum Step {
    Player(Vec<u8>),
    Snapshot {
        delta: bool,
        incoming: u32,
        outgoing: u32,
        asked: u32,
        bytes: Vec<u8>,
    },
    /// Another number of entities, but the snapshots stay.
    Restart(usize),
}

fn damage(rng: &mut Rng, bytes: &mut Vec<u8>) {
    match rng.below(3) {
        0 => bytes.truncate(rng.below(bytes.len() + 1)),
        1 => {
            let place = rng.below(bytes.len());
            bytes[place] = [rng.bits() as u8, 255, 0][rng.below(3)];
        }
        _ => {
            let place = rng.below(bytes.len());
            bytes.insert(place, rng.bits() as u8);
        }
    }
}

fn steps(rng: &mut Rng, mut space: usize) -> Vec<Step> {
    let wild = rng.below(4) == 0;
    let mut incoming = [1, rng.below(1_000) as u32, u32::MAX - 5][rng.below(3)];
    let mut seen = vec![Vec::new(); SNAPSHOTS];
    let mut last = u32::MAX;
    let mut list = Vec::new();
    for _ in 0..1 + rng.below(20) {
        if rng.below(3) == 0 {
            let mut bytes = player(rng);
            if wild && rng.below(3) == 0 {
                // Anything but the number.
                let rest = &mut bytes.split_off(1);
                damage(rng, rest);
                bytes.append(rest);
            }
            list.push(Step::Player(bytes));
            continue;
        }
        if rng.below(100) == 0 {
            space = space.min([200, 256, 300][rng.below(3)]);
            list.push(Step::Restart(space));
        }
        let place = incoming as usize % SNAPSHOTS;
        let asked = match rng.below(20) {
            0 => incoming.wrapping_sub(rng.below(80) as u32),
            1 => incoming, // builds on itself
            2 => u32::MAX,
            _ => last,
        };
        let outgoing = match rng.below(20) {
            0 => asked.wrapping_add([61, 62, 63, 64, 1_000, u32::MAX][rng.below(6)]),
            _ => incoming.wrapping_add(rng.below(4) as u32),
        };
        let delta = rng.below(6) > 0;
        let mut bytes = Vec::new();
        if delta {
            bytes.push([asked as u8, rng.bits() as u8][rng.below(12) / 11]);
        }
        let is_known = delta && asked != u32::MAX && asked != incoming;
        let old = if is_known {
            seen[asked as usize % SNAPSHOTS].clone()
        } else {
            Vec::new()
        };
        seen[place] = snapshot(rng, &old, space, &mut bytes);
        if wild && space == SPACE && rng.below(3) == 0 {
            damage(rng, &mut bytes);
        }
        list.push(Step::Snapshot {
            delta,
            incoming,
            outgoing,
            asked,
            bytes,
        });
        last = incoming;
        incoming = incoming.wrapping_add([1, 1, 1, 1, 2, 63, 64][rng.below(7)]);
    }
    list
}

/// Everything that can be compared, except for states.
#[derive(Clone, Debug, PartialEq)]
struct Summary {
    error: Option<String>,
    printed: String,
    message: [c_int; 5],
    numbers: [c_int; 7],
    /// The floats as their bits.
    client: Vec<u32>,
    /// Of each snapshot: the time, whether it is invalid, and how many entities it has.
    snapshots: Vec<(u64, bool, i32)>,
}

struct Outcome {
    summary: Summary,
    states: Vec<EntityState>,
    active: Vec<u8>,
}

fn words(client: &Client) -> Vec<u32> {
    let words = std::ptr::from_ref(client).cast::<u32>();
    // SAFETY: it only has numbers with 32 bits.
    unsafe { std::slice::from_raw_parts(words, size_of::<Client>() / 4) }.to_vec()
}

extern "C" fn call(_: *mut Message, function: u32, delta: u64) {
    // SAFETY: the client is prepared.
    unsafe {
        match function {
            0 => c_EntityStateQW_ReadPlayerUpdate(),
            1 => EntityStateQW_ReadPlayerUpdate(),
            2 => c_EntityFrameQW_CL_ReadFrame(delta != 0),
            _ => EntityFrameQW_CL_ReadFrame(delta != 0),
        }
    }
}

/// Lets one of the versions read a message.
///
/// # Safety
///
/// One thread uses the client, which has entities.
unsafe fn read(rust: bool, delta: Option<bool>, bytes: &[u8]) -> Outcome {
    let mut bytes = bytes.to_vec();
    let mut active = vec![0; MAX_ENTITIES];
    let function = u32::from(rust) + if delta.is_some() { 2 } else { 0 };
    // SAFETY: the caller guarantees this, the message has these bytes, and there is enough
    // space for everything.
    unsafe {
        let message = &raw mut cl_message;
        let length = bytes.len() as c_int;
        oracle_message(message, bytes.as_mut_ptr(), length, false);
        (*message).size = length;
        let left = oracle_catch(call, message, function, delta.unwrap_or(false).into());
        let error = left.then(|| CStr::from_ptr(oracle_error()).to_str().unwrap().to_owned());
        let mut position = [0; 5];
        oracle_message_state(message, &mut position);

        let mut numbers = [0; 7];
        oracle_viewed(null_mut(), null_mut(), null_mut(), numbers.as_mut_ptr());
        let mut states = vec![[EntityState::DEFAULT; 3]; numbers[0] as usize];
        oracle_viewed(
            states.as_mut_ptr(),
            active.clone().as_mut_ptr(),
            active.as_mut_ptr(),
            numbers.as_mut_ptr(),
        );
        let mut states = states.concat();
        let mut client = std::mem::zeroed();
        oracle_quakeworld(&mut client);
        let mut snapshots = Vec::new();
        if let Some(d) = oracle_snapshots().as_ref() {
            for snapshot in &d.snapshots {
                states.extend(snapshot.states());
                snapshots.push((snapshot.time.to_bits(), snapshot.invalid, snapshot.count));
            }
        }
        let summary = Summary {
            error,
            printed: String::from_utf8(console()).unwrap(),
            message: position,
            numbers,
            client: words(&client),
            snapshots,
        };
        Outcome {
            summary,
            states,
            active,
        }
    }
}

fn compare(rust: &Outcome, c: &Outcome, place: &str) {
    assert_eq!(rust.summary, c.summary, "{place}");
    assert!(rust.active == c.active, "{place}: active");
    assert_eq!(rust.states.len(), c.states.len(), "{place}");
    for (i, (rust, c)) in rust.states.iter().zip(&c.states).enumerate() {
        assert!(are_equal(rust, c), "{place} state {i}: {rust:?}\n{c:?}");
    }
    assert_eq!(c.summary.numbers[6], 0, "{place}");
}

/// Lets one of the versions read everything.
fn play(rust: bool, start: &Client, states: &[[EntityState; 2]], steps: &[Step]) -> Vec<Outcome> {
    let mut outcomes = Vec::new();
    let mut count = states.len();
    // SAFETY: one thread uses the client, and there are as many states as it says.
    unsafe {
        let before = oracle_allocations();
        let active: Vec<_> = states.iter().map(|[_, state]| state.active).collect();
        let prepare = |count: usize, space: usize| {
            let (states, marks) = (states.as_ptr(), active.as_ptr());
            let (count, space) = (count as c_int, space as c_int);
            oracle_view(count, space, QUAKEWORLD, 2.0, states, marks, marks);
        };
        prepare(count, SPACE);
        oracle_view_skeletons(1.0, false);
        oracle_set_quakeworld(start);
        for (i, step) in steps.iter().enumerate() {
            oracle_view_time(2.0 + i as f64 / 7.0);
            match step {
                Step::Restart(space) => {
                    count = count.min(space / 2);
                    prepare(count, *space);
                }
                Step::Player(bytes) => {
                    let mut numbers = [0; 7];
                    oracle_viewed(null_mut(), null_mut(), null_mut(), numbers.as_mut_ptr());
                    let mut bytes = bytes.clone();
                    bytes[0] = (c_int::from(bytes[0]) % (numbers[0] - 1)) as u8;
                    outcomes.push(read(rust, None, &bytes));
                }
                Step::Snapshot {
                    delta,
                    incoming,
                    outgoing,
                    asked,
                    bytes,
                } => {
                    let mut client = std::mem::zeroed();
                    oracle_quakeworld(&mut client);
                    client.incoming_sequence = *incoming;
                    client.outgoing_sequence = *outgoing;
                    client.deltasequence[*incoming as usize % SNAPSHOTS] = *asked;
                    oracle_set_quakeworld(&client);
                    outcomes.push(read(rust, Some(*delta), bytes));
                }
            }
        }
        c_EntityFrameQW_FreeDatabase(oracle_take_snapshots());
        assert_eq!(oracle_allocations(), before);
    }
    outcomes
}

#[test]
fn messages_match() {
    let _lock = CLIENT.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(41);
    let texts = [
        "copy ",
        "remove ",
        "delta ",
        "baseline ",
        "U_REMOVE",
        "from mismatch",
        "too old",
        "U_SOLID",
        "U_EFFECTS",
    ];
    let mut said = [0; 9];
    let [
        mut own,
        mut players,
        mut full,
        mut bad,
        mut expanded,
        mut moved,
    ] = [0; 6];
    for case in 0..3_000 {
        let count = [1 + rng.below(SPACE), 1][rng.below(8) / 7];
        let states: Vec<_> = (0..count)
            .map(|i| [state(&mut rng, i), state(&mut rng, i)])
            .collect();
        let start = client(&mut rng);
        let steps = steps(&mut rng, SPACE);
        // SAFETY: one thread uses it.
        unsafe { oracle_set_verbosity([2, 0, 1][case % 3]) };
        let [c, rust] = [false, true].map(|rust| play(rust, &start, &states, &steps));
        for (i, (c, rust)) in c.iter().zip(&rust).enumerate() {
            compare(rust, c, &format!("case {case} step {i}"));
            let summary = &c.summary;
            for (said, text) in said.iter_mut().zip(texts) {
                *said += i32::from(summary.printed.contains(text));
            }
            full += i32::from(summary.error.is_some());
            bad += summary.message[4];
            expanded += summary.numbers[5];
            moved += i32::from(summary.numbers[3] > 5);
        }
        for step in &steps {
            if let Step::Player(bytes) = step {
                players += 1;
                own += i32::from(c_int::from(bytes[0]) + 1 == start.playerentity);
            }
        }
    }
    // SAFETY: nothing uses it any more.
    unsafe {
        oracle_set_verbosity(0);
        oracle_free_view();
    }
    let counts = [own, players, full, bad, expanded, moved];
    println!("{said:?} {counts:?}");
    assert!(said.iter().all(|&count| count > 300), "{said:?}");
    assert!(counts.iter().all(|&count| count > 100), "{counts:?}");
}

/// Snapshots with nearly too many entities, or one too many, that are new or copied.
#[test]
fn full_snapshots_match() {
    let _lock = CLIENT.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(42);
    let states: Vec<_> = (0..SPACE).map(|i| [state(&mut rng, i); 2]).collect();
    let mut start = client(&mut rng);
    start.maxclients = 32;
    for count in [MAX_STATES - 1, MAX_STATES, MAX_STATES + 1] {
        for old in [0, 1, count / 2, count.min(MAX_STATES)] {
            let list = |range: std::ops::Range<usize>, rng: &mut Rng| {
                let mut bytes = Vec::new();
                range.for_each(|i| entity(rng, 100 + i, &mut bytes));
                bytes.extend([0; 2]);
                bytes
            };
            let first = list(0..old, &mut rng);
            let mut second = vec![1];
            second.extend(list(old..count, &mut rng));
            let step = |delta, incoming, asked, bytes| Step::Snapshot {
                delta,
                incoming,
                outgoing: incoming,
                asked,
                bytes,
            };
            let steps = [step(false, 1, 0, first), step(true, 2, 1, second)];
            let [c, rust] = [false, true].map(|rust| play(rust, &start, &states, &steps));
            for (i, (c, rust)) in c.iter().zip(&rust).enumerate() {
                compare(rust, c, &format!("{old} of {count}, step {i}"));
            }
            assert_eq!(c[1].summary.error.is_some(), count > MAX_STATES);
            let expected = count.min(MAX_STATES) as i32;
            assert_eq!(c[1].summary.snapshots[2].2, expected);
        }
    }
    // SAFETY: nothing uses it any more.
    unsafe { oracle_free_view() };
}

#[test]
fn layouts_match() {
    let mut layout = [0; 16];
    // SAFETY: there is enough space.
    let count = unsafe { oracle_quakeworld_layout(layout.as_mut_ptr()) };
    let expected = [
        size_of::<Client>(),
        size_of::<Database>(),
        size_of::<Snapshot>(),
        offset_of!(Snapshot, invalid),
        offset_of!(Snapshot, count),
        offset_of!(Snapshot, states),
    ];
    assert_eq!(layout[..count], expected);
}
