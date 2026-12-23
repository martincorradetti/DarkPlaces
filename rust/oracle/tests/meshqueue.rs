//! `meshqueue.c` against its Rust replacement.

use std::cell::RefCell;
use std::ffi::{c_int, c_void};
use std::mem::offset_of;
use std::ptr::{null, without_provenance};
use std::sync::{Mutex, PoisonError};

use dp_ffi::meshqueue::*;
use dp_math::vector::Vec3;
use dp_oracle::{Rng, console, meshqueue::*};

/// Settings and queues are the same for all threads.
static ENGINE: Mutex<()> = Mutex::new(());

/// One call of a function that draws: which one, for what, and which surfaces.
type Call = (u8, usize, usize, Vec<c_int>);

#[derive(Default)]
struct Drawn {
    calls: Vec<Call>,
    /// After how many calls the frame is abandoned.
    limit: Option<usize>,
}

thread_local! {
    static DRAWN: RefCell<Drawn> = RefCell::default();
}

unsafe extern "C" fn draw<const FUNCTION: u8>(
    entity: *const c_void,
    light: *const c_void,
    count: c_int,
    surfaces: *mut c_int,
) {
    let abandon = DRAWN.with_borrow_mut(|drawn| {
        // SAFETY: the queue passes this many.
        let list = unsafe { std::slice::from_raw_parts_mut(surfaces, count as usize) };
        drawn
            .calls
            .push((FUNCTION, entity.addr(), light.addr(), list.to_vec()));
        // The functions may use the list for other things.
        list.fill(-1);
        drawn.limit == Some(drawn.calls.len())
    });
    if abandon {
        // SAFETY: nothing here or in the queue has a destructor.
        unsafe { Host_Error(c"test".as_ptr()) };
    }
}

const FUNCTIONS: [Draw; 3] = [draw::<0>, draw::<1>, draw::<2>];

/// What the calls of `render` did, whether it was abandoned, and what was printed.
fn render(function: unsafe extern "C" fn(), limit: Option<usize>) -> (Vec<Call>, bool, Vec<u8>) {
    DRAWN.set(Drawn {
        calls: Vec::new(),
        limit,
    });
    // SAFETY: everything in the queue can be drawn at any time.
    let abandoned = unsafe { oracle_catch_call(function) };
    (DRAWN.take().calls, abandoned, console())
}

#[test]
fn layout_matches() {
    let mut layout = [0; 32];
    // SAFETY: there is more space than needed.
    let count = unsafe { oracle_queue_layout(layout.as_mut_ptr()) };
    let expected = [
        offset_of!(RenderState, origin),
        offset_of!(RenderState, forward),
        BATCH,
        0,
        1,
        2,
        size_of::<c_int>(),
    ];
    assert_eq!(layout[..count], expected);
}

/// Something for the queue.
#[derive(Clone, Copy, Debug)]
struct Item {
    category: c_int,
    center: Vec3,
    function: usize,
    entity: usize,
    light: usize,
    surface: c_int,
}

type Add = unsafe extern "C" fn(c_int, *const Vec3, Draw, *const c_void, c_int, *const c_void);

/// Adds something to a queue.
///
/// # Safety
///
/// `add` must be a function that does this.
unsafe fn add(add: Add, item: &Item) {
    // SAFETY: the caller guarantees this. The pointers are only compared and passed on.
    unsafe {
        add(
            item.category,
            &item.center,
            FUNCTIONS[item.function],
            without_provenance(item.entity),
            item.surface,
            without_provenance(item.light),
        );
    }
}

fn vector(rng: &mut Rng, size: f64) -> Vec3 {
    [0; 3].map(|_| (rng.signed() * size) as f32)
}

fn random_items(rng: &mut Rng, count: usize, size: f64) -> Vec<Item> {
    let mut items: Vec<Item> = Vec::new();
    while items.len() < count {
        let mut item = Item {
            category: [0, 1, 1, 1, 1, 2][rng.below(6)],
            center: vector(rng, size),
            function: rng.below(3),
            entity: rng.below(3) * 8,
            light: rng.below(2) * 8,
            surface: rng.bits() as c_int,
        };
        // Often a whole object, whose surfaces can be drawn at once.
        let surfaces = match rng.below(40) {
            0 => [256, 257, 600][rng.below(3)],
            1..4 => 20,
            4..8 => 3,
            _ => 1,
        };
        for _ in 0..surfaces.min(count - items.len()) {
            items.push(item);
            item.surface = item.surface.wrapping_add(1);
            if rng.below(4) == 0 && surfaces < 100 {
                item.center = vector(rng, size);
            }
        }
    }
    items
}

/// Whether the farthest item has a distance. If not, C converts something that isn't a
/// number, and the result is undefined.
fn defined(items: &[Item], origin: Vec3, forward: Vec3, planar: bool, farthest: c_int) -> bool {
    let distance = |item: &Item| {
        let [x, y, z] = [0, 1, 2].map(|i| item.center[i] - origin[i]);
        if planar {
            x * forward[0] + y * forward[1] + z * forward[2]
        } else {
            x.abs().max(y.abs()).max(z.abs())
        }
    };
    farthest > 0 && items.iter().any(|item| distance(item) > 0.1)
}

