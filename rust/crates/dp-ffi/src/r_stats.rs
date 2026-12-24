//! Replaces `r_stats.c`; declared in `r_stats.h`.
//!
//! Shows what the renderer has counted (`r_speeds`), how long each part of a frame took, and
//! a graph of some statistics. All of the renderer writes to the statistics, so they stay in
//! `r_refdef`, and the data of the graph stays in `cls`.

use core::cell::UnsafeCell;
use core::ffi::{CStr, c_char, c_int, c_uint, c_void};
use core::ptr;

use dp_math::vector::Vec3;
use dp_render::stats::{self, Area, COUNT, NAMES, Ranges, Statistics, TIME, place};

use crate::engine::{self, OwnSetting, Setting, dpsnprintf};
use crate::model::{Leaf, Model};
use crate::raw;

const SAVED: c_uint = Setting::CLIENT | Setting::ARCHIVE;
const FILE: &CStr = c"r_stats.rs";

/// Whether to draw the graph.
#[unsafe(no_mangle)]
pub static r_speeds_graph: OwnSetting = OwnSetting::new(
    SAVED,
    c"r_speeds_graph",
    c"0",
    c"display a graph of renderer statistics ",
);

/// The names of the statistics in the graph, one for each of [`COLORS`].
#[unsafe(no_mangle)]
pub static r_speeds_graph_filter: [OwnSetting; COLORS.len()] = [
    OwnSetting::new(
        SAVED,
        c"r_speeds_graph_filter_r",
        c"timedelta",
        c"Red - display the specified renderer statistic",
    ),
    OwnSetting::new(
        SAVED,
        c"r_speeds_graph_filter_g",
        c"batch_batches",
        c"Green - display the specified renderer statistic",
    ),
    OwnSetting::new(
        SAVED,
        c"r_speeds_graph_filter_b",
        c"batch_triangles",
        c"Blue - display the specified renderer statistic",
    ),
    OwnSetting::new(
        SAVED,
        c"r_speeds_graph_filter_y",
        c"fast_triangles",
        c"Yellow - display the specified renderer statistic",
    ),
    OwnSetting::new(
        SAVED,
        c"r_speeds_graph_filter_c",
        c"copytriangles_triangles",
        c"Cyan - display the specified renderer statistic",
    ),
    OwnSetting::new(
        SAVED,
        c"r_speeds_graph_filter_m",
        c"dynamic_triangles",
        c"Magenta - display the specified renderer statistic",
    ),
    OwnSetting::new(
        SAVED,
        c"r_speeds_graph_filter_w",
        c"animcache_shade_vertices",
        c"White - display the specified renderer statistic",
    ),
    OwnSetting::new(
        SAVED,
        c"r_speeds_graph_filter_o",
        c"animcache_shape_vertices",
        c"Orange - display the specified renderer statistic",
    ),
];

/// How many frames the graph remembers.
#[unsafe(no_mangle)]
pub static r_speeds_graph_length: OwnSetting = OwnSetting::new(
    SAVED,
    c"r_speeds_graph_length",
    c"1024",
    c"number of frames in statistics graph, can be from 4 to 8192",
);
/// How much time it shows.
#[unsafe(no_mangle)]
pub static r_speeds_graph_seconds: OwnSetting = OwnSetting::new(
    SAVED,
    c"r_speeds_graph_seconds",
    c"2",
    c"number of seconds in graph, can be from 0.1 to 120",
);
/// Where it is.
#[unsafe(no_mangle)]
pub static r_speeds_graph_x: OwnSetting =
    OwnSetting::new(SAVED, c"r_speeds_graph_x", c"0", c"position of graph");
/// See [`r_speeds_graph_x`].
#[unsafe(no_mangle)]
pub static r_speeds_graph_y: OwnSetting =
    OwnSetting::new(SAVED, c"r_speeds_graph_y", c"0", c"position of graph");
/// How large it is.
#[unsafe(no_mangle)]
pub static r_speeds_graph_width: OwnSetting =
    OwnSetting::new(SAVED, c"r_speeds_graph_width", c"256", c"size of graph");
