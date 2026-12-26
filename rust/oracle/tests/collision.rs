//! `collision.c` against its Rust replacement. Traces are compared bit for bit.

use std::cell::{Cell, RefCell};
use std::ffi::{CStr, c_char, c_int, c_void};
use std::mem::{offset_of, zeroed};
use std::ptr::{NonNull, null, null_mut};
use std::sync::{Mutex, MutexGuard, PoisonError};

use dp_collision::brush::{BoxShape, Face};
use dp_ffi::collision::*;
use dp_ffi::model::{Model, Texture};
use dp_geometry::polygon::Plane;
use dp_math::matrix::Matrix;
use dp_math::vector::{Vec3, normalize_once};
use dp_oracle::portals::oracle_model_size;
use dp_oracle::utf8lib::{oracle_change_setting, oracle_same_setting};
use dp_oracle::{Rng, collision::*};

unsafe extern "C" {
    fn oracle_console(length: *mut usize) -> *const c_char;
    fn oracle_pool() -> *mut c_void;
}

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
const CACHE: usize = 5;
const SLOPED: usize = 6;
const AXIAL: usize = 7;

#[test]
fn layouts_and_settings_match() {
    let _engine = engine();
    let shape = offset_of!(ColBoxBrush, shape);
    let rust = [
        size_of::<Trace>(),
        offset_of!(Trace, all_solid),
        offset_of!(Trace, start_solid),
        offset_of!(Trace, world_start_solid),
        offset_of!(Trace, model_start_solid),
        offset_of!(Trace, in_open),
        offset_of!(Trace, in_water),
        offset_of!(Trace, fraction),
        offset_of!(Trace, end),
        offset_of!(Trace, plane),
        offset_of!(Trace, entity),
        offset_of!(Trace, solid_contents),
        offset_of!(Trace, skipped_contents),
        offset_of!(Trace, skipped_materials),
        offset_of!(Trace, start_contents),
        offset_of!(Trace, hit_contents),
        offset_of!(Trace, hit_surface_flags),
        offset_of!(Trace, hit_texture),
        offset_of!(Trace, start_found),
        offset_of!(Trace, start_depth),
        offset_of!(Trace, start_normal),
        offset_of!(Trace, start_texture),
        size_of::<Face<Surface>>(),
        offset_of!(Face<Surface>, texture),
        offset_of!(Face<Surface>, surface_flags),
        offset_of!(Face<Surface>, plane),
        size_of::<ColBrush>(),
        offset_of!(ColBrush, mins),
        offset_of!(ColBrush, maxs),
        offset_of!(ColBrush, markframe),
        offset_of!(ColBrush, supercontents),
        offset_of!(ColBrush, numplanes),
        offset_of!(ColBrush, planes),
        offset_of!(ColBrush, numedgedirs),
        offset_of!(ColBrush, edgedirs),
        offset_of!(ColBrush, numpoints),
        offset_of!(ColBrush, points),
        offset_of!(ColBrush, numtriangles),
        offset_of!(ColBrush, elements),
        offset_of!(ColBrush, texture),
        offset_of!(ColBrush, q3surfaceflags),
        offset_of!(ColBrush, isaabb),
        offset_of!(ColBrush, hasaabbplanes),
        size_of::<ColBoxBrush>(),
        shape + offset_of!(BoxShape<Surface>, points),
        shape + offset_of!(BoxShape<Surface>, edges),
        shape + offset_of!(BoxShape<Surface>, faces),
        offset_of!(ColBoxBrush, brush),
        offset_of!(Texture, material),
        offset_of!(Model, trace_box),
        offset_of!(Model, trace_brush),
        offset_of!(Model, trace_line),
        offset_of!(Model, trace_point),
        offset_of!(Model, trace_visible),
    ];
    let mut c = [0; 64];
    // SAFETY: there is room for them.
    let count = unsafe { oracle_collision_layout(c.as_mut_ptr()) };
    assert_eq!(rust, c[..count]);
    for [c, rust] in settings() {
        // SAFETY: both are settings.
        assert!(unsafe { oracle_same_setting(c, rust) });
    }
}

/// Textures with all combinations of two material bits.
struct Textures([Texture; 4]);

impl Textures {
    fn new() -> Box<Self> {
        // SAFETY: all zeros are valid.
        let mut textures: Box<Self> = Box::new(unsafe { zeroed() });
        for (i, texture) in textures.0.iter_mut().enumerate() {
            texture.material = i as c_int;
        }
        textures
    }

    fn pick(&self, rng: &mut Rng) -> Surface {
        self.0.get(rng.below(5)).map(NonNull::from)
    }
}

fn direction(rng: &mut Rng) -> Vec3 {
    loop {
        let mut v = [(); 3].map(|()| rng.signed() as f32);
        match rng.below(3) {
            0 => v = v.map(|x| (x * 1.5).round()),
            1 => v[rng.below(3)] = 0.0,
            _ => {}
        }
        if v != [0.0; 3] {
            return normalize_once(v);
        }
    }
}

fn point(rng: &mut Rng, size: f64) -> Vec3 {
    let snap = rng.below(3) == 0;
    [(); 3].map(|()| {
        let x = rng.signed() * size;
        (if snap { x.round() } else { x }) as f32
    })
}

