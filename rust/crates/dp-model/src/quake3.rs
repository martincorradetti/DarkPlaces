//! Maps in the format of Quake 3, with the extensions of Quake Live and of id Tech 3 games by
//! Ritual.
//!
//! The file has lumps, each of which is a list of records. They are read in a fixed order, because
//! each is checked against those before it.

mod faces;
mod light;
#[cfg(test)]
mod tests;

pub use faces::{Faces, Level, Limits, MeshParts, Note, Patch, Placed, Quality, Surface, Vertices};
pub use light::{LightGrid, LightSample, LightTexture, Lightmaps, Scale, Tile};

use dp_geometry::polygon::Plane;
use dp_math::vector::Vec3;

use crate::alias::read::{File, Record, Table};
use crate::alias::{Problem, Subject};

/// The version of Quake 3.
pub const VERSION: i32 = 46;
/// Quake Live has another lump.
const VERSION_LIVE: i32 = 47;
/// Sides of brushes have another number.
const VERSION_IG: i32 = 48;

/// A list in the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[expect(missing_docs, reason = "the names say it")]
pub enum Lump {
    Entities,
    Textures,
    Planes,
    Nodes,
    Leafs,
    LeafFaces,
    LeafBrushes,
    Models,
    Brushes,
    BrushSides,
    Vertices,
    Triangles,
    Effects,
    Faces,
    Lightmaps,
    LightGrid,
    Visibility,
}

/// What is wrong if the size of a lump isn't a multiple of the size of its records.
macro_rules! size_problem {
    ($name:literal) => {
        Problem {
            before: concat!("Mod_Q3BSP_Load", $name, ": funny lump size in "),
            ..Problem::new($crate::alias::Subject::Model, "")
        }
    };
}
use size_problem;

/// A mistake in the file that ends the game.
fn invalid<T>(text: String) -> Result<T, Problem> {
    Err(Problem::new(
        Subject::Nothing,
        format!("Mod_Q3BSP_Load{text}"),
    ))
}

/// A material and what it does.
#[derive(Clone, Copy, Debug)]
pub struct Texture<'a> {
    /// The name of the material.
    pub name: &'a [u8],
    /// Flags for its surfaces.
    pub surface_flags: i32,
    /// What is inside of brushes that have it.
    pub contents: i32,
}

/// One side of a brush.
#[derive(Clone, Copy, Debug)]
pub struct Side {
    /// The number of its plane.
    pub plane: usize,
    /// The number of its texture.
    pub texture: usize,
}

/// Which records of another list belong to something.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Part {
    /// The first one.
    pub first: usize,
    /// How many there are, which is never negative.
    pub count: i32,
}

impl Part {
    /// Checks that a list has this part. `what` is what the list has.
    fn new(
        function: &str,
        name: &str,
        numbers: [i32; 2],
        of: (usize, &str),
    ) -> Result<Self, Problem> {
        let [first, count] = numbers;
        let end = i64::from(first) + i64::from(count);
        match usize::try_from(first) {
            Ok(first) if count >= 0 && end <= of.0 as i64 => Ok(Self { first, count }),
            _ => invalid(format!(
                "{function}: invalid {name} range {first} : {end} ({} {})",
                of.0, of.1
            )),
        }
    }

    /// Their numbers.
    pub fn range(self) -> core::ops::Range<usize> {
        self.first..self.first + usize::try_from(self.count).unwrap_or(0)
    }
}

/// A solid part of the map.
#[derive(Clone, Copy, Debug)]
pub struct Brush {
    /// Its sides.
    pub sides: Part,
    /// The number of its texture.
    pub texture: usize,
}

/// A material that is on a brush and not on surfaces, like fog.
#[derive(Clone, Copy, Debug)]
pub struct Effect<'a> {
    /// The name of the material.
    pub name: &'a [u8],
    /// The number of the brush, or -1.
    pub brush: i32,
    /// Usually 5.
    pub unknown: i32,
}

/// The world, or a part of the map that can move.
#[derive(Clone, Copy, Debug)]
pub struct Submodel {
    /// The box around it, but larger for the world if the grid of lights is.
    pub bounds: [Vec3; 2],
    /// Its surfaces.
    pub faces: Part,
    /// Its brushes.
    pub brushes: Part,
}