/// See [`r_speeds_graph_width`].
#[unsafe(no_mangle)]
pub static r_speeds_graph_height: OwnSetting =
    OwnSetting::new(SAVED, c"r_speeds_graph_height", c"128", c"size of graph");
/// The most microseconds of a frame that fit into it.
#[unsafe(no_mangle)]
pub static r_speeds_graph_maxtimedelta: OwnSetting = OwnSetting::new(
    SAVED,
    c"r_speeds_graph_maxtimedelta",
    c"16667",
    c"maximum timedelta to display in the graph (this value will be the top line)",
);
/// What fits into it at least, of all other statistics.
#[unsafe(no_mangle)]
pub static r_speeds_graph_maxdefault: OwnSetting = OwnSetting::new(
    SAVED,
    c"r_speeds_graph_maxdefault",
    c"100",
    c"if the minimum and maximum observed values are closer than this, use this value as the graph range (keeps small numbers from being big graphs)",
);

/// The colors of the lines, with alpha.
const COLORS: [[f32; 4]; 8] = [
    [1.0, 0.0, 0.0, 1.0],
    [0.0, 1.0, 0.0, 1.0],
    [0.0, 0.0, 1.0, 1.0],
    [1.0, 1.0, 0.0, 1.0],
    [0.0, 1.0, 1.0, 1.0],
    [1.0, 0.0, 1.0, 1.0],
    [1.0, 1.0, 1.0, 1.0],
    [1.0, 0.5, 0.0, 1.0],
];

/// The width and height of a character.
const CHARACTER: c_int = 8;

/// `statisticsview_t` in `rust/bridge_common.c`: where the engine keeps what is needed here.
#[repr(C)]
struct View {
    statistics: *mut Statistics,
    /// How long the program runs.
    now: f64,
    /// The quality of the last scene, up to 1.
    quality: f32,
    /// The height of the status bar.
    status_lines: c_int,
    font: *const c_void,
    /// How many frames the graph has, or 0 without a graph.
    graph_length: *mut c_int,
    /// The last one of them.
    graph_frame: *mut c_int,
    /// All statistics of all frames, see [`stats::fill`].
    graph: *mut *mut c_int,
    graph_lowest: *mut Statistics,
    graph_highest: *mut Statistics,
    /// The memory pool for the graph.
    pool: *mut c_void,
}

/// `sceneview_t` in `rust/bridge_common.c`: what the text says about the scene.
#[repr(C)]
struct SceneView {
    /// The name of the place where the player is, or null.
    location: *const c_char,
    time: f64,
    viewer: Vec3,
    forward: Vec3,
    brightness: f32,
    particles: c_int,
    /// The map and the part of it with the viewer, or null.
    world: *const Model,
    leaf: *const Leaf,
}

unsafe extern "C" {
    static mut r_speeds: Setting;
    /// The size of the screen for text and pictures.
    static mut vid_conwidth: Setting;
    static mut vid_conheight: Setting;
    /// Whether to draw text and pictures even if the user has turned that off.
    static mut r_draw2d_force: bool;

    /// The time in seconds. It can also go back.
    fn Sys_DirtyTime() -> f64;
    /// Waits until everything is drawn.
    fn GL_Finish();
    /// Draws a rectangle.
    fn DrawQ_Fill(
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        red: f32,
        green: f32,
        blue: f32,
        alpha: f32,
        flags: c_int,
    );
    /// Draws the start of a text, or all of it if `maxlen` is 0. Returns where it ends.
    fn DrawQ_String(
        x: f32,
        y: f32,
        text: *const c_char,
        maxlen: usize,
        scalex: f32,
        scaley: f32,
        red: f32,
        green: f32,
        blue: f32,
        alpha: f32,
        flags: c_int,
        outcolor: *mut c_int,
        ignorecolorcodes: bool,
        font: *const c_void,
    ) -> f32;
    fn DrawQ_Line(
        width: f32,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        red: f32,
        green: f32,
        blue: f32,
        alpha: f32,
        flags: c_int,
    );

    // These are in `rust/bridge_common.c`.
    fn Bridge_Statistics() -> View;
    fn Bridge_StatisticsScene() -> SceneView;
}