/// Planes around the origin, usually with the six of a box first.
fn planes(rng: &mut Rng, textures: &Textures) -> Vec<Face<Surface>> {
    let mut planes = Vec::new();
    let mut add = |rng: &mut Rng, normal: Vec3, dist: f32| {
        planes.push(Face {
            texture: textures.pick(rng),
            surface_flags: rng.below(99) as i32,
            plane: Plane { normal, dist },
        });
    };
    let size = [8.0, 64.0, 1000.0][rng.below(3)];
    let dist = |rng: &mut Rng| ((rng.signed() + 1.2) * size) as f32;
    if rng.below(8) > 0 {
        for i in 0..6 {
            let mut normal = [0.0; 3];
            normal[i / 2] = if i % 2 == 0 { 1.0 } else { -1.0 };
            let dist = dist(rng);
            add(rng, normal, dist);
        }
    }
    let more = match rng.below(20) {
        0 => rng.below(280),
        1..8 => 0,
        _ => rng.below(12),
    };
    for _ in 0..more {
        let normal = direction(rng);
        let dist = dist(rng);
        add(rng, normal, dist);
    }
    if rng.below(4) == 0 && !planes.is_empty() {
        planes.remove(rng.below(planes.len()));
    }
    planes
}

const NEW_BRUSH: [NewBrush; 2] = [c_Collision_NewBrushFromPlanes, Collision_NewBrushFromPlanes];
type NewBrush = unsafe extern "C" fn(
    *mut c_void,
    c_int,
    *const Face<Surface>,
    c_int,
    c_int,
    Surface,
    c_int,
) -> *mut ColBrush;

fn bits<const N: usize>(v: [f32; N]) -> [u32; N] {
    v.map(f32::to_bits)
}

type Contents = (Vec<c_int>, Vec<Surface>, Vec<u32>);

/// Everything in a brush, except its box.
fn contents(brush: &ColBrush) -> Contents {
    let mut numbers = vec![
        brush.markframe,
        brush.supercontents,
        brush.numplanes,
        brush.numedgedirs,
        brush.numpoints,
        brush.numtriangles,
        brush.q3surfaceflags,
        brush.isaabb,
        brush.hasaabbplanes,
    ];
    let mut textures = vec![brush.texture];
    let mut floats = Vec::new();
    for i in 0..brush.numplanes as usize {
        // SAFETY: the brush is complete.
        let face = unsafe { &*brush.planes.add(i) };
        numbers.push(face.surface_flags);
        textures.push(face.texture);
        floats.extend(bits(face.plane.normal));
        floats.push(face.plane.dist.to_bits());
    }
    for (list, count) in [
        (brush.points, brush.numpoints),
        (brush.edgedirs, brush.numedgedirs),
    ] {
        for i in 0..count as usize {
            // SAFETY: as above.
            floats.extend(bits(unsafe { *list.add(i) }));
        }
    }
    for i in 0..brush.numtriangles as usize * 3 {
        // SAFETY: as above.
        numbers.push(unsafe { *brush.elements.add(i) });
    }
    (numbers, textures, floats)
}

/// Makes a brush with both versions, and compares them. Returns whether there is one, and what was
/// printed.
fn compare_brushes(planes: &[Face<Surface>], texture: Surface, flags: c_int) -> (bool, String) {
    let [c, rust] = NEW_BRUSH.map(|function| {
        // SAFETY: the planes are there, and the pool can be anything.
        let brush = unsafe {
            function(
                oracle_pool(),
                planes.len() as c_int,
                planes.as_ptr(),
                flags,
                flags + 1,
                texture,
                flags % 2,
            )
        };
        let text = console();
        // SAFETY: null or a brush.
        let brush = unsafe { brush.as_ref() };
        (
            brush.map(|brush| {
                // Without corners, C may read beyond the brush for the box.
                let boxed = brush.numpoints > 0;
                let corners = boxed.then(|| [brush.mins, brush.maxs].map(bits));
                (contents(brush), corners)
            }),
            text,
        )
    });
    assert_eq!(rust, c, "{} planes", planes.len());
    (c.0.is_some(), c.1)
}

#[test]
fn brushes_match() {
    let _engine = engine();
    let mut rng = Rng(71);
    let textures = Textures::new();
    let (mut made, mut failed, mut odd) = (0, 0, 0);
    for _ in 0..20_000 {
        let planes = planes(&mut rng, &textures);
        let (texture, flags) = (textures.pick(&mut rng), rng.below(9) as c_int);
        let (is_made, text) = compare_brushes(&planes, texture, flags);
        made += usize::from(is_made);
        failed += usize::from(!is_made);
        odd += usize::from(!text.is_empty());
    }
    println!("{made} made, {failed} failed, {odd} with messages");
    assert!(made > 10_000 && failed > 100 && odd > 100);
}

/// Columns with ever more sides, until there is no space for them.
#[test]
fn columns_match() {
    let _engine = engine();
    let mut rng = Rng(72);
    let textures = Textures::new();
    let mut most = 0;
    for sides in 3..130 {
        let mut planes: Vec<_> = (0..sides)
            .map(|i| {
                let angle = i as f32 * std::f32::consts::TAU / sides as f32;
                ([angle.cos(), angle.sin(), 0.0], 100.0)
            })
            .collect();
        planes.extend([([0.0, 0.0, 1.0], 50.0), ([0.0, 0.0, -1.0], 50.0)]);
        let planes: Vec<_> = planes
            .into_iter()
            .map(|(normal, dist)| Face {
                texture: textures.pick(&mut rng),
                surface_flags: 0,
                plane: Plane { normal, dist },
            })
            .collect();
        let (is_made, text) = compare_brushes(&planes, textures.pick(&mut rng), 1);
        if is_made {
            most = sides;
        } else {
            assert!(text.contains("too many"), "{text}");
        }
    }
    assert_eq!(most, 22);
}

