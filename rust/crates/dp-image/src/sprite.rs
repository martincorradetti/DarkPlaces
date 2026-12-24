//! Sprites: pictures that stand in the world and mostly turn to the viewer.
//!
//! Those of Quake and Half-Life contain their pictures, those of Quake 2 only the names of
//! them. Everything here that can fail returns `None` if a file is too short for what it
//! says.
//!
//! The engine adds a zero to the end of each file, which has to be included in what is
//! read here.

use core::ffi::CStr;
use core::ops::Range;

use crate::palette::{Bgra, bgra};

/// The most pixels of a picture.
const MAX_PIXELS: usize = i32::MAX as usize / 8;

/// How the pictures of a file are stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Version {
    /// With 256 colors, which aren't in the file.
    Quake,
    /// With 256 colors, which are in the file.
    HalfLife,
    /// With 32 bits for each pixel.
    TrueColor,
}

impl Version {
    /// The version with this number. `None` if there is none.
    pub fn from_number(number: i32) -> Option<Self> {
        match number {
            1 => Some(Self::Quake),
            2 => Some(Self::HalfLife),
            32 => Some(Self::TrueColor),
            _ => None,
        }
    }

    fn bytes_per_pixel(self) -> i64 {
        match self {
            Self::Quake | Self::HalfLife => 1,
            Self::TrueColor => 4,
        }
    }
}

/// How sprites of Half-Life use their colors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Everything is visible.
    Opaque,
    /// The colors are added to what is behind them.
    Additive,
    /// The number of a color is how visible it is.
    IndexAlpha,
    /// The last color is invisible.
    AlphaTest,
}

impl Mode {
    /// The mode with this number. `None` if there is none.
    pub fn from_number(number: i32) -> Option<Self> {
        match number {
            0 => Some(Self::Opaque),
            1 => Some(Self::Additive),
            2 => Some(Self::IndexAlpha),
            3 => Some(Self::AlphaTest),
            _ => None,
        }
    }
}

/// The start of a file, except for its version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    /// How the sprite is turned to the viewer.
    pub kind: i32,
    /// The number of a [`Mode`]. 0 if the version doesn't have it.
    pub mode: i32,
    /// How many scenes there are.
    pub scenes: i32,
    /// Whether all sprites show the same scene at the same time.
    pub sync: i32,
}

/// One picture, or several that are shown one after the other.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scene {
    /// How many pictures there are.
    pub count: i32,
    /// How long to show the first one, in seconds. This is used for all of them.
    pub interval: Option<f32>,
}

/// A picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame<'a> {
    /// The place of the left and the upper edge.
    origin: [i32; 2],
    /// How many pixels it is wide. It can be empty.
    pub width: i32,
    /// How many pixels it is high.
    pub height: i32,
    data: Option<&'a [u8]>,
}

impl<'a> Frame<'a> {
    /// Whether there is nothing to see.
    pub fn is_empty(&self) -> bool {
        self.width <= 0 || self.height <= 0
    }

    /// The pixels as they are in the file, for a picture that isn't empty.
    pub fn data(&self) -> Option<&'a [u8]> {
        self.data
    }

    /// Where the picture goes, seen from the place of the sprite.
    pub fn edges(&self) -> Edges {
        Edges::new(self.origin, self.width, self.height)
    }
}

/// How far a picture goes from the place of the sprite.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edges {
    /// Up.
    pub up: f32,
    /// Also up, so it is usually negative.
    pub down: f32,
    /// To the right, so it is usually negative.
    pub left: f32,
    /// To the right.
    pub right: f32,
}

impl Edges {
    /// The edges for the place of the left and the upper one, and a size.
    pub fn new([left, up]: [i32; 2], width: i32, height: i32) -> Self {
        Self {
            up: up as f32,
            down: up.wrapping_sub(height) as f32,
            left: left as f32,
            right: left.wrapping_add(width) as f32,
        }
    }

    /// The square of the distance to the furthest corner. Whole numbers are enough.
    fn reach(&self) -> i32 {
        let furthest = |a: f32, b: f32| (a * a).max(b * b) as i32;
        furthest(self.left, self.right).saturating_add(furthest(self.up, self.down))
    }
}

/// Finds the radius of a sprite, which contains all its pictures.
#[derive(Clone, Copy, Debug, Default)]
pub struct Radius(f32);

impl Radius {
    /// Adds a picture.
    pub fn add(&mut self, edges: &Edges) {
        self.0 = self.0.max(edges.reach() as f32);
    }

    /// The radius.
    pub fn get(self) -> f32 {
        self.0.sqrt()
    }
}

/// Reads a file of Quake or Half-Life from its start to its end.
#[derive(Clone, Copy, Debug)]
pub struct Reader<'a> {
    file: &'a [u8],
    /// Where to go on. `None` if that is before the start or impossible.
    position: Option<usize>,
}