/// Whether the parts of this frame are measured.
#[repr(transparent)]
pub struct Active(UnsafeCell<c_int>);

// SAFETY: only the main thread uses it.
unsafe impl Sync for Active {}

impl Active {
    /// Its value.
    pub fn get(&self) -> bool {
        // SAFETY: always valid, and see above.
        unsafe { *self.0.get() != 0 }
    }

    fn set(&self, active: bool) {
        // SAFETY: as above.
        unsafe { *self.0.get() = active.into() };
    }
}

/// The rest of the renderer asks this first, too.
#[unsafe(no_mangle)]
pub static r_timereport_active: Active = Active(UnsafeCell::new(0));

/// The most text about the times, with its terminator.
const TIMES_SIZE: usize = 4096;

/// How long the parts of this frame took.
struct Times {
    text: [c_char; TIMES_SIZE],
    /// The number of characters in the last line.
    column: c_int,
    /// The length of the longest entry so far. All others are filled up with spaces.
    longest: usize,
    /// When the last part ended.
    last: f64,
    /// When the last frame ended.
    last_frame: f64,
}

struct State(UnsafeCell<Times>);

// SAFETY: only the main thread uses it.
unsafe impl Sync for State {}

static TIMES: State = State(UnsafeCell::new(Times {
    text: [0; TIMES_SIZE],
    column: 0,
    longest: 0,
    last: 0.0,
    last_frame: 0.0,
}));

/// How much `r_speeds` shows: nothing, statistics, also exact times, or also times without
/// waiting for the graphics card.
fn detail() -> c_int {
    // SAFETY: the setting is always valid.
    unsafe { r_speeds.integer }
}

/// The size of the screen in whole numbers.
fn screen() -> [c_int; 2] {
    // SAFETY: the settings are always valid.
    unsafe { [vid_conwidth.integer, vid_conheight.integer] }
}

/// Adds an entry to the times: what the engine has done since the last entry.
///
/// # Safety
///
/// Only the main thread may call this. `desc` must be a C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn R_TimeReport(desc: *const c_char) {
    if detail() < 2 || !r_timereport_active.get() {
        return;
    }
    let times = TIMES.0.get();
    let mut entry = [0; 256];
    // SAFETY: the caller guarantees this. The format fits the arguments, the texts are C
    // strings, and all sizes are right. No reference to the times exists during a call.
    unsafe {
        if detail() == 2 {
            GL_Finish();
        }
        let now = Sys_DirtyTime();
        let passed = ((now - (*times).last) * 1_000_000.0 + 0.5) as c_int;
        (*times).last = now;

        let size = entry.len();
        let length = dpsnprintf(entry.as_mut_ptr(), size, c"%8i %s".as_ptr(), passed, desc);
        let length = usize::try_from(length).map_or(size - 1, |length| length.min(size - 1));
        let longest = (*times).longest.max(length);
        (*times).longest = longest;
        entry[length..longest].fill(b' ' as c_char);
        entry[longest] = 0;

        let text = (&raw mut (*times).text).cast();
        let append = |entry| {
            let function = c"R_TimeReport".as_ptr();
            engine::dp__strlcat(text, entry, TIMES_SIZE, function, line!());
        };
        if (*times).column + longest as c_int > screen()[0] / CHARACTER {
            append(c"\n".as_ptr());
            (*times).column = 0;
        }
        append(entry.as_ptr());
        (*times).column += longest as c_int;
    }
}

/// Forgets the times, and measures the next ones if the user wants that.
fn restart_times() {
    let times = TIMES.0.get();
    // SAFETY: only the main thread uses the times, and nothing borrows them.
    unsafe {
        (*times).column = 0;
        (*times).text[0] = 0;
        r_timereport_active.set(detail() >= 2);
        if detail() >= 2 {
            (*times).last = Sys_DirtyTime();
        }
    }
}