#[test]
fn boxes_match() {
    let _engine = engine();
    let mut rng = Rng(72);
    let textures = Textures::new();
    for _ in 0..2000 {
        let mins = point(&mut rng, 100.0);
        let size = point(&mut rng, 40.0).map(f32::abs);
        let maxs = match rng.below(3) {
            0 => mins,
            _ => std::array::from_fn(|i| mins[i] + size[i]),
        };
        let texture = textures.pick(&mut rng);
        let functions: [unsafe extern "C" fn(_, _, _, _, _, _); 2] =
            [c_Collision_BrushForBox, Collision_BrushForBox];
        let [c, rust] = functions.map(|function| {
            // SAFETY: all zeros are valid, and there is room for the result.
            unsafe {
                let mut out: ColBoxBrush = zeroed();
                function(&mut out, &mins, &maxs, 3, 4, texture);
                let shape = (out.shape.points.map(bits), out.shape.edges.map(bits));
                let around = [out.brush.mins, out.brush.maxs].map(bits);
                (contents(&out.brush), shape, around)
            }
        });
        assert_eq!(c, rust);
    }
}

/// A brush that owns what it points to.
struct Owned {
    brush: ColBrush,
    faces: Vec<Face<Surface>>,
    _points: Vec<Vec3>,
    edges: Vec<Vec3>,
}

impl Owned {
    fn new(from: &ColBrush, change: impl Fn(Vec3) -> Vec3) -> Self {
        let mut brush = *from;
        let (mut planes, mut points, mut edges) = {
            fn list<T: Copy>(data: *const T, count: c_int) -> Vec<T> {
                // SAFETY: the brush is complete.
                (0..count as usize)
                    .map(|i| unsafe { *data.add(i) })
                    .collect()
            }
            (
                list(from.planes, from.numplanes),
                list(from.points, from.numpoints),
                list(from.edgedirs, from.numedgedirs),
            )
        };
        points.iter_mut().for_each(|p| *p = change(*p));
        brush.planes = planes.as_mut_ptr();
        brush.points = points.as_mut_ptr();
        brush.edgedirs = edges.as_mut_ptr();
        Self {
            brush,
            faces: planes,
            _points: points,
            edges,
        }
    }
}

/// Convex brushes of all kinds around the origin.
fn some_brush(rng: &mut Rng, textures: &Textures) -> Owned {
    loop {
        let has_boxfaces = rng.below(2) as c_int;
        let brush = if rng.below(3) == 0 {
            let size = point(rng, 30.0).map(f32::abs);
            // SAFETY: all zeros are valid, and there is room for the result.
            unsafe {
                let mut out: ColBoxBrush = zeroed();
                let texture = textures.pick(rng);
                c_Collision_BrushForBox(&mut out, &size.map(|x| -x), &size, 1, 5, texture);
                out.brush.hasaabbplanes = has_boxfaces;
                Owned::new(&out.brush, |p| p)
            }
        } else {
            let planes = planes(rng, textures);
            // SAFETY: the planes are there, and the pool can be anything.
            let brush = unsafe {
                c_Collision_NewBrushFromPlanes(
                    oracle_pool(),
                    planes.len() as c_int,
                    planes.as_ptr(),
                    1 << rng.below(3),
                    rng.below(9) as c_int,
                    textures.pick(rng),
                    has_boxfaces,
                )
                .as_ref()
            };
            console();
            let Some(brush) = brush else { continue };
            if brush.numplanes > 40 {
                continue;
            }
            let mut owned = Owned::new(brush, |p| p);
            // Real directions as well as those that were overwritten.
            if rng.below(2) == 0 {
                for edge in &mut owned.edges {
                    *edge = direction(rng);
                }
            }
            owned
        };
        return brush;
    }
}

fn some_trace(rng: &mut Rng) -> Trace {
    let mut trace = Trace::new();
    trace.solid_contents = [7, rng.below(8) as i32][rng.below(2)];
    trace.skipped_contents = [0, 0, 0, 1 << rng.below(3)][rng.below(4)];
    trace.skipped_materials = [0, 0, rng.below(4) as i32][rng.below(3)];
    if rng.below(4) == 0 {
        trace.fraction = (rng.signed() + 1.0) / 2.0;
        trace.start_depth = -rng.signed().abs() * 5.0;
    }
    trace
}

/// All of a trace.
fn all(trace: &Trace) -> (Vec<u64>, Vec<i32>, [Surface; 2], [bool; 7], *mut c_void) {
    let mut floats = vec![trace.fraction.to_bits(), trace.start_depth.to_bits()];
    floats.extend(
        trace
            .end
            .iter()
            .chain(&trace.start_normal)
            .map(|x| x.to_bits()),
    );
    floats.extend(bits(trace.plane.normal).map(u64::from));
    floats.push(trace.plane.dist.to_bits().into());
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
    fn add(&mut self, before: &Trace, after: &Trace) {
        self.0[if after.start_contents != before.start_contents {
            1
        } else if after.fraction < before.fraction {
            0
        } else {
            2
        }] += 1;
    }

    fn check(&self, name: &str, least: usize) {
        println!("{name}: {:?}", self.0);
        assert!(
            self.0.iter().all(|&count| count >= least),
            "{name} {self:?}"
        );
    }
}

