//! The traces of `model_brush.c` against their Rust replacement. The results are compared
//! bit for bit.

use std::ffi::{c_int, c_void};
use std::mem::offset_of;
use std::ptr::{NonNull, null, null_mut};
use std::sync::{Mutex, MutexGuard, PoisonError};

use dp_ffi::collision::*;
use dp_ffi::model::{Bih, MapBrush, Model, Texture};
use dp_ffi::model_brush_trace::*;
use dp_geometry::bih::Node;
use dp_math::vector::Vec3;
use dp_oracle::collision::*;
use dp_oracle::model_brush_trace::*;
use dp_oracle::solids::{BRUSH, Options, Solids};
use dp_oracle::utf8lib::oracle_change_setting;
use dp_oracle::{Rng, console};

/// The settings are the same for all threads, so only one test runs at a time. All
/// settings have their default values at the start.
fn engine() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    let guard = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    // SAFETY: nothing else uses them now.
    unsafe {
        c_Collision_Init();
        Collision_Init();
        oracle_set_checks(0);
        oracle_trace_settings(1, 1);
    }
    guard
}

/// Changes a setting of both versions.
fn set(name: usize, value: c_int) {
    for setting in settings()[name] {
        // SAFETY: a setting, and nothing else uses it now.
        unsafe { oracle_change_setting(setting, value) };
    }
}
const NUDGE: usize = 0;
const LINE_AS_BOX: usize = 4;
const AXIAL: usize = 7;
const FULL_RECURSION: usize = 8;

fn random_settings(rng: &mut Rng) {
    set(NUDGE, rng.below(4) as c_int / 3);
    set(LINE_AS_BOX, rng.below(8) as c_int / 7);
    set(AXIAL, rng.below(4) as c_int / 3);
    set(FULL_RECURSION, rng.below(5) as c_int / 4);
    // SAFETY: nothing else uses them now.
    unsafe { oracle_trace_settings(rng.below(4).min(1) as c_int, rng.below(4).min(1) as c_int) };
}

#[test]
fn layouts_match() {
    let rust = [
        size_of::<Bih>(),
        offset_of!(Bih, leaf_count),
        offset_of!(Bih, leafs),
        offset_of!(Bih, node_count),
        offset_of!(Bih, nodes),
        offset_of!(Bih, root),
        offset_of!(Model, collision_tree),
        offset_of!(Model, render_tree),
        size_of::<MapBrush>(),
        offset_of!(MapBrush, brush),
        offset_of!(Model, brush.brush_count),
        offset_of!(Model, brush.brushes),
        offset_of!(Model, brush.collision_vertices),
        offset_of!(Model, brush.collision_elements),
        offset_of!(Model, texture_count),
        offset_of!(Model, texture_list),
        size_of::<Texture>(),
        offset_of!(Texture, contents),
        offset_of!(Texture, surface_flags),
    ];
    let mut c = [0; 32];
    // SAFETY: there is room for them.
    let count = unsafe { oracle_trace_layout(c.as_mut_ptr()) };
    assert_eq!(rust, c[..count]);
}

/// All of a trace. Which of the many NaNs a calculation gives isn't defined.
fn all(trace: &Trace) -> (Vec<u64>, Vec<i32>, [Surface; 2], [bool; 7], *mut c_void) {
    let double = |x: f64| if x.is_nan() { u64::MAX } else { x.to_bits() };
    let mut floats = vec![double(trace.fraction), double(trace.start_depth)];
    floats.extend(
        trace
            .end
            .iter()
            .chain(&trace.start_normal)
            .copied()
            .map(double),
    );
    floats.extend(trace.plane.normal.map(|x| double(x.into())));
    floats.push(double(trace.plane.dist.into()));
    (
        floats,
        vec![
            trace.solid_contents,
            trace.skipped_contents,
            trace.skipped_materials,
            trace.start_contents,
            trace.hit_contents,
            trace.hit_surface_flags,
        ],
        [trace.hit_texture, trace.start_texture],
        [
            trace.all_solid,
            trace.start_solid,
            trace.world_start_solid,
            trace.model_start_solid,
            trace.in_open,
            trace.in_water,
            trace.start_found,
        ],
        trace.entity.map_or(null_mut(), NonNull::as_ptr),
    )
}

/// How often a trace hit something, started inside, or did neither.
#[derive(Debug, Default)]
struct Outcomes([usize; 3]);

impl Outcomes {
    fn check(&self, name: &str, least: usize) {
        println!("{name}: {:?}", self.0);
        assert!(
            self.0.iter().all(|&count| count >= least),
            "{name} {self:?}"
        );
    }
}