/// Starts to count and to measure.
///
/// # Safety
///
/// Only the main thread may call this.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn R_TimeReport_BeginFrame() {
    // SAFETY: the statistics are always there.
    unsafe { *Bridge_Statistics().statistics = [0; COUNT] };
    restart_times();
}

/// The number of triangles in a part of the map.
///
/// # Safety
///
/// `leaf` must be a part of `world`.
unsafe fn count_triangles(world: &Model, leaf: &Leaf) -> c_int {
    // SAFETY: the caller guarantees that the lists have these lengths.
    let (surfaces, visible) = unsafe {
        (
            raw::slice(world.surfaces, raw::length(world.surface_count)),
            raw::slice(leaf.surfaces, raw::length(leaf.surface_count)),
        )
    };
    let visible = visible.iter().filter_map(|&i| surfaces.get(i as usize));
    visible.fold(0, |sum: c_int, surface| {
        sum.wrapping_add(surface.triangle_count)
    })
}

/// The most text on the screen, with its terminator.
const TEXT_SIZE: usize = 1024 + TIMES_SIZE;

/// Describes the scene and the statistics, and adds the times.
///
/// # Safety
///
/// Only the main thread may call this, after a scene was drawn.
unsafe fn describe(statistics: &Statistics, out: &mut [c_char; TEXT_SIZE]) {
    macro_rules! count {
        ($name:literal) => {
            statistics[const { place($name) }]
        };
    }
    // SAFETY: the caller guarantees this. The model and its part stay as they are while this
    // runs. The format fits the arguments, and the texts are C strings.
    unsafe {
        let scene = Bridge_StatisticsScene();
        let (location, name) = if scene.location.is_null() {
            (c"", c"".as_ptr())
        } else {
            (c"Location: ", scene.location)
        };
        // Its number, cluster and area, and how many brushes, surfaces and triangles it has.
        let leaf = match (scene.world.as_ref(), scene.leaf.as_ref()) {
            (Some(world), Some(leaf)) => [
                scene.leaf.offset_from(world.brush.leafs) as c_int,
                leaf.cluster,
                leaf.area,
                leaf.brush_count,
                leaf.surface_count,
                count_triangles(world, leaf),
            ],
            _ => [-1, -1, -1, 0, 0, 0],
        };
        let viewer = scene.viewer.map(f64::from);
        let forward = scene.forward.map(f64::from);
        dpsnprintf(
            out.as_mut_ptr(),
            TEXT_SIZE,
            c"%6ius time delta %s%s %.3f cl.time%2.4f brightness\n\
            %3i renders org:'%+8.2f %+8.2f %+8.2f' dir:'%+2.3f %+2.3f %+2.3f'\n\
            %5i viewleaf%5i cluster%3i area%4i brushes%4i surfaces(%7i triangles)\n\
            %7i surfaces%7i triangles %5i entities (%7i surfaces%7i triangles)\n\
            %5i leafs%5i portals%6i/%6i particles%6i/%6i decals %3i%% quality\n\
            %7i lightmap updates (%7i pixels)%8i/%8i framedata\n\
            %4i lights%4i clears%4i scissored%7i light%7i shadow%7i dynamic\n\
            bouncegrid:%4i lights%6i particles%6i traces%6i hits%6i splats%6i bounces\n\
            photon cache efficiency:%6i cached%6i traced%6ianimated\n\
            %6i draws%8i vertices%8i triangles bloompixels%8i copied%8i drawn\n\
            %3i rendertargets%8i pixels\n\
            updated%5i indexbuffers%8i bytes%5i vertexbuffers%8i bytes\n\
            animcache%5ib gpuskeletal%7i vertices (%7i with normals)\n\
            fastbatch%5i count%5i surfaces%7i vertices %7i triangles\n\
            copytris%5i count%5i surfaces%7i vertices %7i triangles\n\
            dynamic%5i count%5i surfaces%7i vertices%7i triangles\n\
            %s"
            .as_ptr(),
            count!(c"timedelta"),
            location.as_ptr(),
            name,
            scene.time,
            f64::from(scene.brightness),
            // The scene.
            count!(c"renders"),
            viewer[0],
            viewer[1],
            viewer[2],
            forward[0],
            forward[1],
            forward[2],
            leaf[0],
            leaf[1],
            leaf[2],
            leaf[3],
            leaf[4],
            leaf[5],
            count!(c"world_surfaces"),
            count!(c"world_triangles"),
            count!(c"entities"),
            count!(c"entities_surfaces"),
            count!(c"entities_triangles"),
            count!(c"world_leafs"),
            count!(c"world_portals"),
            count!(c"particles"),
            scene.particles,
            count!(c"drawndecals"),
            count!(c"totaldecals"),
            count!(c"quality"),
            count!(c"lightmapupdates"),
            count!(c"lightmapupdatepixels"),
            count!(c"framedatacurrent"),
            count!(c"framedatasize"),
            // Lights.
            count!(c"lights"),
            count!(c"lights_clears"),
            count!(c"lights_scissored"),
            count!(c"lights_lighttriangles"),
            count!(c"lights_shadowtriangles"),
            count!(c"lights_dynamicshadowtriangles"),
            count!(c"bouncegrid_lights"),
            count!(c"bouncegrid_particles"),
            count!(c"bouncegrid_traces"),
            count!(c"bouncegrid_hits"),
            count!(c"bouncegrid_splats"),
            count!(c"bouncegrid_bounces"),
            count!(c"photoncache_cached"),
            count!(c"photoncache_traced"),
            count!(c"photoncache_animated"),
            // The graphics card.
            count!(c"draws"),
            count!(c"draws_vertices"),
            count!(c"draws_elements") / 3,
            count!(c"bloom_copypixels"),
            count!(c"bloom_drawpixels"),
            count!(c"rendertargets_used"),
            count!(c"rendertargets_pixels"),
            count!(c"indexbufferuploadcount"),
            count!(c"indexbufferuploadsize"),
            count!(c"vertexbufferuploadcount"),
            count!(c"vertexbufferuploadsize"),
            // How surfaces are prepared for it.
            count!(c"animcache_skeletal_bones"),
            count!(c"animcache_shape_vertices"),
            count!(c"animcache_shade_vertices"),
            count!(c"fast_batches"),
            count!(c"fast_surfaces"),
            count!(c"fast_vertices"),
            count!(c"fast_triangles"),
            count!(c"copytriangles_batches"),
            count!(c"copytriangles_surfaces"),
            count!(c"copytriangles_vertices"),
            count!(c"copytriangles_triangles"),
            count!(c"dynamic_batches"),
            count!(c"dynamic_surfaces"),
            count!(c"dynamic_vertices"),
            count!(c"dynamic_triangles"),
            (&raw const (*TIMES.0.get()).text).cast::<c_char>(),
        );
    }
}

