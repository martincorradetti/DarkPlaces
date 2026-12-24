//! The light at any place of a map, from samples in a grid.

use dp_math::vector::{Vec3, normalize_once};

/// The light at one place of the grid (`q3dlightgrid_t`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sample {
    /// Light from everywhere.
    pub ambient: [u8; 3],
    /// Light from one direction.
    pub diffuse: [u8; 3],
    /// That direction, as the angle to the vertical axis and around it. 256 is a full turn.
    pub pitch: u8,
    /// See [`pitch`](Self::pitch).
    pub yaw: u8,
}

/// The samples of a map.
#[derive(Clone, Copy, Debug)]
pub struct Grid<'a> {
    /// All of them. The last number of their place changes slowest.
    pub samples: &'a [Sample],
    /// How many there are along each axis.
    pub size: [i32; 3],
}

/// Light at a place.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Light {
    /// Light from everywhere.
    pub ambient: Vec3,
    /// Light from one direction.
    pub diffuse: Vec3,
    /// That direction.
    pub normal: Vec3,
}

/// Samples that count less than this are left out.
const SMALLEST: f32 = 0.001;

impl Grid<'_> {
    /// The sample at a place, unless there is none.
    fn sample(&self, [x, y, z]: [i32; 3]) -> Option<Sample> {
        let [x, y, z, width, depth] = [x, y, z, self.size[0], self.size[1]].map(i64::from);
        let index = z.wrapping_mul(depth).wrapping_add(y);
        let index = index.wrapping_mul(width).wrapping_add(x);
        self.samples.get(usize::try_from(index).ok()?).copied()
    }

    /// Adds the light at a place, in units of the grid, to `light`, except that its
    /// direction is replaced. `sine` is a table of the sine for 256 steps, and one quarter
    /// more.
    pub fn add_light(&self, place: Vec3, sine: &[f32; 320], light: &mut Light) {
        let place: Vec3 = core::array::from_fn(|i| {
            let last = self.size[i].wrapping_sub(1) as f32;
            match place[i] {
                x if x >= 0.0 && x < last => x,
                x if x >= 0.0 => last,
                _ => 0.0,
            }
        });
        let first = place.map(|x| x.floor() as i32);
        // For each axis the two samples around the place, and how much they count.
        let weight = |axis: usize, step: i32| {
            let part = place[axis] - first[axis] as f32;
            if step == 0 { 1.0 - part } else { part }
        };
        let is_in = |axis: usize, step: i32| first[axis].saturating_add(step) < self.size[axis];

        let mut normal = [0.0; 3];
        for k in 0..2 {
            let weight_z = weight(2, k);
            if weight_z < SMALLEST || !is_in(2, k) {
                continue;
            }
            for j in 0..2 {
                let weight_y = weight_z * weight(1, j);
                if weight_y < SMALLEST || !is_in(1, j) {
                    continue;
                }
                for i in 0..2 {
                    let weight = weight_y * weight(0, i);
                    if weight < SMALLEST || !is_in(0, i) {
                        continue;
                    }
                    let place = [first[0] + i, first[1] + j, first[2] + k];
                    let Some(sample) = self.sample(place) else {
                        continue;
                    };
                    let scale = weight * (1.0 / 128.0);
                    for axis in 0..3 {
                        light.ambient[axis] += scale * f32::from(sample.ambient[axis]);
                        light.diffuse[axis] += scale * f32::from(sample.diffuse[axis]);
                    }
                    let [pitch, yaw] = [sample.pitch, sample.yaw].map(usize::from);
                    normal[0] += weight * (sine[64 + yaw] * sine[pitch]);
                    normal[1] += weight * (sine[yaw] * sine[pitch]);
                    normal[2] += weight * sine[64 + pitch];
                }
            }
        }
        light.normal = normalize_once(normal);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_is_mixed() {
        let sample = |ambient| Sample {
            ambient: [ambient; 3],
            ..Default::default()
        };
        let samples = [0, 128, 0, 128].map(sample);
        let grid = Grid {
            samples: &samples,
            size: [2, 2, 1],
        };
        let sine = core::array::from_fn(|i| (i as f32 * core::f32::consts::TAU / 256.0).sin());
        let light = |place| {
            let mut light = Light::default();
            grid.add_light(place, &sine, &mut light);
            light
        };
        assert_eq!(light([0.5, 0.5, 0.0]).ambient, [0.5; 3]);
        assert_eq!(light([9.0, -9.0, 9.0]).ambient, [1.0; 3]);
        // Straight up.
        assert_eq!(light([0.0; 3]).normal, [0.0, 0.0, 1.0]);
    }
}
