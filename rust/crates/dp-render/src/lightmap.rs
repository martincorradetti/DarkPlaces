//! The light on surfaces that have their own small picture of it.

use dp_math::vector::Vec3;

/// The light on a surface: one color for every 16 units of the texture.
#[derive(Clone, Copy, Debug)]
pub struct Lightmap<'a> {
    /// How texture coordinates follow from a position.
    pub axes: &'a [[f32; 4]; 2],
    /// The lowest of them.
    pub mins: [i32; 2],
    /// How far the others are from there.
    pub extents: [i32; 2],
    /// The brightness for each picture of the surface.
    pub styles: &'a [f32],
    /// All colors that belong together, also those of other surfaces.
    pub colors: &'a [u8],
    /// Where those of this surface start.
    pub first: usize,
}

impl Lightmap<'_> {
    /// Adds the light at a point to `color`, unless the picture doesn't have the point. Returns
    /// whether it does.
    pub fn add(&self, point: Vec3, color: &mut Vec3) -> bool {
        let [x, y, z] = point;
        let place: [f32; 2] = core::array::from_fn(|i| {
            let [a, b, c, d] = self.axes[i];
            ((x * a + y * b + z * c + d) - self.mins[i] as f32) * 0.0625
        });
        let size = self.extents.map(|extent| (extent >> 4) + 1);
        // This is also false for what isn't a number.
        if !(0..2).all(|i| place[i] >= 0.0 && place[i] < size[i] as f32) {
            return false;
        }
        // At the edge, this looks beyond the last two colors.
        let cell: [i32; 2] = core::array::from_fn(|i| (place[i] as i32).min(size[i] - 2));
        let [right, down] = [0, 1].map(|i| place[i] - cell[i] as f32);
        let weights = [
            (1.0 - right) * (1.0 - down) * (1.0 / 128.0),
            right * (1.0 - down) * (1.0 / 128.0),
            (1.0 - right) * down * (1.0 / 128.0),
            right * down * (1.0 / 128.0),
        ];

        let [width, height] = size.map(i64::from);
        let [column, row] = cell.map(i64::from);
        let mut corner = self.first as i64 + (row * width + column) * 3;
        for brightness in self.styles {
            let offsets = [0, 3, width * 3, width * 3 + 3];
            for (offset, weight) in offsets.into_iter().zip(weights) {
                let weight = weight * brightness;
                let from = usize::try_from(corner + offset).ok();
                // Nothing is mixed in from outside.
                let Some(from) = from.and_then(|i| self.colors.get(i..)?.first_chunk::<3>()) else {
                    continue;
                };
                for (color, &sample) in color.iter_mut().zip(from) {
                    *color += weight * f32::from(sample);
                }
            }
            corner += width * height * 3;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_is_mixed() {
        let light = Lightmap {
            axes: &[[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0]],
            mins: [0, 0],
            extents: [16, 16],
            styles: &[128.0],
            colors: &[9, 0, 0, 0, 10, 20, 30, 30, 0, 0, 50, 0, 0],
            first: 1,
        };
        let add = |x, y| {
            let mut color = [0.0; 3];
            light.add([x, y, 5.0], &mut color).then_some(color)
        };
        assert_eq!(add(0.0, 0.0), Some([0.0; 3]));
        assert_eq!(add(8.0, 0.0), Some([5.0, 10.0, 15.0]));
        assert_eq!(add(8.0, 8.0), Some([22.5, 5.0, 7.5]));
        assert_eq!(add(-1.0, 0.0), None);
        assert_eq!(add(0.0, 32.0), None);
        assert_eq!(add(f32::NAN, 0.0), None);
    }
}