/// Draws the lines of a text above the status bar.
///
/// # Safety
///
/// Only the main thread may call this, while the client draws the screen.
unsafe fn draw_text(view: &View, text: &[u8]) {
    let text = text.strip_suffix(b"\n").unwrap_or(text);
    let lines = || text.split(|&byte| byte == b'\n');
    let [width, height] = screen();
    let text_height = lines().count() as c_int * CHARACTER;
    let mut y = height - view.status_lines - text_height;
    let size = CHARACTER as f32;
    // SAFETY: the caller guarantees this. The function only reads as many characters of the
    // text as the line has.
    unsafe {
        r_draw2d_force = true;
        let (top, wide, high) = (y as f32, width as f32, text_height as f32);
        DrawQ_Fill(0.0, top, wide, high, 0.0, 0.0, 0.0, 0.5, 0);
        for line in lines() {
            if !line.is_empty() {
                DrawQ_String(
                    0.0,
                    y as f32,
                    line.as_ptr().cast(),
                    line.len(),
                    size,
                    size,
                    1.0,
                    1.0,
                    1.0,
                    1.0,
                    0,
                    ptr::null_mut(),
                    true,
                    view.font,
                );
            }
            y += CHARACTER;
        }
        r_draw2d_force = false;
    }
}

/// Changes the settings for the graph if they are out of range.
fn limit_settings() {
    let length = r_speeds_graph_length.integer();
    if length != length.clamp(4, 8192) {
        r_speeds_graph_length.change(length.clamp(4, 8192) as f32);
    }
    let seconds = r_speeds_graph_seconds.value();
    // Something that isn't a number becomes the lowest one here, but stays in the end.
    let limited = if seconds >= 0.1 {
        seconds.min(120.0)
    } else {
        0.1
    };
    if f64::from(seconds - limited).abs() > f64::from(0.01_f32) {
        r_speeds_graph_seconds.change(limited);
    }
}

