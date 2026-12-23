//! `world.c` against its Rust replacement: the same steps in two worlds, with the same
//! results and the same lists afterwards.

use std::ffi::{CStr, c_char, c_int};
use std::mem::offset_of;
use std::ptr::null_mut;
use std::sync::{Mutex, PoisonError};

use dp_ffi::program::{Entity, Field, Link, Private, Program};
use dp_ffi::world::*;
use dp_math::vector::Vec3;
use dp_oracle::collision::oracle_set_checks;
use dp_oracle::{Rng, world::*};

unsafe extern "C" {
    fn oracle_console(length: *mut usize) -> *const c_char;
}

/// The settings are the same for all threads, so only one test uses them at a time.
static ENGINE: Mutex<()> = Mutex::new(());

const ENTITIES: usize = 200;

/// What was printed since the last call.
fn console() -> String {
    let mut length = 0;
    // SAFETY: a terminated string, unless nothing was printed.
    unsafe {
        let text = oracle_console(&mut length);
        if length == 0 {
            return String::new();
        }
        CStr::from_ptr(text).to_string_lossy()[..length].to_owned()
    }
}

/// A world with its program.
struct Side {
    world: *mut World,
    program: *mut Program,
}

impl Side {
    fn new() -> Self {
        // SAFETY: no conditions.
        unsafe {
            Self {
                world: oracle_world(),
                program: oracle_program(ENTITIES as c_int),
            }
        }
    }

    fn entity(&self, number: usize) -> *mut Entity {
        // SAFETY: there are this many.
        unsafe { (*self.program).entities.add(number) }
    }

    fn private(&self, number: usize) -> *mut Private {
        // SAFETY: as above.
        unsafe { (*self.entity(number)).private }
    }

    /// Which entities are in each list, forwards and backwards.
    fn lists(&self) -> Vec<Vec<c_int>> {
        // SAFETY: the world is ready.
        unsafe {
            let cells = (&raw const (*self.world).cells).cast::<Link>();
            let starts = (0..128 * 128).map(|i| cells.add(i));
            std::iter::once(&raw const (*self.world).outside)
                .chain(starts)
                .map(|start| {
                    let (mut list, mut back) = (Vec::new(), Vec::new());
                    let mut link: *const Link = (*start).next;
                    while !link.is_null() && link != start {
                        list.push((*link).entity);
                        link = (*link).next;
                    }
                    let mut link: *const Link = (*start).previous;
                    while !link.is_null() && link != start {
                        back.push((*link).entity);
                        link = (*link).previous;
                    }
                    back.reverse();
                    assert_eq!(list, back);
                    list
                })
                .collect()
        }
    }

    /// Everything else that the functions change.
    fn state(
        &self,
    ) -> (
        impl PartialEq + std::fmt::Debug + use<>,
        Vec<impl PartialEq + std::fmt::Debug + use<>>,
    ) {
        // SAFETY: the world is there, and only plain numbers are read.
        unsafe {
            let world = self.world;
            let grid = (*world).grid;
            let entities = (0..ENTITIES).map(|i| {
                let private = self.private(i);
                let linked = (&raw const (*private).links).cast::<Link>();
                let linked: Vec<_> = (0..16)
                    .map(|i| ((*linked.add(i)).previous.is_null(), (*linked.add(i)).entity))
                    .collect();
                let bounds = [(*private).mins, (*private).maxs].map(|v| v.map(f32::to_bits));
                ((*private).mark, linked, bounds)
            });
            (
                (
                    (*world).name,
                    [
                        (*world).mins,
                        (*world).maxs,
                        grid.bias,
                        grid.scale,
                        grid.mins,
                        grid.maxs,
                        grid.size,
                    ]
                    .map(|v| v.map(f32::to_bits)),
                    [
                        (*world).searches,
                        (*world).searched_cells,
                        (*world).searched_entities,
                        (*world).mark,
                    ],
                ),
                entities.collect::<Vec<_>>(),
            )
        }
    }
}

impl Drop for Side {
    fn drop(&mut self) {
        // SAFETY: from `new`, and not used again.
        unsafe {
            oracle_free_world(self.world);
            oracle_free_program(self.program);
        }
    }
}

/// Panics with the first difference, since everything at once would be hard to read.
fn compare(c: &Side, rust: &Side) {
    let (c_state, rust_state) = (c.state(), rust.state());
    assert_eq!(c_state.0, rust_state.0);
    for (i, (c, rust)) in c_state.1.iter().zip(&rust_state.1).enumerate() {
        assert_eq!(c, rust, "entity {i}");
    }
    for (i, (c, rust)) in c.lists().iter().zip(&rust.lists()).enumerate() {
        assert_eq!(c, rust, "list {i}");
    }
}

