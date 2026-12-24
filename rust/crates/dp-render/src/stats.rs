//! What the renderer counts in each frame, and a graph of it over time.
//!
//! Derived from `r_stats.c`.

use std::ffi::CStr;

/// The number of statistics.
pub const COUNT: usize = 158;

/// The names of the statistics, in the order in which the engine stores them.
pub static NAMES: [&CStr; COUNT] = NAMES_IN_ORDER;

const NAMES_IN_ORDER: [&CStr; COUNT] = [
    c"timedelta",
    c"quality",
    c"renders",
    c"entities",
    c"entities_surfaces",
    c"entities_triangles",
    c"world_leafs",
    c"world_portals",
    c"world_surfaces",
    c"world_triangles",
    c"lightmapupdates",
    c"lightmapupdatepixels",
    c"particles",
    c"drawndecals",
    c"totaldecals",
    c"draws",
    c"draws_vertices",
    c"draws_elements",
    c"lights",
    c"lights_clears",
    c"lights_scissored",
    c"lights_lighttriangles",
    c"lights_shadowtriangles",
    c"lights_dynamicshadowtriangles",
    c"bouncegrid_lights",
    c"bouncegrid_particles",
    c"bouncegrid_traces",
    c"bouncegrid_hits",
    c"bouncegrid_splats",
    c"bouncegrid_bounces",
    c"photoncache_animated",
    c"photoncache_cached",
    c"photoncache_traced",
    c"bloom",
    c"bloom_copypixels",
    c"bloom_drawpixels",
    c"rendertargets_used",
    c"rendertargets_pixels",
    c"indexbufferuploadcount",
    c"indexbufferuploadsize",
    c"vertexbufferuploadcount",
    c"vertexbufferuploadsize",
    c"framedatacurrent",
    c"framedatasize",
    c"bufferdatacurrent_vertex",
    c"bufferdatacurrent_index16",
    c"bufferdatacurrent_index32",
    c"bufferdatacurrent_uniform",
    c"bufferdatasize_vertex",
    c"bufferdatasize_index16",
    c"bufferdatasize_index32",
    c"bufferdatasize_uniform",
    c"animcache_skeletal_count",
    c"animcache_skeletal_bones",
    c"animcache_skeletal_maxbones",
    c"animcache_shade_count",
    c"animcache_shade_vertices",
    c"animcache_shade_maxvertices",
    c"animcache_shape_count",
    c"animcache_shape_vertices",
    c"animcache_shape_maxvertices",
    c"batch_batches",
    c"batch_withgaps",
    c"batch_surfaces",
    c"batch_vertices",
    c"batch_triangles",
    c"fast_batches",
    c"fast_surfaces",
    c"fast_vertices",
    c"fast_triangles",
    c"copytriangles_batches",
    c"copytriangles_surfaces",
    c"copytriangles_vertices",
    c"copytriangles_triangles",
    c"dynamic_batches",
    c"dynamic_surfaces",
    c"dynamic_vertices",
    c"dynamic_triangles",
    c"dynamicskeletal_batches",
    c"dynamicskeletal_surfaces",
    c"dynamicskeletal_vertices",
    c"dynamicskeletal_triangles",
    c"dynamic_batches_because_cvar",
    c"dynamic_surfaces_because_cvar",
    c"dynamic_vertices_because_cvar",
    c"dynamic_triangles_because_cvar",
    c"dynamic_batches_because_lightmapvertex",
    c"dynamic_surfaces_because_lightmapvertex",
    c"dynamic_vertices_because_lightmapvertex",
    c"dynamic_triangles_because_lightmapvertex",
    c"dynamic_batches_because_deformvertexes_autosprite",
    c"dynamic_surfaces_because_deformvertexes_autosprite",
    c"dynamic_vertices_because_deformvertexes_autosprite",
    c"dynamic_triangles_because_deformvertexes_autosprite",
    c"dynamic_batches_because_deformvertexes_autosprite2",
    c"dynamic_surfaces_because_deformvertexes_autosprite2",
    c"dynamic_vertices_because_deformvertexes_autosprite2",
    c"dynamic_triangles_because_deformvertexes_autosprite2",
    c"dynamic_batches_because_deformvertexes_normal",
    c"dynamic_surfaces_because_deformvertexes_normal",
    c"dynamic_vertices_because_deformvertexes_normal",
    c"dynamic_triangles_because_deformvertexes_normal",
    c"dynamic_batches_because_deformvertexes_wave",
    c"dynamic_surfaces_because_deformvertexes_wave",
    c"dynamic_vertices_because_deformvertexes_wave",
    c"dynamic_triangles_because_deformvertexes_wave",
    c"dynamic_batches_because_deformvertexes_bulge",
    c"dynamic_surfaces_because_deformvertexes_bulge",
    c"dynamic_vertices_because_deformvertexes_bulge",
    c"dynamic_triangles_because_deformvertexes_bulge",
    c"dynamic_batches_because_deformvertexes_move",
    c"dynamic_surfaces_because_deformvertexes_move",
    c"dynamic_vertices_because_deformvertexes_move",
    c"dynamic_triangles_because_deformvertexes_move",
    c"dynamic_batches_because_tcgen_lightmap",
    c"dynamic_surfaces_because_tcgen_lightmap",
    c"dynamic_vertices_because_tcgen_lightmap",
    c"dynamic_triangles_because_tcgen_lightmap",
    c"dynamic_batches_because_tcgen_vector",
    c"dynamic_surfaces_because_tcgen_vector",
    c"dynamic_vertices_because_tcgen_vector",
    c"dynamic_triangles_because_tcgen_vector",
    c"dynamic_batches_because_tcgen_environment",
    c"dynamic_surfaces_because_tcgen_environment",
    c"dynamic_vertices_because_tcgen_environment",
    c"dynamic_triangles_because_tcgen_environment",
    c"dynamic_batches_because_tcmod_turbulent",
    c"dynamic_surfaces_because_tcmod_turbulent",
    c"dynamic_vertices_because_tcmod_turbulent",
    c"dynamic_triangles_because_tcmod_turbulent",
    c"dynamic_batches_because_nogaps",
    c"dynamic_surfaces_because_nogaps",
    c"dynamic_vertices_because_nogaps",
    c"dynamic_triangles_because_nogaps",
    c"dynamic_batches_because_derived",
    c"dynamic_surfaces_because_derived",
    c"dynamic_vertices_because_derived",
    c"dynamic_triangles_because_derived",
    c"entitycache_count",
    c"entitycache_surfaces",
    c"entitycache_vertices",
    c"entitycache_triangles",
    c"entityanimate_count",
    c"entityanimate_surfaces",
    c"entityanimate_vertices",
    c"entityanimate_triangles",
    c"entityskeletal_count",
    c"entityskeletal_surfaces",
    c"entityskeletal_vertices",
    c"entityskeletal_triangles",
    c"entitystatic_count",
    c"entitystatic_surfaces",
    c"entitystatic_vertices",
    c"entitystatic_triangles",
    c"entitycustom_count",
    c"entitycustom_surfaces",
    c"entitycustom_vertices",
    c"entitycustom_triangles",
];