/// Runs both versions on copies of a trace.
fn compare<F: Copy>(
    outcomes: &mut Outcomes,
    before: Trace,
    functions: [F; 2],
    run: impl Fn(F, &mut Trace),
) {
    let [c, rust] = functions.map(|function| {
        let mut trace = before;
        run(function, &mut trace);
        (trace, console())
    });
    outcomes.add(&before, &c.0);
    assert_eq!((all(&c.0), c.1), (all(&rust.0), rust.1));
}

type TraceBrush = unsafe extern "C" fn(
    *mut Trace,
    *const ColBrush,
    *const ColBrush,
    *const ColBrush,
    *const ColBrush,
);
const TRACE_BRUSH: [TraceBrush; 2] = [
    c_Collision_TraceBrushBrushFloat,
    Collision_TraceBrushBrushFloat,
];
type TraceLine =
    unsafe extern "C" fn(*mut Trace, *const Vec3, *const Vec3, *const ColBrush, *const ColBrush);
const TRACE_LINE: [TraceLine; 2] = [
    c_Collision_TraceLineBrushFloat,
    Collision_TraceLineBrushFloat,
];

/// A start and an end, near the origin or on opposite sides of it.
fn movement(rng: &mut Rng) -> [Vec3; 2] {
    let size = [20.0, 100.0, 900.0][rng.below(3)];
    let start = point(rng, size);
    let end = match rng.below(4) {
        0 => start,
        1 => start.map(|x| -x),
        _ => point(rng, size),
    };
    [start, end]
}

fn moved(brush: &ColBrush, by: Vec3) -> Owned {
    let mut moved = Owned::new(brush, |p| std::array::from_fn(|i| p[i] + by[i]));
    for face in &mut moved.faces {
        let [x, y, z] = face.plane.normal;
        face.plane.dist += x * by[0] + y * by[1] + z * by[2];
    }
    moved
}

fn random_settings(rng: &mut Rng) {
    set(NUDGE, rng.below(4) as c_int / 3);
    set(LINE_AS_BOX, rng.below(6) as c_int / 5);
    set(SLOPED, rng.below(3) as c_int / 2);
    set(AXIAL, rng.below(2) as c_int);
    // SAFETY: nothing else uses it now.
    unsafe { oracle_set_checks(rng.below(2) as c_int) };
}

#[test]
fn traces_against_brushes_match() {
    let _engine = engine();
    let mut rng = Rng(73);
    let textures = Textures::new();
    let mut outcomes = [(); 4].map(|()| Outcomes::default());
    for round in 0..60_000 {
        if round % 100 == 0 {
            random_settings(&mut rng);
        }
        let other = some_brush(&mut rng, &textures);
        let moving = some_brush(&mut rng, &textures);
        let [from, to] = movement(&mut rng);
        let (start, end) = (moved(&moving.brush, from), moved(&moving.brush, to));
        let shift = point(&mut rng, 5.0);
        let later = moved(&other.brush, shift);
        let before = some_trace(&mut rng);

        let still = &other.brush;
        for (i, other_end) in [still, &later.brush].into_iter().enumerate() {
            // SAFETY: all brushes are complete.
            compare(&mut outcomes[i], before, TRACE_BRUSH, |f, trace| unsafe {
                f(trace, &start.brush, &end.brush, still, other_end)
            });
            compare(&mut outcomes[2], before, TRACE_LINE, |f, trace| {
                // SAFETY: as above.
                unsafe { f(trace, &from, &to, still, other_end) }
            });
        }
        let functions: [unsafe extern "C" fn(_, _, _); 2] = [
            c_Collision_TracePointBrushFloat,
            Collision_TracePointBrushFloat,
        ];
        // SAFETY: as above.
        compare(&mut outcomes[3], before, functions, |f, trace| unsafe {
            f(trace, &from, still)
        });
    }
    outcomes[0].check("brush against brush", 1000);
    outcomes[1].check("brush against moving brush", 1000);
    outcomes[2].check("line against brush", 1000);
    println!("point in brush: {:?}", outcomes[3]);
    assert!(outcomes[3].0[1] > 1000 && outcomes[3].0[2] > 1000);
}

/// A box that is so small that it becomes a point when it is far away.
#[test]
fn boxes_that_turn_into_points_match() {
    let _engine = engine();
    let mut rng = Rng(74);
    let textures = Textures::new();
    let mut outcomes = Outcomes::default();
    for _ in 0..5000 {
        let other = some_brush(&mut rng, &textures);
        let sizes = [0.0, 0.001].map(|size| size * (1 + rng.below(2)) as f32);
        let ends = movement(&mut rng).map(|p| p.map(|x| x * 100.0));
        let [start, end] = ends.map(|p| {
            // SAFETY: all zeros are valid, and there is room for the result.
            let mut out: Box<ColBoxBrush> = Box::new(unsafe { zeroed() });
            let maxs = std::array::from_fn(|i| p[i] + sizes[i % 2]);
            // SAFETY: as above.
            unsafe { c_Collision_BrushForBox(&mut *out, &p, &maxs, 0, 0, None) };
            out
        });
        let before = some_trace(&mut rng);
        // SAFETY: all brushes are complete.
        compare(&mut outcomes, before, TRACE_BRUSH, |f, trace| unsafe {
            f(trace, &start.brush, &end.brush, &other.brush, &other.brush)
        });
    }
    outcomes.check("small box", 10);
}