/// A coordinate: mostly in the map, sometimes far away or not a number.
fn coordinate(rng: &mut Rng, size: f64) -> f32 {
    match rng.below(60) {
        0 => (rng.signed() * 1e13) as f32,
        1 => [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, f32::MAX][rng.below(4)],
        2..8 => (rng.signed() * size * 1.5) as f32,
        // On the lines between cells.
        8..16 => (rng.signed() * size / 128.0).round() as f32 * 128.0,
        _ => (rng.signed() * size) as f32,
    }
}

fn some_box(rng: &mut Rng, size: f64) -> [Vec3; 2] {
    let extent = [16.0, 100.0, 600.0, 5000.0][rng.below(4)];
    let mins = [(); 3].map(|()| coordinate(rng, size));
    let maxs = mins.map(|v| match rng.below(80) {
        0 => coordinate(rng, size),
        _ => v + (rng.signed().abs() * extent) as f32,
    });
    [mins, maxs]
}

#[test]
fn layouts_match() {
    let mut c = [0; 40];
    // SAFETY: there is enough space.
    let count = unsafe { oracle_world_layout(c.as_mut_ptr()) };
    let rust = [
        offset_of!(World, mins),
        offset_of!(World, maxs),
        offset_of!(World, program),
        offset_of!(World, searches),
        offset_of!(World, searched_cells),
        offset_of!(World, searched_entities),
        offset_of!(World, cells),
        offset_of!(World, outside),
        offset_of!(World, grid.bias),
        offset_of!(World, grid.size),
        offset_of!(World, mark),
        size_of::<Link>(),
        offset_of!(Link, next),
        offset_of!(Link, entity),
        size_of::<Entity>(),
        offset_of!(Entity, private),
        offset_of!(Entity, fields),
        offset_of!(Private, links),
        offset_of!(Private, mark),
        offset_of!(Private, mins),
        offset_of!(Private, maxs),
        offset_of!(Program, entity_count),
        offset_of!(Program, max_entities),
        offset_of!(Program, entities),
        offset_of!(Program, fields) + Field::Solid as usize * size_of::<c_int>(),
    ];
    assert_eq!(c[..count], rust);
}

/// Each step is done in both worlds: with the C functions in the first one, and with
/// the Rust functions in the second one.
#[test]
fn worlds_match() {
    let _guard = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(80);
    let (mut most, mut searches, mut full, mut outside, mut inside) = (0, 0, 0, 0, 0);
    for round in 0..60 {
        let sides = [Side::new(), Side::new()];
        let [c, rust] = &sides;
        let mut size = 0.0;
        // SAFETY: two complete worlds, used by nothing else. Entities are in the grid
        // only while it is ready.
        unsafe {
            oracle_set_checks((round % 2) as c_int);
            // Before there is a map.
            let mut list = [null_mut(); 4];
            let nothing = [[-1e6; 3], [1e6; 3]];
            let empty = [c_World_EntitiesInBox, World_EntitiesInBox];
            for (side, search) in sides.iter().zip(empty) {
                let [mins, maxs] = &nothing;
                assert_eq!(search(side.world, mins, maxs, 4, list.as_mut_ptr()), 0);
                (*side.world).program = side.program;
                assert_eq!(search(side.world, mins, maxs, 4, list.as_mut_ptr()), 0);
            }

            for step in 0..1500 {
                if step % 500 == 0 {
                    size = [500.0, 4000.0, 30000.0][rng.below(3)];
                    oracle_set_cell_size([128.0, 128.0, 16.0, 700.0, 0.0][rng.below(5)]);
                    let mins = [(); 3].map(|()| (-size * (1.0 + 0.2 * rng.signed())) as f32);
                    let maxs = [(); 3].map(|()| (size * (1.0 + 0.2 * rng.signed())) as f32);
                    if step > 0 {
                        c_World_UnlinkAll(c.world);
                        World_UnlinkAll(rust.world);
                        assert!(rust.lists().iter().all(Vec::is_empty));
                    }
                    let name = [c"", c"maps/smoke.bsp"][rng.below(2)].as_ptr();
                    c_World_SetSize(c.world, name, &mins, &maxs, c.program);
                    let text = console();
                    World_SetSize(rust.world, name, &mins, &maxs, rust.program);
                    assert_eq!(text, console());
                    assert_eq!(text.is_empty(), round % 2 == 0);
                }
                let number = rng.below(ENTITIES);
                let [mins, maxs] = &some_box(&mut rng, size);
                match rng.below(20) {
                    0 => {
                        c_World_UnlinkEdict(c.entity(number));
                        World_UnlinkEdict(rust.entity(number));
                    }
                    1 => {
                        let free = rng.below(3) == 0;
                        let solid = rng.below(3) as f32;
                        for side in &sides {
                            (*side.entity(number)).free = free;
                            *(*side.entity(number)).fields.add(3) = solid;
                        }
                    }
                    2 if rng.below(10) == 0 => {
                        c_World_PrintAreaStats(c.world, c"server".as_ptr());
                        let text = console();
                        World_PrintAreaStats(rust.world, c"server".as_ptr());
                        assert_eq!(text, console());
                    }
                    2..12 => {
                        let link = rng.below(4) != 0;
                        // Objects that reach further overflow an integer in C, and what
                        // happens to them depends on the compiler.
                        let near = |i: usize| mins[i].abs() < 1e5 && maxs[i].abs() < 1e5;
                        let maxs =
                            &[0, 1, 2].map(|i| if near(i) { maxs[i] } else { mins[i] + 1.0 });
                        c_World_LinkEdict(c.world, c.entity(number), mins, maxs, link);
                        World_LinkEdict(rust.world, rust.entity(number), mins, maxs, link);
                        let places = (*rust.private(number)).links.iter();
                        let places = places.filter(|link| !link.next.is_null()).count();
                        most = most.max(places);
                        if (*rust.world).outside.previous
                            == (&raw mut (*rust.private(number)).links).cast()
                        {
                            outside += 1;
                        } else {
                            inside += 1;
                        }
                    }
                    _ => {
                        let space = [0, 3, 100, ENTITIES][rng.below(4)];
                        let mut lists = [(); 2].map(|()| vec![null_mut(); ENTITIES + 1]);
                        let found = [
                            c_World_EntitiesInBox(
                                c.world,
                                mins,
                                maxs,
                                space as c_int,
                                lists[0].as_mut_ptr(),
                            ),
                            World_EntitiesInBox(
                                rust.world,
                                mins,
                                maxs,
                                space as c_int,
                                lists[1].as_mut_ptr(),
                            ),
                        ];
                        assert_eq!(found[0], found[1]);
                        let mut numbers = lists.iter().zip(&sides).map(|(list, side)| {
                            list.iter()
                                .map(|entity: &*mut Entity| {
                                    (!entity.is_null())
                                        .then(|| entity.offset_from((*side.program).entities))
                                })
                                .collect::<Vec<_>>()
                        });
                        assert_eq!(numbers.next(), numbers.next());
                        searches += usize::from(found[0] > 0);
                        full += usize::from(found[0] > space as c_int);
                    }
                }
                if step % 100 == 0 {
                    compare(c, rust);
                }
            }
            compare(c, rust);
        }
        assert_eq!(console(), "");
    }
    // The comparison is only worth something if these happened.
    assert_eq!(most, 16);
    assert!(searches > 8_000 && full > 2_000, "{searches} {full}");
    assert!(outside > 2_000 && inside > 10_000, "{outside} {inside}");
}