/// A room.
#[derive(Clone, Copy, Debug)]
pub struct Leaf {
    /// The number for the visibility data. Negative if it isn't inside of the map.
    pub cluster: i32,
    /// The part of the map, which doors divide.
    pub area: i32,
    /// The box around it.
    pub bounds: [Vec3; 2],
    /// Its surfaces, in the list for leafs.
    pub faces: Part,
    /// Its brushes, in the list for leafs.
    pub brushes: Part,
}

/// A place in the tree.
#[derive(Clone, Copy, Debug)]
pub enum Child {
    /// Divided by a plane.
    Node(usize),
    /// A room.
    Leaf(usize),
}

/// Space that a plane divides.
#[derive(Clone, Copy, Debug)]
pub struct Node {
    /// The number of the plane.
    pub plane: usize,
    /// What is in front of it, and what is behind it.
    pub children: [Child; 2],
    /// The box around it.
    pub bounds: [Vec3; 2],
}

/// Which leafs may be visible from each other.
#[derive(Clone, Copy, Debug)]
pub struct Visibility<'a> {
    /// How many clusters of leafs there are.
    pub clusters: i32,
    /// How many bytes there are for each.
    pub size: i32,
    /// One bit for each other cluster. `None` if all are visible.
    pub bits: Option<&'a [u8]>,
}

impl Visibility<'_> {
    /// How many bytes there are for all.
    pub fn total(&self) -> usize {
        self.clusters as usize * self.size as usize
    }
}

/// How many records there are in lists that others refer to.
#[derive(Clone, Copy, Debug, Default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct Counts {
    pub textures: usize,
    pub planes: usize,
    pub sides: usize,
    pub brushes: usize,
    pub surfaces: usize,
    pub leaf_faces: usize,
    pub leaf_brushes: usize,
    pub leafs: usize,
}

/// A file with a map.
#[derive(Clone, Copy, Debug)]
pub struct MapFile<'a> {
    version: i32,
    lumps: [&'a [u8]; 18],
}

fn plane<const SIZE: usize>(record: Record<SIZE, false>) -> Plane<f32> {
    Plane {
        normal: record.vector(0),
        dist: record.float(12),
    }
}

/// The number of something in a list with `count` entries.
fn number(function: &str, name: &str, value: i32, of: (usize, &str)) -> Result<usize, Problem> {
    let found = usize::try_from(value).ok().filter(|&value| value < of.0);
    let wrong = || {
        invalid(format!(
            "{function}: invalid {name} {value} ({} {})",
            of.0, of.1
        ))
    };
    found.map_or_else(wrong, Ok)
}

impl<'a> MapFile<'a> {
    /// Finds the lumps of a file.
    pub fn open(data: &'a [u8]) -> Result<Self, Problem> {
        /// The header has space for all versions, but some files use it for other things.
        const HEADER: usize = 8 + 18 * 8;
        let wrong = |after: &str| Problem {
            before: "Mod_Q3BSP_Load: ",
            ..Problem::new(Subject::Model, after)
        };
        let file = File::<false>(data);
        let Some(header) = file.record::<HEADER>(0) else {
            return Err(wrong(" is smaller than its header"));
        };
        let version = header.int(4);
        if ![VERSION, VERSION_LIVE, VERSION_IG].contains(&version) {
            return Err(wrong(&format!(
                " has wrong version number ({version}, should be {VERSION})"
            )));
        }
        let count = if version == VERSION_LIVE { 18 } else { 17 };
        let mut lumps = [&data[..0]; 18];
        for (i, lump) in lumps.iter_mut().enumerate().take(count) {
            let [start, size] = [0, 4].map(|at| header.int(8 + i * 8 + at));
            let rest = usize::try_from(start).ok().and_then(|at| data.get(at..));
            let Some(rest) = rest else {
                return Err(wrong(" has a lump that starts outside the file!"));
            };
            let part = usize::try_from(size).ok().and_then(|size| rest.get(..size));
            let Some(part) = part else {
                return Err(wrong(" has a lump that ends outside the file!"));
            };
            *lump = part;
        }
        Ok(Self { version, lumps })
    }