#[test]
fn order_and_batches_match() {
    let _lock = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(61);
    let (mut calls, mut full, mut corrected, mut abandoned, mut skipped) = (0, 0, 0, 0, 0);
    for case in 0..12_000 {
        let size = [0.0, 1.0, 300.0, 5_000.0, 60_000.0][rng.below(5)];
        let layers = [-1, 0, 1, 2, 7, 64, 4_096, 32_768, 32_769, 100_000][rng.below(10)];
        let nearest = [0, 0, 0, 100, 32_768, 40_000, -5][rng.below(7)];
        let farthest = [32_768, 32_769, 1_000, 100, 40_000, 50_000, 0, -9][rng.below(8)];
        let planar = rng.below(2) as c_int;
        let origin = vector(&mut rng, size);
        let forward = vector(&mut rng, 1.0);
        let count = [0, 1, 10, 200, 1_024, 1_500, 5_000][rng.below(7)];
        let mut items = random_items(&mut rng, count, size);
        if rng.below(4) == 0 {
            // All at the same place.
            let center = vector(&mut rng, size);
            items.iter_mut().for_each(|item| item.center = center);
        }
        if !defined(&items, origin, forward, planar != 0, farthest) && !items.is_empty() {
            // Has to draw everything all the same.
            // SAFETY: as below.
            unsafe {
                oracle_set_view(&origin, &forward);
                oracle_set_sorting(planar, layers, nearest, farthest);
                R_MeshQueue_BeginScene();
                items
                    .iter()
                    .for_each(|item| add(R_MeshQueue_AddTransparent, item));
            }
            let calls = render(R_MeshQueue_RenderTransparent, None).0;
            let drawn: usize = calls.iter().map(|call| call.3.len()).sum();
            assert_eq!(drawn, items.len());
            skipped += 1;
            continue;
        }
        let limit = (rng.below(4) == 0).then(|| 1 + rng.below(6));
        // SAFETY: the pointers are only compared and passed on.
        let results = unsafe {
            oracle_set_view(&origin, &forward);
            // Drawing changes the settings if they make no sense.
            oracle_set_sorting(planar, layers, nearest, farthest);
            c_R_MeshQueue_BeginScene();
            items
                .iter()
                .for_each(|item| add(c_R_MeshQueue_AddTransparent, item));
            let c = render(c_R_MeshQueue_RenderTransparent, limit);
            oracle_set_sorting(planar, layers, nearest, farthest);
            R_MeshQueue_BeginScene();
            items
                .iter()
                .for_each(|item| add(R_MeshQueue_AddTransparent, item));
            [c, render(R_MeshQueue_RenderTransparent, limit)]
        };
        let [c, rust] = &results;
        let settings = [planar, layers, nearest, farthest];
        assert_eq!((rust.1, &rust.2), (c.1, &c.2), "case {case}: {settings:?}");
        let different = rust.0.iter().zip(&c.0).position(|(rust, c)| rust != c);
        assert_eq!(different, None, "case {case}: {settings:?}");
        assert_eq!(rust.0.len(), c.0.len(), "case {case}: {settings:?}");
        if !c.1 {
            let drawn: usize = c.0.iter().map(|call| call.3.len()).sum();
            assert_eq!(drawn, items.len());
            // Nothing is left for a second time.
            assert!(render(R_MeshQueue_RenderTransparent, None).0.is_empty());
        }
        calls += c.0.len();
        full += c.0.iter().filter(|call| call.3.len() == BATCH).count();
        corrected += usize::from(!c.2.is_empty());
        abandoned += usize::from(c.1);
    }
    assert!(calls > 400_000 && full > 1_000, "{calls} {full}");
    assert!(skipped < 6_000, "{skipped}");
    assert!(
        corrected > 1_000 && abandoned > 500,
        "{corrected} {abandoned}"
    );
}

/// In C, some of these depend on the compiler.
#[test]
fn strange_places_are_drawn_too() {
    let _lock = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    let places = [f32::NAN, f32::INFINITY, f32::MIN, 1e-30, 0.0, 1e30];
    for planar in [0, 1] {
        // SAFETY: as above.
        unsafe {
            oracle_set_view(&[0.0; 3], &[1.0, 0.0, 0.0]);
            oracle_set_sorting(planar, 4_096, 0, 32_768);
            R_MeshQueue_BeginScene();
            for (i, x) in places.into_iter().enumerate() {
                let number = i as c_int;
                R_MeshQueue_AddTransparent(1, &[x, 0.0, 0.0], draw::<0>, null(), number, null());
            }
        }
        let (calls, _, _) = render(R_MeshQueue_RenderTransparent, None);
        let mut surfaces = calls[0].3.clone();
        surfaces.sort_unstable();
        assert_eq!((calls.len(), surfaces), (1, vec![0, 1, 2, 3, 4, 5]));
    }
}
