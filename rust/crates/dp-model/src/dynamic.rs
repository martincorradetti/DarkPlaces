//! Meshes that are put together anew for each frame, such as the texts and pictures on the
//! screen, or the polygons of QuakeC programs.

use dp_math::vector::Vec3;

/// A corner of a triangle, with all that decides whether two of them are the same.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    /// Where it is.
    pub position: Vec3,
    /// The direction away from the surface.
    pub normal: Vec3,
    /// The place in the texture.
    pub texcoord: [f32; 2],
    /// The place in the lightmap.
    pub light_texcoord: [f32; 2],
    /// Red, green, blue and alpha.
    pub color: [f32; 4],
}

/// Marks a place of the table that no vertex has.
pub const FREE: i32 = -1;

/// The vertices of a mesh. The slices have room for more than there are.
#[derive(Debug)]
pub struct Vertices<'a> {
    /// As in [`Vertex`], and so are the next four.
    pub positions: &'a mut [Vec3],
    #[allow(missing_docs)]
    pub normals: &'a mut [Vec3],
    #[allow(missing_docs)]
    pub texcoords: &'a mut [[f32; 2]],
    #[allow(missing_docs)]
    pub light_texcoords: &'a mut [[f32; 2]],
    #[allow(missing_docs)]
    pub colors: &'a mut [[f32; 4]],
    /// The numbers of the vertices, each at the place that [`hash`] says or at the next one
    /// that was [`FREE`] then. The length is a power of two, and at least one is free.
    pub table: &'a mut [i32],
}

/// Where the search for a vertex starts, before it is cut to the size of the table.
#[inline(always)]
fn hash(position: Vec3, normal: Vec3) -> usize {
    let sum = position[0] * 2003.0
        + position[1] * 4001.0
        + position[2] * 7919.0
        + normal[0] * 4097.0
        + normal[1] * 257.0
        + normal[2] * 17.0;
    // Negative numbers count from the end of the 32 bits. What doesn't fit into 64 bits can
    // start anywhere.
    sum as i64 as u32 as usize
}

impl Vertices<'_> {
    /// Whether this vertex is there already.
    #[inline(always)]
    fn is(&self, index: usize, vertex: &Vertex) -> bool {
        self.positions.get(index) == Some(&vertex.position)
            && self.normals.get(index) == Some(&vertex.normal)
            && self.texcoords.get(index) == Some(&vertex.texcoord)
            && self.light_texcoords.get(index) == Some(&vertex.light_texcoord)
            && self.colors.get(index) == Some(&vertex.color)
    }

    /// The first place from where the search for a vertex starts that is free, or that has a
    /// vertex that `is_same` returns true for. The second result is that vertex.
    #[inline(always)]
    fn search(
        &self,
        position: Vec3,
        normal: Vec3,
        is_same: impl Fn(usize) -> bool,
    ) -> Option<(usize, Option<usize>)> {
        let mask = self.table.len().wrapping_sub(1);
        let mut place = hash(position, normal) & mask;
        for _ in 0..self.table.len() {
            match usize::try_from(*self.table.get(place)?) {
                Err(_) => return Some((place, None)),
                Ok(index) if is_same(index) => return Some((place, Some(index))),
                Ok(_) => place = (place + 1) & mask,
            }
        }
        None
    }

    /// Fills the table again, with only these vertices.
    pub fn rebuild_table(&mut self, vertices: core::ops::Range<usize>) {
        self.table.fill(FREE);
        for index in vertices {
            let (position, normal) = (self.positions[index], self.normals[index]);
            if let Some((place, _)) = self.search(position, normal, |_| false) {
                self.table[place] = index as i32;
            }
        }
    }

    /// The number of a vertex. If none from `first` on is the same, it is added as number
    /// `count`, and the second result is true.
    #[inline(always)]
    pub fn find_or_add(&mut self, vertex: &Vertex, first: usize, count: usize) -> (usize, bool) {
        let is_same = |index| index >= first && self.is(index, vertex);
        let place = match self.search(vertex.position, vertex.normal, is_same) {
            Some((_, Some(index))) => return (index, false),
            Some((place, None)) => Some(place),
            None => None,
        };
        if let Some(entry) = place.and_then(|place| self.table.get_mut(place)) {
            *entry = count as i32;
        }
        self.positions[count] = vertex.position;
        self.normals[count] = vertex.normal;
        self.texcoords[count] = vertex.texcoord;
        self.light_texcoords[count] = vertex.light_texcoord;
        self.colors[count] = vertex.color;
        (count, true)
    }
}