/// Runs both versions. What was in the trace before only matters if there is no tree.
fn compare<F: Copy>(outcomes: &mut Outcomes, functions: [F; 2], run: impl Fn(F, *mut Trace)) {
    let mut before = Trace::new();
    before.fraction = 0.75;
    before.hit_contents = 77;
    let [c, rust] = functions.map(|function| {
        let mut trace = before;
        run(function, &mut trace);
        (trace, console())
    });
    outcomes.0[if c.0.start_contents != 0 {
        1
    } else if c.0.fraction < 1.0 {
        0
    } else {
        2
    }] += 1;
    assert_eq!((all(&c.0), c.1), (all(&rust.0), rust.1));
}

type TracePoint = unsafe extern "C" fn(
    *mut Model,
    *const c_void,
    *const c_void,
    *mut Trace,
    *const Vec3,
    c_int,
    c_int,
    c_int,
);
type TraceLine = unsafe extern "C" fn(
    *mut Model,
    *const c_void,
    *const c_void,
    *mut Trace,
    *const Vec3,
    *const Vec3,
    c_int,
    c_int,
    c_int,
);
type TraceBox = unsafe extern "C" fn(
    *mut Model,
    *const c_void,
    *const c_void,
    *mut Trace,
    *const Vec3,
    *const Vec3,
    *const Vec3,
    *const Vec3,
    c_int,
    c_int,
    c_int,
);
type TraceBrush = unsafe extern "C" fn(
    *mut Model,
    *const c_void,
    *const c_void,
    *mut Trace,
    *mut ColBrush,
    *mut ColBrush,
    c_int,
    c_int,
    c_int,
);
const POINT: [TracePoint; 2] = [c_Mod_CollisionBIH_TracePoint, Mod_CollisionBIH_TracePoint];
const POINT_MESH: [TracePoint; 2] = [
    c_Mod_CollisionBIH_TracePoint_Mesh,
    Mod_CollisionBIH_TracePoint_Mesh,
];
const LINE: [TraceLine; 2] = [c_Mod_CollisionBIH_TraceLine, Mod_CollisionBIH_TraceLine];
const SURFACES: [TraceLine; 2] = [
    c_Mod_CollisionBIH_TraceLineAgainstSurfaces,
    Mod_CollisionBIH_TraceLineAgainstSurfaces,
];
const BOX: [TraceBox; 2] = [c_Mod_CollisionBIH_TraceBox, Mod_CollisionBIH_TraceBox];
const BRUSHES: [TraceBrush; 2] = [c_Mod_CollisionBIH_TraceBrush, Mod_CollisionBIH_TraceBrush];
type Contents = unsafe extern "C" fn(*mut Model, c_int, *const Vec3) -> c_int;
const CONTENTS: [[Contents; 2]; 2] = [
    [
        c_Mod_CollisionBIH_PointSuperContents,
        Mod_CollisionBIH_PointSuperContents,
    ],
    [
        c_Mod_CollisionBIH_PointSuperContents_Mesh,
        Mod_CollisionBIH_PointSuperContents_Mesh,
    ],
];
type Sight =
    unsafe extern "C" fn(*mut Model, *const Vec3, *const Vec3, *const Vec3, *const Vec3) -> bool;
const SIGHT: [Sight; 2] = [
    c_Mod_CollisionBIH_TraceLineOfSight,
    Mod_CollisionBIH_TraceLineOfSight,
];

/// A box, or a point.
fn size(rng: &mut Rng) -> [Vec3; 2] {
    let x = [0.0, 2.0, 16.0, 40.0][rng.below(4)] * [1.0, 1.0 / 3.0][rng.below(2)];
    let z = x * 1.5;
    [[-x, -x, -z], [x, x, z * [1.0, 0.5][rng.below(2)]]]
}

/// A start and an end. They can be the same, along an axis, or not even numbers.
fn movement(rng: &mut Rng, size: f64) -> [Vec3; 2] {
    let mut point = |size: f64| [(); 3].map(|()| (rng.signed() * size) as f32);
    let (start, mut end, near) = (point(size), point(size), point(40.0));
    match rng.below(8) {
        0 => end = start,
        1 => {
            let axis = rng.below(3);
            end = start;
            end[axis] = -start[axis];
        }
        2 | 3 => end = std::array::from_fn(|i| start[i] + near[i]),
        4 => return [start, end].map(|x| x.map(f32::round)),
        _ => {}
    }
    let mut way = [start, end];
    if rng.below(200) == 0 {
        let odd = [f32::NAN, f32::INFINITY, -f32::INFINITY, 1e9, -1e20, -0.0];
        way[rng.below(2)][rng.below(3)] = odd[rng.below(6)];
    }
    if rng.below(100) == 0 {
        way = way.map(|x| x.map(|x| x * 1e8));
    }
    way
}