/// The place of the statistic with this name. There has to be one, so this is for names that
/// are known when the program is compiled.
pub const fn place(name: &CStr) -> usize {
    let name = name.to_bytes();
    let mut i = 0;
    loop {
        let other = NAMES_IN_ORDER[i].to_bytes();
        let mut same = 0;
        while same < name.len() && same < other.len() && name[same] == other[same] {
            same += 1;
        }
        if same == name.len() && same == other.len() {
            return i;
        }
        i += 1;
    }
}

/// How many microseconds passed since the last frame.
pub const TIME: usize = place(c"timedelta");

/// The statistics of a frame.
pub type Statistics = [i32; COUNT];

/// The lowest and the highest value of each statistic so far.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ranges {
    /// Not above 0.
    pub lowest: Statistics,
    /// Not below 0.
    pub highest: Statistics,
}

impl Ranges {
    /// Without any values.
    pub const NONE: Self = Self {
        lowest: [0; COUNT],
        highest: [0; COUNT],
    };

    /// Adds the values of a frame.
    pub fn add(&mut self, statistics: &Statistics) {
        let ranges = self.lowest.iter_mut().zip(&mut self.highest);
        for ((lowest, highest), &value) in ranges.zip(statistics) {
            *lowest = value.min(*lowest);
            *highest = value.max(*highest);
        }
    }

    /// What a graph shows. It is at least as high as `least`.
    pub fn of(&self, statistic: usize, least: i32) -> [i32; 2] {
        let lowest = self.lowest[statistic];
        let highest = self.highest[statistic].max(lowest.wrapping_add(least));
        [lowest, highest]
    }
}

/// Puts the same values into each frame of the history, but as if no time had passed. The
/// history has all frames of the first statistic, then all frames of the next one, and so on.
pub fn fill(history: &mut [i32], length: usize, statistics: &Statistics) {
    let frames = history.chunks_exact_mut(length).zip(statistics);
    for (i, (frames, &value)) in frames.enumerate() {
        frames.fill(if i == TIME { 0 } else { value });
    }
}

/// Puts the values of a frame into the history.
pub fn store(history: &mut [i32], length: usize, frame: usize, statistics: &Statistics) {
    let frames = history.chunks_exact_mut(length).zip(statistics);
    for (frames, &value) in frames {
        frames[frame] = value;
    }
}

/// All frames of one statistic.
pub fn frames(history: &[i32], length: usize, statistic: usize) -> &[i32] {
    &history[statistic * length..][..length]
}

/// The larger one, or the second one if they can't be compared.
fn larger(a: f32, b: f32) -> f32 {
    if a > b { a } else { b }
}