/// Damaged entities: numbers that don't exist, and one that isn't in the program.
#[test]
fn wrong_entities_are_reported() {
    let _guard = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    let sides = [Side::new(), Side::new()];
    type Corner = *const Vec3;
    let (mins, maxs): (Vec3, Vec3) = ([-500.0; 3], [500.0; 3]);
    let (low, high): (Vec3, Vec3) = ([1.0; 3], [2.0; 3]);
    // SAFETY: as above. The oracle goes on with entity 0 after an error.
    let mut printed = sides.iter().enumerate().map(|(i, side)| unsafe {
        oracle_set_checks(0);
        oracle_set_cell_size(128.0);
        let (set, link, search, unlink) = if i == 0 {
            (
                c_World_SetSize as unsafe extern "C" fn(_, _, Corner, Corner, _),
                c_World_LinkEdict as unsafe extern "C" fn(_, _, Corner, Corner, _),
                c_World_EntitiesInBox as unsafe extern "C" fn(_, Corner, Corner, _, _) -> _,
                c_World_UnlinkEdict as unsafe extern "C" fn(_),
            )
        } else {
            (
                World_SetSize as unsafe extern "C" fn(_, _, Corner, Corner, _),
                World_LinkEdict as unsafe extern "C" fn(_, _, Corner, Corner, _),
                World_EntitiesInBox as unsafe extern "C" fn(_, Corner, Corner, _, _) -> _,
                World_UnlinkEdict as unsafe extern "C" fn(_),
            )
        };
        set(side.world, c"".as_ptr(), &mins, &maxs, side.program);
        link(side.world, side.entity(5), &low, &high, true);
        (*side.private(5)).links[0].entity = -7;
        let mut list = [null_mut(); 4];
        let found = search(side.world, &mins, &maxs, 4, list.as_mut_ptr());
        (*side.private(5)).links[0].entity = 5;
        unlink(side.entity(5));
        // Beyond the end.
        (*side.program).max_entities = 5;
        link(side.world, side.entity(5), &low, &high, true);
        let text = console();
        let (start, _) = text.split_once("invalid edict").expect("a message");
        let end = text.split_once("is 5)").expect("the number").1;
        (found, start.to_owned(), end.to_owned())
    });
    let c = printed.next().unwrap();
    assert!(c.1.contains("bad entity 4294967289"), "{c:?}");
    assert_eq!(Some(c), printed.next());
}