impl<'a> Reader<'a> {
    /// Reads the version, whose number may be unknown.
    pub fn new(file: &'a [u8]) -> Option<(Self, i32)> {
        let mut reader = Self {
            file,
            position: Some(4),
        };
        let version = reader.int()?;
        Some((reader, version))
    }

    fn bytes<const N: usize>(&mut self) -> Option<[u8; N]> {
        let bytes = *self.file.get(self.position?..)?.first_chunk()?;
        self.skip(N as i64);
        Some(bytes)
    }

    fn int(&mut self) -> Option<i32> {
        self.bytes().map(i32::from_le_bytes)
    }

    /// Skips some bytes, which may be more than there are.
    fn skip(&mut self, count: i64) {
        let count = usize::try_from(count).ok();
        self.position = self.position.zip(count).and_then(|(a, b)| a.checked_add(b));
    }

    /// Reads the rest of the header. This comes first.
    pub fn header(&mut self, version: Version) -> Option<Header> {
        let kind = self.int()?;
        let mode = match version {
            Version::HalfLife => self.int()?,
            Version::Quake | Version::TrueColor => 0,
        };
        // The radius, and the largest width and height.
        self.skip(12);
        let scenes = self.int()?;
        self.skip(4);
        let sync = self.int()?;
        Some(Header {
            kind,
            mode,
            scenes,
            sync,
        })
    }

    /// Reads how many colors a file of Half-Life has. This comes after the header.
    pub fn color_count(&mut self) -> Option<u16> {
        self.bytes().map(u16::from_le_bytes)
    }

    /// Reads 256 colors, which come after their number.
    pub fn palette(&mut self, mode: Mode) -> Option<[Bgra; 256]> {
        let start = self.position?;
        let colors = self.bytes::<768>()?;
        let color = |i: usize| [colors[3 * i], colors[3 * i + 1], colors[3 * i + 2]];
        let last = color(255);
        Some(match mode {
            Mode::Opaque | Mode::Additive => core::array::from_fn(|i| bgra(color(i), 255)),
            // Each of them should be the last color, but only the first one is, as in C.
            // See bug 75 in `KNOWN_BUGS.md`.
            Mode::IndexAlpha => {
                let mut following = self.file[start + 765..].chunks_exact(3);
                core::array::from_fn(|i| {
                    let color = following.next().map_or(last, |c| [c[0], c[1], c[2]]);
                    bgra(color, i as u8)
                })
            }
            Mode::AlphaTest => core::array::from_fn(|i| match i {
                255 => 0,
                _ => bgra(color(i), 255),
            }),
        })
    }

    /// Reads the start of a scene. Its pictures follow.
    pub fn scene(&mut self) -> Option<Scene> {
        if self.int()? == 0 {
            return Some(Scene {
                count: 1,
                interval: Some(0.1),
            });
        }
        let count = self.int()?;
        let interval = Self { ..*self }.bytes().map(f32::from_le_bytes);
        self.skip(4 * i64::from(count));
        (count >= 0).then_some(Scene { count, interval })
    }

    /// Reads a picture.
    pub fn frame(&mut self, version: Version) -> Option<Frame<'a>> {
        let origin = [self.int()?, self.int()?];
        let (width, height) = (self.int()?, self.int()?);
        let start = self.position?;
        // At most 2 to the power of 62.
        let pixels = i64::from(width) * i64::from(height);
        let size = pixels.saturating_mul(version.bytes_per_pixel());
        self.skip(size);
        let frame = Frame {
            origin,
            width,
            height,
            data: None,
        };
        let possible = !frame.is_empty() && pixels <= MAX_PIXELS as i64;
        let data = self
            .position
            .filter(|_| possible)
            .and_then(|end| self.file.get(Range { start, end }));
        Some(Frame { data, ..frame })
    }

    /// Counts the pictures of this many scenes, without looking at the pixels.
    pub fn count_frames(mut self, version: Version, scenes: i32) -> Option<FrameCount> {
        let mut frames = FrameCount { all: 0, last: 0 };
        for _ in 0..scenes {
            let scene = self.scene()?;
            for _ in 0..scene.count {
                self.frame(version)?;
            }
            frames.all = frames.all.checked_add(scene.count)?;
            frames.last = scene.count;
        }
        Some(frames)
    }
}

/// How many pictures a sprite has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameCount {
    /// In all scenes together.
    pub all: i32,
    /// In the last scene.
    pub last: i32,
}

/// Converts pixels to those that the renderer wants. With a palette, there is one byte for
/// each of them, otherwise there are four: red, green, blue and opacity.
pub fn convert(data: &[u8], palette: Option<&[Bgra; 256]>, out: &mut [Bgra]) {
    match palette {
        Some(palette) => {
            for (out, &pixel) in out.iter_mut().zip(data) {
                *out = palette[usize::from(pixel)];
            }
        }
        None => {
            for (out, pixel) in out.iter_mut().zip(data.chunks_exact(4)) {
                *out = bgra([pixel[0], pixel[1], pixel[2]], pixel[3]);
            }
        }
    }
}