    /// The bytes of a lump.
    pub fn lump(&self, lump: Lump) -> &'a [u8] {
        self.lumps[lump as usize]
    }

    /// All lumps that count for the checksums of the map, and whether they count for the second one,
    /// which doesn't change if only the visibility was calculated again.
    pub fn checked_lumps(&self) -> impl Iterator<Item = (&'a [u8], bool)> {
        let count = if self.version == VERSION_LIVE { 18 } else { 17 };
        let not_second = [Lump::Visibility, Lump::Leafs, Lump::Nodes].map(|lump| lump as usize);
        let lumps = self.lumps.into_iter().enumerate().take(count);
        lumps
            .filter(|&(i, _)| i != Lump::Entities as usize)
            .map(move |(i, lump)| (lump, !not_second.contains(&i)))
    }

    fn table<const SIZE: usize>(
        &self,
        lump: Lump,
        problem: Problem,
    ) -> Result<Table<'a, SIZE, false>, Problem> {
        let data = self.lump(lump);
        let table = File(data).table(0, (data.len() / SIZE) as i64);
        match table {
            Some(table) if data.len() % SIZE == 0 => Ok(table),
            _ => Err(problem),
        }
    }

    /// The textures.
    pub fn textures(&self) -> Result<impl ExactSizeIterator<Item = Texture<'a>>, Problem> {
        let table = self.table::<72>(Lump::Textures, size_problem!("Textures"))?;
        Ok(table.iter().map(|record| Texture {
            name: record.text(0, 64),
            surface_flags: record.int(64),
            contents: record.int(68),
        }))
    }

    /// The planes.
    pub fn planes(&self) -> Result<impl ExactSizeIterator<Item = Plane<f32>>, Problem> {
        let table = self.table::<16>(Lump::Planes, size_problem!("Planes"))?;
        Ok(table.iter().map(plane))
    }

    /// The sides of all brushes.
    pub fn sides(&self, counts: &Counts) -> Result<Vec<Side>, Problem> {
        let problem = size_problem!("BrushSides");
        let read = |[plane, texture]: [i32; 2]| {
            let name = "BrushSides";
            Ok(Side {
                plane: number(name, "planeindex", plane, (counts.planes, "planes"))?,
                texture: number(name, "textureindex", texture, (counts.textures, "textures"))?,
            })
        };
        if self.version == VERSION_IG {
            let table = self.table::<12>(Lump::BrushSides, problem)?;
            table
                .iter()
                .map(|side| read([side.int(0), side.int(4)]))
                .collect()
        } else {
            let table = self.table::<8>(Lump::BrushSides, problem)?;
            table
                .iter()
                .map(|side| read([side.int(0), side.int(4)]))
                .collect()
        }
    }

    /// The brushes.
    pub fn brushes(&self, counts: &Counts) -> Result<Vec<Brush>, Problem> {
        let table = self.table::<12>(Lump::Brushes, size_problem!("Brushes"))?;
        let read = |record: Record<12, false>| {
            let sides = [record.int(0), record.int(4)];
            let textures = (counts.textures, "textures");
            Ok(Brush {
                sides: Part::new("Brushes", "brushside", sides, (counts.sides, "brushsides"))?,
                texture: number("Brushes", "textureindex", record.int(8), textures)?,
            })
        };
        table.iter().map(read).collect()
    }

    /// The effects. The number of a brush isn't checked.
    pub fn effects(&self) -> Result<impl ExactSizeIterator<Item = Effect<'a>>, Problem> {
        let table = self.table::<72>(Lump::Effects, size_problem!("Effects"))?;
        Ok(table.iter().map(|record| Effect {
            name: record.text(0, 64),
            brush: record.int(64),
            unknown: record.int(68),
        }))
    }

    /// The vertices of all faces. `color` says how bright each value is.
    pub fn vertices(&self, color: &[f32; 256]) -> Result<Vertices, Problem> {
        let table = self.table::<44>(Lump::Vertices, size_problem!("Vertices"))?;
        let colors = table.iter().map(|record| record.bytes::<4>(40));
        Ok(Vertices {
            positions: table.iter().map(|record| record.vector(0)).collect(),
            texcoords: table.iter().map(|record| record.floats(12)).collect(),
            light_texcoords: table.iter().map(|record| record.floats(20)).collect(),
            normals: table.iter().map(|record| record.vector(28)).collect(),
            is_lit: colors
                .clone()
                .any(|[red, green, blue, _]| [red, green, blue] != [255; 3]),
            colors: colors
                .map(|[red, green, blue, alpha]| {
                    let [red, green, blue] = [red, green, blue].map(|x| color[usize::from(x)]);
                    [red, green, blue, f32::from(alpha) * (1.0 / 255.0)]
                })
                .collect(),
        })
    }

    /// The numbers of the vertices of all triangles. Wrong ones are reported and become 0.
    pub fn elements(
        &self,
        vertex_count: usize,
        mut warn: impl FnMut(Problem),
    ) -> Result<Vec<i32>, Problem> {
        self.table::<12>(Lump::Triangles, size_problem!("Triangles"))?;
        let table = self.table::<4>(Lump::Triangles, size_problem!("Triangles"))?;
        if vertex_count == 0 {
            if !table.is_empty() {
                warn(Problem {
                    before: "Mod_Q3BSP_LoadTriangles: ",
                    ..Problem::new(
                        Subject::Model,
                        " has triangles but no vertexes, broken compiler, ignoring problem\n",
                    )
                });
            }
            return Ok(Vec::new());
        }
        let check = |record: Record<4, false>| {
            let value = record.int(0);
            if usize::try_from(value).is_ok_and(|value| value < vertex_count) {
                return value;
            }
            warn(Problem::new(
                Subject::Nothing,
                format!(
                    "Mod_Q3BSP_LoadTriangles: invalid vertexindex {value} ({vertex_count} \
                     vertices), setting to 0\n"
                ),
            ));
            0
        };
        Ok(table.iter().map(check).collect())
    }

    /// The world and the parts that can move.
    pub fn models(&self, counts: &Counts) -> Result<Vec<Submodel>, Problem> {
        let table = self.table::<40>(Lump::Models, size_problem!("Models"))?;
        let read = |record: Record<40, false>| {
            let faces = [record.int(24), record.int(28)];
            let brushes = [record.int(32), record.int(36)];
            Ok(Submodel {
                bounds: [record.vector(0), record.vector(12)],
                faces: Part::new("Models", "face", faces, (counts.surfaces, "faces"))?,
                brushes: Part::new("Models", "brush", brushes, (counts.brushes, "brushes"))?,
            })
        };
        table.iter().map(read).collect()
    }

    /// The numbers of the brushes in the leafs.
    pub fn leaf_brushes(&self, counts: &Counts) -> Result<Vec<i32>, Problem> {
        let table = self.table::<4>(Lump::LeafBrushes, size_problem!("LeafBrushes"))?;
        let check = |record: Record<4, false>| {
            let (value, of) = (record.int(0), (counts.brushes, "brushes"));
            number("LeafBrushes", "brush index", value, of).map(|_| value)
        };
        table.iter().map(check).collect()
    }

    /// The numbers of the faces in the leafs.
    pub fn leaf_faces(&self, counts: &Counts) -> Result<Vec<i32>, Problem> {
        let table = self.table::<4>(Lump::LeafFaces, size_problem!("LeafFaces"))?;
        let check = |record: Record<4, false>| {
            let (value, of) = (record.int(0), (counts.surfaces, "faces"));
            number("LeafFaces", "face index", value, of).map(|_| value)
        };
        table.iter().map(check).collect()
    }

    /// The leafs.
    pub fn leafs(&self, counts: &Counts) -> Result<Vec<Leaf>, Problem> {
        let table = self.table::<48>(Lump::Leafs, size_problem!("Leafs"))?;
        let read = |record: Record<48, false>| {
            let corner = |at: usize, by: f32| [0, 4, 8].map(|i| record.int(at + i) as f32 + by);
            let faces = [record.int(32), record.int(36)];
            let brushes = [record.int(40), record.int(44)];
            let of_faces = (counts.leaf_faces, "leafsurfaces");
            let of_brushes = (counts.leaf_brushes, "leafbrushes");
            Ok(Leaf {
                cluster: record.int(0),
                area: record.int(4),
                bounds: [corner(8, -1.0), corner(20, 1.0)],
                faces: Part::new("Leafs", "leafsurface", faces, of_faces)?,
                brushes: Part::new("Leafs", "leafbrush", brushes, of_brushes)?,
            })
        };
        table.iter().map(read).collect()
    }

    /// The nodes of the tree. The first one is at the top.
    pub fn nodes(&self, counts: &Counts) -> Result<Vec<Node>, Problem> {
        let table = self.table::<36>(Lump::Nodes, size_problem!("Nodes"))?;
        if table.is_empty() {
            return Err(Problem {
                before: "Mod_Q3BSP_LoadNodes: missing BSP tree in ",
                ..Problem::new(Subject::Model, "")
            });
        }
        let child = |value: i32| {
            if value >= 0 {
                let nodes = (table.len(), "nodes");
                number("Nodes", "child node index", value, nodes).map(Child::Node)
            } else {
                let leafs = (counts.leafs, "leafs");
                number("Nodes", "child leaf index", -1 - value, leafs).map(Child::Leaf)
            }
        };
        let read = |record: Record<36, false>| {
            // Unlike for leafs, these are added before the conversion.
            let corner =
                |at: usize, by: i32| [0, 4, 8].map(|i| record.int(at + i).wrapping_add(by) as f32);
            let planes = (counts.planes, "planes");
            Ok(Node {
                plane: number("Nodes", "planeindex", record.int(0), planes)?,
                children: [child(record.int(4))?, child(record.int(8))?],
                bounds: [corner(12, -1), corner(24, 1)],
            })
        };
        table.iter().map(read).collect()
    }

    /// The pixels of all lightmaps, with 128 by 128 of them for each, and three bytes for a pixel.
    pub fn lightmaps(&self) -> Result<&'a [u8], Problem> {
        let problem = size_problem!("Lightmaps");
        Ok(self.table::<49152>(Lump::Lightmaps, problem)?.bytes())
    }

    /// The samples of the light in the map.
    pub fn light_samples(&self) -> Result<Vec<LightSample>, Problem> {
        let table = self.table::<8>(Lump::LightGrid, size_problem!("LightGrid"))?;
        Ok(table.iter().map(|record| record.bytes(0)).collect())
    }

    /// The visibility data. `clusters` has the clusters of all leafs, because maps for which it
    /// wasn't calculated can have them, too.
    pub fn visibility(
        &self,
        clusters: impl Iterator<Item = i32>,
    ) -> Result<Visibility<'a>, Problem> {
        let data = self.lump(Lump::Visibility);
        let (clusters, size, bits) = if data.is_empty() {
            let count = clusters.map(|i| i64::from(i) + 1).fold(1, i64::max);
            (count, (count + 7) / 8, None)
        } else {
            let header = File::<false>(data).record::<8>(0);
            let Some(header) = header.filter(|_| data.len() >= 9) else {
                return Err(size_problem!("PVS"));
            };
            let [clusters, size] = [0, 4].map(|at| i64::from(header.int(at)));
            if size < (clusters + 7) / 8 {
                return invalid(format!(
                    "PVS: (chainlength = {size}) < ((numclusters = {clusters}) + 7) / 8"
                ));
            }
            let total = clusters * size;
            let bits = data[8..].get(..usize::try_from(total).unwrap_or(usize::MAX));
            if bits.is_none() || clusters < 0 || size < 0 {
                return invalid(format!(
                    "PVS: lump too small ((numclusters = {clusters}) * (chainlength = {size}) + \
                     sizeof(q3dpvs_t) == {} bytes, lump is {} bytes)",
                    total + 8,
                    data.len()
                ));
            }
            (clusters, size, bits)
        };
        if clusters * size > i64::from(i32::MAX) {
            return Err(Problem::damaged());
        }
        Ok(Visibility {
            clusters: clusters as i32,
            size: size as i32,
            bits,
        })
    }
}

/// What the entity for the world says about how to load the map.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorldSettings {
    /// All texts about the distance between samples of light.
    pub grid_size: Vec<Vec<u8>>,
    /// Whether every second lightmap has the direction of the light, and if so, whether that is
    /// relative to the model and not to the surface.
    pub deluxe: Option<bool>,
}

impl WorldSettings {
    /// Reads the first entity. `next` gives its words.
    pub fn read(mut next: impl FnMut() -> Option<Vec<u8>>) -> Self {
        let mut settings = Self::default();
        if next().is_none_or(|word| !word.starts_with(b"{")) {
            return settings;
        }
        while let Some(mut key) = next().filter(|word| !word.starts_with(b"}")) {
            if key.first() == Some(&b'_') {
                key.remove(0);
            }
            key.truncate(127);
            while key.last() == Some(&b' ') {
                key.pop();
            }
            let Some(value) = next() else {
                break;
            };
            if key.eq_ignore_ascii_case(b"gridsize") {
                settings.grid_size.push(value);
            } else if key == b"deluxeMaps" {
                match value.as_slice() {
                    b"1" => settings.deluxe = Some(true),
                    b"2" => settings.deluxe = Some(false),
                    _ => {}
                }
            }
        }
        settings
    }
}