/// A sheet of triangles in random directions, some without an area.
struct Mesh {
    vertices: Vec<Vec3>,
    triangles: Vec<[c_int; 3]>,
    boxes: Vec<[Vec3; 2]>,
    group: usize,
}

fn mesh(rng: &mut Rng) -> Mesh {
    // On a coarse grid, many triangles have the same angle to two axes.
    let coarse = rng.below(3) == 0;
    let vertices: Vec<_> = (0..3 + rng.below(20))
        .map(|_| match coarse {
            true => point(rng, 2.5).map(|x| x.round() * 16.0),
            false => point(rng, 60.0),
        })
        .collect();
    let mut number = || rng.below(vertices.len()) as c_int;
    let count = 1 + number() as usize;
    let triangles: Vec<_> = (0..count).map(|_| [number(), number(), number()]).collect();
    let group = 1 + rng.below(4);
    let boxes = triangles
        .chunks(group)
        .map(|group| {
            let corners: Vec<_> = group
                .iter()
                .flatten()
                .map(|&i| vertices[i as usize])
                .collect();
            let (mins, maxs) = dp_math::vector::bounds(corners[0], &corners);
            [mins, maxs]
        })
        .collect();
    Mesh {
        vertices,
        triangles,
        boxes,
        group,
    }
}

#[test]
fn traces_against_triangles_match() {
    let _engine = engine();
    let mut rng = Rng(75);
    let textures = Textures::new();
    let mut outcomes = [(); 4].map(|()| Outcomes::default());
    for round in 0..40_000 {
        if round % 100 == 0 {
            random_settings(&mut rng);
        }
        let mesh = mesh(&mut rng);
        let moving = some_brush(&mut rng, &textures);
        let [from, to] = movement(&mut rng);
        let (start, end) = (moved(&moving.brush, from), moved(&moving.brush, to));
        let before = some_trace(&mut rng);
        let contents = 1 << rng.below(3);
        // C needs a texture for these.
        let texture = Some(NonNull::from(&textures.0[rng.below(4)]));

        let corners = mesh.triangles[0].map(|i| mesh.vertices[i as usize]);
        let [a, b, c] = &corners;
        let functions: [unsafe extern "C" fn(_, _, _, _, _, _, _, _, _); 2] = [
            c_Collision_TraceLineTriangleFloat,
            Collision_TraceLineTriangleFloat,
        ];
        // SAFETY: everything is complete.
        compare(&mut outcomes[0], before, functions, |f, trace| unsafe {
            f(trace, &from, &to, a, b, c, contents, 5, texture)
        });
        let functions: [unsafe extern "C" fn(_, _, _, _, _, _, _, _, _); 2] = [
            c_Collision_TraceBrushTriangleFloat,
            Collision_TraceBrushTriangleFloat,
        ];
        // SAFETY: as above.
        compare(&mut outcomes[1], before, functions, |f, trace| unsafe {
            f(
                trace,
                &start.brush,
                &end.brush,
                a,
                b,
                c,
                contents,
                5,
                texture,
            )
        });

        let near = dp_math::vector::bounds(from, &[to]);
        let (mins, maxs) = (near.0.map(|x| x - 9.0), near.1.map(|x| x + 9.0));
        let count = mesh.triangles.len() as c_int;
        for stride in [mesh.group as c_int, 0, -1] {
            type Line = unsafe extern "C" fn(
                *mut Trace,
                *const Vec3,
                *const Vec3,
                c_int,
                *const [c_int; 3],
                *const Vec3,
                c_int,
                *const [Vec3; 2],
                c_int,
                c_int,
                Surface,
                *const Vec3,
                *const Vec3,
            );
            let functions: [Line; 2] = [
                c_Collision_TraceLineTriangleMeshFloat,
                Collision_TraceLineTriangleMeshFloat,
            ];
            // SAFETY: as above.
            compare(&mut outcomes[2], before, functions, |f, trace| unsafe {
                f(
                    trace,
                    &from,
                    &to,
                    count,
                    mesh.triangles.as_ptr(),
                    mesh.vertices.as_ptr(),
                    stride,
                    mesh.boxes.as_ptr(),
                    contents,
                    5,
                    texture,
                    &mins,
                    &maxs,
                )
            });
            type Brush = unsafe extern "C" fn(
                *mut Trace,
                *const ColBrush,
                *const ColBrush,
                c_int,
                *const [c_int; 3],
                *const Vec3,
                c_int,
                *const [Vec3; 2],
                c_int,
                c_int,
                Surface,
                *const Vec3,
                *const Vec3,
            );
            let functions: [Brush; 2] = [
                c_Collision_TraceBrushTriangleMeshFloat,
                Collision_TraceBrushTriangleMeshFloat,
            ];
            // SAFETY: as above.
            compare(&mut outcomes[3], before, functions, |f, trace| unsafe {
                f(
                    trace,
                    &start.brush,
                    &end.brush,
                    count,
                    mesh.triangles.as_ptr(),
                    mesh.vertices.as_ptr(),
                    stride,
                    mesh.boxes.as_ptr(),
                    contents,
                    5,
                    texture,
                    &mins,
                    &maxs,
                )
            });
        }
    }
    println!("line against triangle: {:?}", outcomes[0]);
    println!("line against mesh: {:?}", outcomes[2]);
    assert!(outcomes[0].0[0] > 300 && outcomes[2].0[0] > 1000);
    outcomes[1].check("brush against triangle", 1000);
    outcomes[3].check("brush against mesh", 1000);
}