/// Allocates or frees the graph, if a setting was changed.
///
/// # Safety
///
/// Only the main thread may call this.
unsafe fn resize_graph(view: &View, statistics: &Statistics) {
    // SAFETY: the caller guarantees this. The engine only uses the graph here. The memory has
    // place for all statistics of so many frames.
    unsafe {
        if r_speeds_graph.integer() == 0 {
            if *view.graph_length != 0 {
                *view.graph_length = 0;
                *view.graph_frame = 0;
                engine::free((*view.graph).cast(), FILE, line!());
                *view.graph = ptr::null_mut();
            }
            return;
        }
        if (*view.graph).is_null() {
            *view.graph_lowest = Ranges::NONE.lowest;
            *view.graph_highest = Ranges::NONE.highest;
        }
        let length = r_speeds_graph_length.integer();
        if *view.graph_length != length {
            *view.graph_length = length;
            *view.graph_frame = 0;
            if !(*view.graph).is_null() {
                engine::free((*view.graph).cast(), FILE, line!());
            }
            let frames = raw::length(length);
            let size = frames * size_of::<Statistics>();
            *view.graph = engine::allocate(view.pool, size, FILE, line!()).cast();
            let history = raw::slice_mut(*view.graph, frames * COUNT);
            stats::fill(history, frames, statistics);
        }
    }
}

/// The statistic for a color, if there is one with this name.
fn selected(filter: &OwnSetting) -> Option<usize> {
    let name = filter.string();
    if name.is_null() {
        return None;
    }
    // SAFETY: the value of a setting is a C string, which doesn't change meanwhile.
    let name = unsafe { raw::text(name) };
    NAMES.iter().position(|other| other.to_bytes() == name)
}