/// Where a graph is on the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    /// The left edge.
    pub x: f32,
    /// The upper edge.
    pub y: f32,
    /// How wide it is.
    pub width: f32,
    /// How high it is.
    pub height: f32,
}

impl Area {
    /// Moves it to a place where it is on the screen. If it is too large for that, the
    /// place depends on the size of the screen.
    pub fn new(place: [f32; 2], [width, height]: [f32; 2], screen: [f32; 2]) -> Self {
        let bound = |x: f32, most: f32| match x {
            x if x >= 0.0 && x < most => x,
            x if x >= 0.0 => most,
            _ => 0.0,
        };
        Self {
            x: bound(place[0], screen[0] - width),
            y: bound(place[1], screen[1] - height),
            width,
            height,
        }
    }

    /// A stripe for each second, from right to left, as its left edge and its width. The time
    /// is given twice: exactly, and as a whole number.
    pub fn stripes(self, seconds: f32, whole: i32) -> impl Iterator<Item = [f32; 2]> {
        let scale = self.width / seconds;
        (0..=whole).map(move |i| {
            let left = self.x + self.width - (i as f32 + 1.0) * scale;
            let right = self.x + self.width - i as f32 * scale;
            let left = if left < self.x { self.x } else { left };
            [left, right - left]
        })
    }

    /// The lines of the graph for a statistic, from right to left, each as two points. The
    /// first one is for the last frame. `times` has the microseconds of each frame, which
    /// count for how long a line is, and `range` is what fits into the area.
    pub fn lines<'a>(
        self,
        seconds: f32,
        [lowest, highest]: [i32; 2],
        times: &'a [i32],
        values: &'a [i32],
        last: usize,
    ) -> impl Iterator<Item = [f32; 4]> + 'a {
        let scale_x = (f64::from(self.width) / (1_000_000.0 * f64::from(seconds))) as f32;
        let scale_y = self.height / highest.wrapping_sub(lowest) as f32;
        let point = move |passed: i32, value: i32| {
            let x = larger(self.x, self.x + self.width - passed as f32 * scale_x);
            let above = value.wrapping_sub(lowest) as f32 * scale_y;
            (x, self.y + self.height - above)
        };
        let mut passed = 0_i32;
        let mut frame = last;
        let mut end = point(passed, values[frame]);
        (1..values.len()).map(move |_| {
            let start = end;
            passed = passed.wrapping_add(times[frame]);
            frame = frame.checked_sub(1).unwrap_or(values.len() - 1);
            end = point(passed, values[frame]);
            [start.0, start.1, end.0, end.1]
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_have_a_place() {
        assert_eq!((TIME, place(c"entitycustom_triangles")), (0, COUNT - 1));
        for (i, name) in NAMES.iter().enumerate() {
            assert_eq!(place(name), i);
        }
    }

    #[test]
    fn ranges_start_at_zero() {
        let mut ranges = Ranges::NONE;
        ranges.add(&[5; COUNT]);
        assert_eq!(ranges.of(3, 2), [0, 5]);
        assert_eq!(ranges.of(3, 100), [0, 100]);
        ranges.add(&[-7; COUNT]);
        assert_eq!(ranges.of(3, 10), [-7, 5]);
    }

    #[test]
    fn the_history_keeps_each_statistic_together() {
        let mut history = vec![1; COUNT * 4];
        fill(&mut history, 4, &[9; COUNT]);
        store(&mut history, 4, 2, &std::array::from_fn(|i| i as i32 + 10));
        assert_eq!(frames(&history, 4, TIME), [0, 0, 10, 0]);
        assert_eq!(frames(&history, 4, 7), [9, 9, 17, 9]);
    }

    #[test]
    fn a_graph_stays_on_the_screen() {
        let area = |x, size| Area::new([x, -5.0], [size, 10.0], [640.0, 480.0]);
        assert_eq!((area(50.0, 100.0).x, area(50.0, 100.0).y), (50.0, 0.0));
        assert_eq!(area(600.0, 100.0).x, 540.0);
        assert_eq!(area(0.0, 700.0).x, -60.0);
    }

    #[test]
    fn a_graph_goes_back_in_time() {
        let area = Area::new([0.0; 2], [100.0; 2], [640.0, 480.0]);
        let times = [500_000, 250_000, 0, 750_000];
        let values = [10, 5, 0, 20];
        let lines: Vec<_> = area.lines(1.0, [0, 20], &times, &values, 1).collect();
        let expected = [
            [100.0, 75.0, 75.0, 50.0],
            [75.0, 50.0, 25.0, 0.0],
            [25.0, 0.0, 0.0, 100.0],
        ];
        assert_eq!(lines, expected);
        let stripes: Vec<_> = area.stripes(1.5, 1).collect();
        assert_eq!(stripes, [[33.333336, 66.666664], [0.0, 33.333336]]);
    }
}