/// A file of Quake 2.
#[derive(Clone, Copy, Debug)]
pub struct Quake2<'a> {
    file: &'a [u8],
    /// The version, which should be 2.
    pub version: i32,
    /// How many pictures there are.
    pub frames: i32,
}

impl<'a> Quake2<'a> {
    const HEADER: usize = 12;
    const FRAME: usize = 80;
    /// Where the name is.
    const NAME: usize = 16;

    /// Reads the start of a file.
    pub fn new(file: &'a [u8]) -> Option<Self> {
        let int = |i| Some(i32::from_le_bytes(*file.get(i..)?.first_chunk()?));
        Some(Self {
            file,
            version: int(4)?,
            frames: int(8)?,
        })
    }

    fn frame(&self, index: i32) -> Option<&'a [u8]> {
        let start = usize::try_from(index).ok()?.checked_mul(Self::FRAME)?;
        self.file.get(Self::HEADER..)?.get(start..)
    }

    /// Whether all pictures have a size and a place.
    pub fn is_complete(&self) -> bool {
        self.edges(self.frames.wrapping_sub(1)).is_some()
    }

    /// Where a picture goes, seen from the place of the sprite.
    pub fn edges(&self, index: i32) -> Option<Edges> {
        let start: &[u8; 16] = self.frame(index)?.first_chunk()?;
        let int =
            |i: usize| i32::from_le_bytes([start[i], start[i + 1], start[i + 2], start[i + 3]]);
        let [width, height, x, y] = [0, 4, 8, 12].map(int);
        Some(Edges::new([x.wrapping_neg(), y], width, height))
    }

    /// The name of the file with a picture.
    pub fn name(&self, index: i32) -> Option<&'a CStr> {
        CStr::from_bytes_until_nul(self.frame(index)?.get(Self::NAME..)?).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ints(values: &[i32]) -> Vec<u8> {
        values
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect()
    }

    /// A single picture of 2x1 pixels, and a group of two.
    fn file() -> Vec<u8> {
        let mut file = ints(&[0, 1, 2, 0, 9, 9, 2, 0, 1]);
        file.extend(ints(&[0, -1, 5, 2, 1]));
        file.extend([7, 8]);
        file.extend(ints(&[1, 2]));
        file.extend([0.5_f32, 0.25].map(f32::to_le_bytes).as_flattened());
        file.extend(ints(&[0, 0, 1, 1]));
        file.push(9);
        file.extend(ints(&[0, 0, 0, 0]));
        file.push(0);
        file
    }

    #[test]
    fn pictures_are_read() {
        let file = file();
        let (mut reader, number) = Reader::new(&file).unwrap();
        let version = Version::from_number(number).unwrap();
        let header = reader.header(version).unwrap();
        assert_eq!((header.kind, header.scenes, header.sync), (2, 2, 1));
        assert_eq!(
            reader.count_frames(version, 2),
            Some(FrameCount { all: 3, last: 2 })
        );
        assert_eq!(reader.scene().unwrap().count, 1);
        let frame = reader.frame(version).unwrap();
        assert_eq!(frame.data(), Some(&[7, 8][..]));
        let expected = Edges {
            up: 5.0,
            down: 4.0,
            left: -1.0,
            right: 1.0,
        };
        assert_eq!(frame.edges(), expected);
        let mut radius = Radius::default();
        radius.add(&expected);
        assert_eq!(radius.get(), 26.0_f32.sqrt());
        assert_eq!(reader.scene().unwrap().interval, Some(0.5));
        assert_eq!(reader.frame(version).unwrap().data(), Some(&[9][..]));
        assert!(reader.frame(version).unwrap().is_empty());
        assert!(reader.scene().is_none());
    }

    #[test]
    fn colors_are_converted() {
        let color = |bytes| Bgra::from_ne_bytes(bytes);
        let mut out = [0; 2];
        convert(&[1, 2, 3, 4, 5, 6, 7, 8], None, &mut out);
        assert_eq!(out, [color([3, 2, 1, 4]), color([7, 6, 5, 8])]);
        convert(
            &[1, 0],
            Some(&core::array::from_fn(|i| i as Bgra)),
            &mut out,
        );
        assert_eq!(out, [1, 0]);
    }

    #[test]
    fn names_are_found() {
        let mut file = ints(&[0, 2, 1, 4, 6, 1, 2]);
        file.extend(*b"a.pcx\0");
        let sprite = Quake2::new(&file).unwrap();
        assert!(sprite.is_complete());
        assert_eq!(sprite.name(0), Some(c"a.pcx"));
        assert_eq!(sprite.edges(0), Some(Edges::new([-1, 2], 4, 6)));
        assert_eq!(sprite.edges(1), None);
    }
}