/// Adds the frame to the graph, and draws it.
///
/// # Safety
///
/// Only the main thread may call this, while the client draws the screen. There must be a
/// graph.
unsafe fn draw_graph(view: &View, statistics: &Statistics) {
    // SAFETY: the caller guarantees this. Nothing but this file uses the graph, so it stays
    // as it is while the functions of the engine draw.
    unsafe {
        let length = raw::length(*view.graph_length);
        let mut frame = raw::length(*view.graph_frame) + 1;
        if frame >= length {
            frame = 0;
        }
        *view.graph_frame = frame as c_int;
        stats::store(
            raw::slice_mut(*view.graph, length * COUNT),
            length,
            frame,
            statistics,
        );
        let mut ranges = Ranges {
            lowest: *view.graph_lowest,
            highest: *view.graph_highest,
        };
        ranges.add(statistics);
        *view.graph_lowest = ranges.lowest;
        *view.graph_highest = ranges.highest;

        r_draw2d_force = true;
        let area = Area::new(
            [r_speeds_graph_x.value(), r_speeds_graph_y.value()],
            [r_speeds_graph_width.value(), r_speeds_graph_height.value()],
            [vid_conwidth.value, vid_conheight.value],
        );
        let seconds = r_speeds_graph_seconds.value();
        let stripes = area.stripes(seconds, r_speeds_graph_seconds.integer());
        for (i, [x, width]) in stripes.enumerate() {
            let gray = if i % 2 == 0 { 0.2 } else { 0.0 };
            DrawQ_Fill(x, area.y, width, area.height, gray, gray, gray, 0.5, 0);
        }

        // First all names, and then the lines above them.
        let mut names = 0;
        let mut graphs = [None; COLORS.len()];
        let colors = r_speeds_graph_filter.iter().zip(COLORS);
        for (graph, (filter, color)) in graphs.iter_mut().zip(colors) {
            *graph = selected(filter);
            if let Some(statistic) = *graph {
                let place = [area.x, area.y + (names * CHARACTER) as f32];
                draw_name(view, statistic, statistics[statistic], place, color);
                names += 1;
            }
        }
        let history = raw::slice(*view.graph, length * COUNT);
        let times = stats::frames(history, length, TIME);
        let least = r_speeds_graph_maxdefault.integer().max(1);
        for (graph, [red, green, blue, alpha]) in graphs.into_iter().zip(COLORS) {
            let Some(statistic) = graph else {
                continue;
            };
            let mut range = ranges.of(statistic, least);
            if statistic == TIME {
                range[1] = r_speeds_graph_maxtimedelta.integer();
            }
            let values = stats::frames(history, length, statistic);
            for [x1, y1, x2, y2] in area.lines(seconds, range, times, values, frame) {
                DrawQ_Line(1.0, x1, y1, x2, y2, red, green, blue, alpha, 0);
            }
        }
        r_draw2d_force = false;
    }
}

/// Draws the value and the name of a statistic.
///
/// # Safety
///
/// Only the main thread may call this, while the client draws the screen.
unsafe fn draw_name(
    view: &View,
    statistic: usize,
    value: c_int,
    [x, y]: [f32; 2],
    [red, green, blue, alpha]: [f32; 4],
) {
    let mut text = [0; 128];
    let size = CHARACTER as f32;
    // SAFETY: the caller guarantees this. The format fits the arguments.
    unsafe {
        dpsnprintf(
            text.as_mut_ptr(),
            text.len(),
            c"%10i :%s".as_ptr(),
            value,
            NAMES[statistic].as_ptr(),
        );
        DrawQ_String(
            x,
            y,
            text.as_ptr(),
            0,
            size,
            size,
            red,
            green,
            blue,
            alpha,
            0,
            ptr::null_mut(),
            true,
            view.font,
        );
    }
}

/// Shows the text, and measures the next times. Drawing it is a part of the next frame.
///
/// # Safety
///
/// As for [`draw_text`].
unsafe fn show_text(view: &View) {
    let mut text = [0; TEXT_SIZE];
    // SAFETY: the caller guarantees this. The text is a C string now.
    unsafe {
        describe(&{ *view.statistics }, &mut text);
        restart_times();
        draw_text(view, raw::text(text.as_ptr()));
    }
}

/// Shows everything about the frame, and starts anew.
///
/// # Safety
///
/// Only the main thread may call this, while the client draws the screen.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn R_TimeReport_EndFrame() {
    let times = TIMES.0.get();
    // SAFETY: the caller guarantees this, and what the bridge returns is always valid. The
    // functions here get copies of the statistics, because the renderer can go on counting.
    unsafe {
        let view = Bridge_Statistics();
        let passed = view.now - (*times).last_frame;
        (*times).last_frame = view.now;
        (*view.statistics)[TIME] = (passed * 1_000_000.0) as c_int;
        (*view.statistics)[const { place(c"quality") }] = (100.0 * view.quality) as c_int;
        if detail() != 0 {
            show_text(&view);
        } else {
            restart_times();
        }

        limit_settings();
        let statistics = *view.statistics;
        resize_graph(&view, &statistics);
        if *view.graph_length != 0 {
            draw_graph(&view, &statistics);
        }
        *view.statistics = [0; COUNT];
    }
}