/// Contents that are solid, contents to skip, and materials to skip.
fn masks(rng: &mut Rng) -> [c_int; 3] {
    [
        [1, 3, 0x1000, 0x1003, 0][rng.below(5)],
        [0, 0, 2, 0x1000][rng.below(4)],
        [0, 0, 0x880][rng.below(3)],
    ]
}

/// A copy of a brush that owns what it points to, moved and perhaps turned a bit.
struct Owned {
    brush: ColBrush,
    faces: Vec<dp_collision::brush::Face<Surface>>,
    points: Vec<Vec3>,
    edges: Vec<Vec3>,
}

impl Owned {
    /// # Safety
    ///
    /// The brush must be complete.
    unsafe fn new(from: *const ColBrush, scale: f32, by: Vec3) -> Box<Self> {
        // SAFETY: the caller guarantees this.
        let mut copy = unsafe {
            let brush = *from;
            let list = |data: *const Vec3, count: c_int| {
                std::slice::from_raw_parts(data, count as usize).to_vec()
            };
            Box::new(Self {
                brush,
                faces: std::slice::from_raw_parts(brush.planes, brush.numplanes as usize).to_vec(),
                points: list(brush.points, brush.numpoints),
                edges: list(brush.edgedirs, brush.numedgedirs),
            })
        };
        let centre: Vec3 = std::array::from_fn(|i| (copy.brush.mins[i] + copy.brush.maxs[i]) * 0.5);
        let place = |p: Vec3| std::array::from_fn(|i| (p[i] - centre[i]) * scale + by[i]);
        copy.points.iter_mut().for_each(|p| *p = place(*p));
        for face in &mut copy.faces {
            let normal = face.plane.normal;
            let dot = |v: Vec3| normal[0] * v[0] + normal[1] * v[1] + normal[2] * v[2];
            face.plane.dist = (face.plane.dist - dot(centre)) * scale + dot(by);
        }
        let (mins, maxs) = dp_math::vector::bounds(copy.points[0], &copy.points);
        (copy.brush.mins, copy.brush.maxs) = (mins, maxs);
        copy.brush.planes = copy.faces.as_mut_ptr();
        copy.brush.points = copy.points.as_mut_ptr();
        copy.brush.edgedirs = copy.edges.as_mut_ptr();
        copy
    }
}

const NAMES: [&str; 5] = ["point", "line", "visible", "box", "brush"];

/// Traces everything in both versions. The last outcomes are for lines of sight, which are
/// blocked or not.
fn trace_all(rng: &mut Rng, solids: &mut Solids, size_of_world: f64, outcomes: &mut [Outcomes; 6]) {
    let brushes: Vec<_> = solids.brushes().collect();
    let model = solids.model();
    let [start, end] = movement(rng, size_of_world);
    let [solid, skipped, materials] = masks(rng);
    let none = null();
    // SAFETY: the model is complete, and so is the rest.
    compare(&mut outcomes[0], POINT, |f, trace| unsafe {
        f(model, none, none, trace, &start, solid, skipped, materials);
    });
    // SAFETY: as above.
    compare(&mut outcomes[1], LINE, |f, trace| unsafe {
        f(
            model, none, none, trace, &start, &end, solid, skipped, materials,
        );
    });
    // SAFETY: as above.
    compare(&mut outcomes[2], SURFACES, |f, trace| unsafe {
        f(
            model, none, none, trace, &start, &end, solid, skipped, materials,
        );
    });
    let [mins, maxs] = size(rng);
    // SAFETY: as above.
    compare(&mut outcomes[3], BOX, |f, trace| unsafe {
        f(
            model, none, none, trace, &start, &mins, &maxs, &end, solid, skipped, materials,
        );
    });
    if let Some(&brush) = brushes.get(rng.below(brushes.len() + 1)) {
        // Without a size, it is a point.
        let scale = [0.0, 0.3, 1.0][rng.below(3)];
        // SAFETY: a complete brush.
        let mut ends = [start, end].map(|at| unsafe { Owned::new(brush, scale, at) });
        let [a, b] = ends.each_mut().map(|end| &raw mut end.brush);
        // SAFETY: as above.
        compare(&mut outcomes[4], BRUSHES, |f, trace| unsafe {
            f(model, none, none, trace, a, b, solid, skipped, materials);
        });
    }
    // SAFETY: as above.
    unsafe {
        for functions in CONTENTS {
            let [c, rust] = functions.map(|f| f(model, 0, &start));
            assert_eq!(c, rust);
        }
        if (*model).collision_tree.nodes.is_null() {
            return;
        }
        // The origin is in some of the boxes.
        let (low, high) = (start.map(|x| x.min(20.0)), start.map(|x| x.max(-20.0)));
        let [c, rust] = SIGHT.map(|f| f(model, &start, &end, &low, &high));
        assert_eq!(c, rust);
        outcomes[5].0[usize::from(c)] += 1;
        // The end is in all of these.
        let (low, high) = (end.map(|x| x - 5.0), end.map(|x| x + 5.0));
        let [c, rust] = SIGHT.map(|f| f(model, &start, &end, &low, &high));
        assert_eq!(c, rust);
    }
}