/// How large a model is, for each way it can be turned.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Extent {
    /// The lowest and highest corner without a rotation, with one around the vertical axis,
    /// and with any.
    pub bounds: [[Vec3; 2]; 3],
    /// How far away from the origin the corners of the box are.
    pub radius: f32,
    /// The same, times itself.
    pub radius_squared: f32,
}

/// Makes a box large enough for a point.
#[inline(always)]
pub fn include(mins: &mut Vec3, maxs: &mut Vec3, point: Vec3) {
    for axis in 0..3 {
        if mins[axis] > point[axis] {
            mins[axis] = point[axis];
        }
        if maxs[axis] < point[axis] {
            maxs[axis] = point[axis];
        }
    }
}

/// The extent of a model with these vertices. The rotated ones come from the corners of the
/// box, which is faster than from each vertex but larger than necessary.
pub fn extent(vertices: &[Vec3]) -> Extent {
    let Some((&first, others)) = vertices.split_first() else {
        return Extent::default();
    };
    let (mut mins, mut maxs) = (first, first);
    for &vertex in others {
        include(&mut mins, &mut maxs, vertex);
    }
    let [x, y, z] = [0, 1, 2].map(|axis| {
        let (a, b) = (mins[axis] * mins[axis], maxs[axis] * maxs[axis]);
        if a > b { a } else { b }
    });
    let yaw = (x + y).sqrt();
    let any = (x + y + z).sqrt();
    Extent {
        bounds: [
            [mins, maxs],
            [[-yaw, -yaw, mins[2]], [yaw, yaw, maxs[2]]],
            [[-any; 3], [any; 3]],
        ],
        radius: any,
        radius_squared: x + y + z,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vertex(x: f32) -> Vertex {
        Vertex {
            position: [x, 0.0, 0.0],
            normal: [0.0; 3],
            texcoord: [0.0; 2],
            light_texcoord: [0.0; 2],
            color: [1.0; 4],
        }
    }

    #[test]
    fn the_same_vertex_is_only_there_once() {
        let mut table = [FREE; 16];
        let mut vertices = Vertices {
            positions: &mut [[0.0; 3]; 4],
            normals: &mut [[0.0; 3]; 4],
            texcoords: &mut [[0.0; 2]; 4],
            light_texcoords: &mut [[0.0; 2]; 4],
            colors: &mut [[0.0; 4]; 4],
            table: &mut table,
        };
        assert_eq!(vertices.find_or_add(&vertex(1.0), 0, 0), (0, true));
        // 16 more is the same place in the table.
        assert_eq!(vertices.find_or_add(&vertex(17.0), 0, 1), (1, true));
        assert_eq!(vertices.find_or_add(&vertex(1.0), 0, 2), (0, false));
        assert_eq!(vertices.find_or_add(&vertex(17.0), 0, 2), (1, false));
        // Those of other surfaces don't count.
        assert_eq!(vertices.find_or_add(&vertex(1.0), 1, 2), (2, true));
        // A number that isn't one is never the same.
        assert_eq!(vertices.find_or_add(&vertex(f32::NAN), 1, 3), (3, true));
        vertices.rebuild_table(1..3);
        assert_eq!(vertices.find_or_add(&vertex(17.0), 1, 3), (1, false));
        assert_eq!(table.iter().filter(|&&entry| entry != FREE).count(), 2);
    }

    #[test]
    fn a_full_table_ends_the_search() {
        let mut vertices = Vertices {
            positions: &mut [[5.0; 3]; 2],
            normals: &mut [[0.0; 3]; 2],
            texcoords: &mut [[0.0; 2]; 2],
            light_texcoords: &mut [[0.0; 2]; 2],
            colors: &mut [[0.0; 4]; 2],
            table: &mut [0; 4],
        };
        assert_eq!(vertices.find_or_add(&vertex(1.0), 0, 1), (1, true));
        vertices.table = &mut [];
        assert_eq!(vertices.find_or_add(&vertex(2.0), 0, 1), (1, true));
    }

    #[test]
    fn the_extent_has_room_for_rotations() {
        assert_eq!(extent(&[]), Extent::default());
        let extent = extent(&[[3.0, 0.0, 0.0], [0.0, -4.0, 12.0]]);
        assert_eq!(extent.bounds[0], [[0.0, -4.0, 0.0], [3.0, 0.0, 12.0]]);
        assert_eq!(extent.bounds[1], [[-5.0, -5.0, 0.0], [5.0, 5.0, 12.0]]);
        assert_eq!(extent.bounds[2], [[-13.0; 3], [13.0; 3]]);
        assert_eq!((extent.radius, extent.radius_squared), (13.0, 169.0));
    }
}