thread_local! {
    /// The only brush in the model.
    static WORLD: Cell<*const ColBrush> = const { Cell::new(null()) };
    /// What the model's functions were called with.
    static CALLS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

fn note(call: String) {
    CALLS.with_borrow_mut(|calls| calls.push(call));
}

/// Like the engine's functions, sets what to look for first.
unsafe fn prepare<'a>(trace: *mut c_void, masks: [c_int; 3]) -> &'a mut Trace {
    // SAFETY: the caller passes a trace.
    let trace = unsafe { &mut *trace.cast::<Trace>() };
    *trace = Trace::new();
    [
        trace.solid_contents,
        trace.skipped_contents,
        trace.skipped_materials,
    ] = masks;
    trace
}

unsafe extern "C" fn trace_box(
    _: *mut Model,
    frames: *const c_void,
    skeleton: *const c_void,
    trace: *mut c_void,
    start: *const Vec3,
    mins: *const Vec3,
    maxs: *const Vec3,
    end: *const Vec3,
    solid: c_int,
    skip: c_int,
    skip_materials: c_int,
) {
    // SAFETY: called with a complete trace, and points.
    unsafe {
        note(format!(
            "box {frames:?} {skeleton:?} {:?}",
            [*start, *mins, *maxs, *end].map(bits)
        ));
        let trace = prepare(trace, [solid, skip, skip_materials]);
        let mut brushes: [ColBoxBrush; 2] = zeroed();
        for (brush, at) in brushes.iter_mut().zip([*start, *end]) {
            let [mins, maxs] =
                [*mins, *maxs].map(|corner| std::array::from_fn(|i| corner[i] + at[i]));
            c_Collision_BrushForBox(brush, &mins, &maxs, 0, 0, None);
        }
        let world = WORLD.get();
        let [start, end] = &brushes;
        c_Collision_TraceBrushBrushFloat(trace, &start.brush, &end.brush, world, world);
    }
}

unsafe extern "C" fn trace_brush(
    _: *mut Model,
    frames: *const c_void,
    skeleton: *const c_void,
    trace: *mut c_void,
    start: *mut c_void,
    end: *mut c_void,
    solid: c_int,
    skip: c_int,
    skip_materials: c_int,
) {
    let [start, end]: [*const ColBrush; 2] = [start, end].map(|brush| brush.cast_const().cast());
    // SAFETY: called with a complete trace and brushes.
    unsafe {
        for brush in [start, end] {
            let around = [(*brush).mins, (*brush).maxs].map(bits);
            note(format!(
                "brush {frames:?} {skeleton:?} {:?} {around:?}",
                contents(&*brush)
            ));
        }
        let trace = prepare(trace, [solid, skip, skip_materials]);
        let world = WORLD.get();
        c_Collision_TraceBrushBrushFloat(trace, start, end, world, world);
    }
}

unsafe fn line(
    name: &str,
    data: [*const c_void; 2],
    trace: *mut c_void,
    ends: [*const Vec3; 2],
    masks: [c_int; 3],
) {
    // SAFETY: called with a complete trace, and points.
    unsafe {
        let [start, end] = ends.map(|p| *p);
        note(format!("{name} {data:?} {:?}", [start, end].map(bits)));
        let trace = prepare(trace, masks);
        c_Collision_TraceLineBrushFloat(trace, &start, &end, WORLD.get(), WORLD.get());
    }
}

unsafe extern "C" fn trace_line(
    _: *mut Model,
    frames: *const c_void,
    skeleton: *const c_void,
    trace: *mut c_void,
    start: *const Vec3,
    end: *const Vec3,
    solid: c_int,
    skip: c_int,
    materials: c_int,
) {
    let masks = [solid, skip, materials];
    // SAFETY: passes on what it gets.
    unsafe { line("line", [frames, skeleton], trace, [start, end], masks) };
}

unsafe extern "C" fn trace_visible(
    _: *mut Model,
    frames: *const c_void,
    skeleton: *const c_void,
    trace: *mut c_void,
    start: *const Vec3,
    end: *const Vec3,
    solid: c_int,
    skip: c_int,
    materials: c_int,
) {
    let masks = [solid, skip, materials];
    // SAFETY: passes on what it gets.
    unsafe { line("visible", [frames, skeleton], trace, [start, end], masks) };
}

unsafe extern "C" fn trace_point(
    _: *mut Model,
    frames: *const c_void,
    skeleton: *const c_void,
    trace: *mut c_void,
    start: *const Vec3,
    solid: c_int,
    skip: c_int,
    materials: c_int,
) {
    // SAFETY: called with a complete trace, and a point.
    unsafe {
        note(format!("point {frames:?} {skeleton:?} {:?}", bits(*start)));
        let trace = prepare(trace, [solid, skip, materials]);
        c_Collision_TracePointBrushFloat(trace, start, WORLD.get());
    }
}

/// Memory for a model without anything in it.
struct Models(Vec<u64>);

impl Models {
    fn new() -> Self {
        // SAFETY: always valid.
        Self(vec![0; unsafe { oracle_model_size() }.div_ceil(8)])
    }

    /// A model with some of the functions, or none at all.
    fn pick(&mut self, rng: &mut Rng) -> *mut Model {
        if rng.below(6) == 0 {
            return null_mut();
        }
        let pointer = self.0.as_mut_ptr().cast::<Model>();
        // SAFETY: there is room for a model, for which all zeros are valid.
        let model = unsafe { &mut *pointer };
        let mut has = || rng.below(4) > 0;
        model.trace_box = has().then_some(trace_box);
        model.trace_brush = has().then_some(trace_brush);
        model.trace_line = has().then_some(trace_line);
        model.trace_visible = has().then_some(trace_visible);
        model.trace_point = has().then_some(trace_point);
        pointer
    }
}

/// Where a model is, and the opposite.
fn place(rng: &mut Rng) -> [Matrix; 2] {
    let origin = point(rng, 30.0).map(f64::from);
    let angles = match rng.below(3) {
        0 => [0.0; 3],
        1 => [0.0, 90.0 * rng.below(4) as f64, 0.0],
        _ => point(rng, 180.0).map(f64::from),
    };
    let scale = [1.0, 1.0, 0.5][rng.below(3)];
    let matrix = Matrix::entity(origin, angles, scale);
    [matrix, matrix.simple_inverse()]
}

/// The box or the point where nothing else is.
fn body(rng: &mut Rng) -> [Vec3; 2] {
    let size = point(rng, 16.0).map(f32::abs);
    if rng.below(4) == 0 {
        return [[0.0; 3]; 2];
    }
    [size.map(|x| -x), size]
}

#[test]
fn traces_against_models_match() {
    let _engine = engine();
    let mut rng = Rng(76);
    let textures = Textures::new();
    let mut models = Models::new();
    let mut outcomes = [(); 6].map(|()| Outcomes::default());
    let data = [&textures.0[0], &textures.0[1]].map(|x| (&raw const *x).cast::<c_void>());
    for _ in 0..30_000 {
        let world = some_brush(&mut rng, &textures);
        WORLD.set(&world.brush);
        let model = models.pick(&mut rng);
        let [matrix, inverse] = place(&mut rng);
        let [start, end] = movement(&mut rng);
        let [mins, maxs] = body(&mut rng);
        let [body_mins, body_maxs] = body(&mut rng);
        let masks = [7, [0, 0, 1][rng.below(3)], [0, 0, 1][rng.below(3)]];
        let [solid, skip, materials] = masks;
        let extend = [0.0, 1.0, 16.0][rng.below(3)];
        let visible = rng.below(2) == 0;
        let before = Trace::new();
        let mut run = |i: usize, run: &dyn Fn(usize, &mut Trace)| {
            compare(&mut outcomes[i], before, [0, 1], |version, trace| {
                run(version, trace);
                for call in CALLS.take() {
                    // Compared together with what was printed.
                    print_call(&call);
                }
            });
        };

        // SAFETY for all: the models are complete, and so is everything else.
        run(0, &|version, trace| {
            let functions = [
                c_Collision_ClipToGenericEntity,
                Collision_ClipToGenericEntity,
            ];
            // SAFETY: see above.
            unsafe {
                functions[version](
                    trace, model, data[0], data[1], &body_mins, &body_maxs, 2, &matrix, &inverse,
                    &start, &mins, &maxs, &end, solid, skip, materials, extend,
                );
            }
        });
        run(1, &|version, trace| {
            let functions = [
                c_Collision_ClipLineToGenericEntity,
                Collision_ClipLineToGenericEntity,
            ];
            // SAFETY: see above.
            unsafe {
                functions[version](
                    trace, model, data[0], data[1], &body_mins, &body_maxs, 2, &matrix, &inverse,
                    &start, &end, solid, skip, materials, extend, visible,
                );
            }
        });
        run(2, &|version, trace| {
            let functions = [
                c_Collision_ClipPointToGenericEntity,
                Collision_ClipPointToGenericEntity,
            ];
            // SAFETY: see above.
            unsafe {
                functions[version](
                    trace, model, data[0], data[1], &body_mins, &body_maxs, 2, &matrix, &inverse,
                    &start, solid, skip, materials,
                );
            }
        });
        run(3, &|version, trace| {
            let functions = [c_Collision_ClipToWorld, Collision_ClipToWorld];
            // SAFETY: see above.
            unsafe {
                functions[version](
                    trace, model, &start, &mins, &maxs, &end, solid, skip, materials, extend,
                );
            }
        });
        run(4, &|version, trace| {
            let functions = [c_Collision_ClipLineToWorld, Collision_ClipLineToWorld];
            // SAFETY: see above.
            unsafe {
                functions[version](
                    trace, model, &start, &end, solid, skip, materials, extend, visible,
                );
            }
        });
        run(5, &|version, trace| {
            let functions = [c_Collision_ClipPointToWorld, Collision_ClipPointToWorld];
            // SAFETY: see above.
            unsafe { functions[version](trace, model, &start, solid, skip, materials) };
        });
    }
    for (i, outcomes) in outcomes.iter().enumerate() {
        println!("function {i}: {outcomes:?}");
        assert!(outcomes.0[1] > 1000 && (i % 3 == 2 || outcomes.0[0] > 1000));
    }
}

fn print_call(call: &str) {
    unsafe extern "C" {
        fn Con_Print(text: *const c_char);
    }
    let text = std::ffi::CString::new(call).unwrap();
    // SAFETY: a terminated string.
    unsafe { Con_Print(text.as_ptr()) };
}

/// The two versions have a cache each, and must find the same traces in it.
#[test]
fn caches_match() {
    let _engine = engine();
    let mut rng = Rng(77);
    let textures = Textures::new();
    let world = some_brush(&mut rng, &textures);
    WORLD.set(&world.brush);
    let mut models = Models::new();
    let model = models.0.as_mut_ptr().cast::<Model>();
    // SAFETY: there is room for a model, for which all zeros are valid.
    unsafe {
        (*model).trace_visible = Some(trace_visible);
        c_Collision_Cache_Reset(true);
        Collision_Cache_Reset(true);
    }
    let points: Vec<_> = (0..40).map(|_| point(&mut rng, 90.0)).collect();
    let places: Vec<_> = (0..5).map(|_| place(&mut rng)).collect();
    let mut totals = [0; 2];
    let mut frame_size = 0;
    for frame in 0..3000 {
        if frame % 40 == 0 {
            frame_size = [5, 60, 400, 1500][rng.below(4)];
            set(CACHE, (rng.below(6) > 0).into());
        }
        // SAFETY: nothing else uses the caches now.
        unsafe {
            if rng.below(300) == 0 {
                let limits = rng.below(2) == 0;
                c_Collision_Cache_Reset(limits);
                Collision_Cache_Reset(limits);
            }
            c_Collision_Cache_NewFrame();
            Collision_Cache_NewFrame();
        }
        for _ in 0..rng.below(frame_size) {
            let start = points[rng.below(points.len())];
            let end = points[rng.below(1 + frame_size / 10).min(points.len() - 1)];
            let materials = rng.below(2) as c_int;
            let [matrix, inverse] = &places[rng.below(places.len())];
            let in_world = rng.below(3) == 0;
            let [c, rust] = [0, 1].map(|version| {
                let mut trace = Trace::new();
                // SAFETY: the model and everything else are complete.
                unsafe {
                    if in_world {
                        let functions = [
                            c_Collision_Cache_ClipLineToWorldSurfaces,
                            Collision_Cache_ClipLineToWorldSurfaces,
                        ];
                        functions[version](&mut trace, model, &start, &end, 7, 0, materials);
                    } else {
                        let functions = [
                            c_Collision_Cache_ClipLineToGenericEntitySurfaces,
                            Collision_Cache_ClipLineToGenericEntitySurfaces,
                        ];
                        functions[version](
                            &mut trace, model, matrix, inverse, &start, &end, 7, 0, materials,
                        );
                    }
                    let mut counts = [0; 2];
                    oracle_cache_counts(counts.as_mut_ptr());
                    (all(&trace), counts, CALLS.take())
                }
            });
            assert_eq!(c, rust, "frame {frame}");
            totals = [totals[0] + c.1[0], totals[1] + c.1[1]];
        }
    }
    println!("{} known, {} done", totals[0], totals[1]);
    assert!(totals.iter().all(|&total| total > 10_000));
}

#[test]
fn combined_traces_match() {
    let mut rng = Rng(78);
    let textures = Textures::new();
    let mut entities = [0_u8; 3];
    let entities = [0, 1, 2].map(|i| (&raw mut entities[i]).cast::<c_void>());
    for _ in 0..20_000 {
        let mut random = || {
            let mut trace = some_trace(&mut rng);
            let mut flag = || rng.below(2) == 0;
            trace.all_solid = flag();
            trace.start_solid = flag();
            trace.model_start_solid = flag();
            trace.in_open = flag();
            trace.in_water = flag();
            trace.end = point(&mut rng, 9.0).map(f64::from);
            trace.start_normal = point(&mut rng, 9.0).map(f64::from);
            trace.plane.dist = rng.signed() as f32;
            if rng.below(4) > 0 {
                trace.plane.normal = direction(&mut rng);
            }
            trace.entity = NonNull::new(entities[rng.below(3)]);
            trace.start_contents = rng.below(8) as i32;
            trace.hit_contents = rng.below(8) as i32;
            trace.hit_surface_flags = rng.below(8) as i32;
            trace.hit_texture = textures.pick(&mut rng);
            trace.start_texture = textures.pick(&mut rng);
            trace
        };
        let (first, second) = (random(), random());
        let is_model = rng.below(2) == 0;
        let functions: [unsafe extern "C" fn(_, _, _, _); 2] =
            [c_Collision_CombineTraces, Collision_CombineTraces];
        let [c, rust] = functions.map(|function| {
            let mut trace = first;
            // SAFETY: both are complete.
            unsafe { function(&mut trace, &second, entities[2], is_model) };
            all(&trace)
        });
        assert_eq!(c, rust);
    }
}