#[test]
fn traces_match() {
    let _engine = engine();
    let mut rng = Rng(81);
    let mut outcomes: [Outcomes; 6] = Default::default();
    for round in 0..2000 {
        random_settings(&mut rng);
        let size = [60.0, 300.0, 1500.0][rng.below(3)];
        let mut count = |max: usize| [0, 1, rng.below(20), rng.below(max)][rng.below(4)];
        let options = Options {
            size,
            brushes: count(300),
            triangles: [count(200), count(400)],
            odd: round % 2 == 0,
        };
        let mut solids = Solids::new(&mut rng, &options);
        if round % 50 == 0 {
            solids.remove_trees();
        }
        for _ in 0..100 {
            trace_all(&mut rng, &mut solids, size * 1.2, &mut outcomes);
        }
    }
    for (outcomes, name) in outcomes.iter().zip(NAMES) {
        match name {
            // Points don't hit anything, and nothing visible has an inside.
            "point" | "visible" => println!("{name}: {:?}", outcomes.0),
            _ => outcomes.check(name, 5000),
        }
    }
    assert!(outcomes[0].0[1] > 5000 && outcomes[2].0[0] > 5000);
    println!("blocked and free views: {:?}", outcomes[5].0);
    assert!(outcomes[5].0[0] > 5000 && outcomes[5].0[1] > 5000);
}

#[test]
fn deep_trees_run_out_of_space() {
    let _engine = engine();
    let mut rng = Rng(82);
    let mut outcomes: [Outcomes; 6] = Default::default();
    let options = Options {
        size: 900.0,
        brushes: 1200,
        triangles: [0, 0],
        odd: true,
    };
    let everywhere = |kind, data| Node {
        kind,
        mins: [-1e30; 3],
        maxs: [1e30; 3],
        data,
    };
    let [low, high] = [-1e30_f32, 1e30].map(|x| x.to_bits() as i32);
    for depth in [900, 1021, 1022, 1023, 1024, 1100, 1190] {
        let mut solids = Solids::new(&mut rng, &options);
        assert!(solids.leafs().iter().all(|leaf| leaf.kind == BRUSH));
        // Each node has a list with one brush on one side, and everything else on the other.
        // With `few`, only the deep ones have different brushes, so that these are hit often.
        for (deep_side, few) in [(0, false), (1, false), (0, true), (1, true)] {
            let first = if few { 1015 } else { 0 };
            let mut nodes = Vec::new();
            for i in 0..depth {
                let mut data = [-1; 8];
                data[deep_side] = i * 2 + 2;
                data[1 - deep_side] = i * 2 + 1;
                (data[2], data[3]) = (low, high);
                nodes.push(everywhere(rng.below(3) as i32, data));
                nodes.push(everywhere(
                    Node::LIST,
                    [(i - first).max(0), -1, -1, -1, -1, -1, -1, -1],
                ));
            }
            nodes.push(everywhere(
                Node::LIST,
                [depth - first.min(depth), 1, 2, 3, 4, 5, 6, 7],
            ));
            solids.set_tree(nodes);
            for _ in 0..60 {
                trace_all(&mut rng, &mut solids, 900.0, &mut outcomes);
            }
        }
    }
    println!("{outcomes:?}");
    assert!(outcomes[1..].iter().all(|outcomes| outcomes.0[0] > 200) && outcomes[0].0[1] > 50);
}

#[test]
fn empty_models_match() {
    let _engine = engine();
    let mut rng = Rng(83);
    let options = Options {
        size: 60.0,
        brushes: 0,
        triangles: [0, 0],
        odd: false,
    };
    let mut solids = Solids::new(&mut rng, &options);
    let model = solids.model();
    let mut outcomes = Outcomes::default();
    let (start, end) = ([1.0, 2.0, 3.0], [4.0, 5.0, 6.0]);
    for functions in [LINE, SURFACES] {
        // SAFETY: a model without anything in it.
        compare(&mut outcomes, functions, |f, trace| unsafe {
            f(model, null(), null(), trace, &start, &end, 1, 2, 3);
            assert_eq!((*trace).hit_contents, 77);
        });
    }
    // SAFETY: as above.
    compare(&mut outcomes, POINT_MESH, |f, trace| unsafe {
        f(model, null(), null(), trace, &start, 1, 2, 3);
        assert_eq!((*trace).skipped_materials, 3);
    });
}
