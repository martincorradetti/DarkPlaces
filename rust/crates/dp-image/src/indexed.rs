//! Images of Quake and Quake 2, which only have places in a palette of the game.

use crate::pixels::Pixel;

/// The largest width and height of an image.
const LARGEST: i32 = 32768;

fn is_valid(width: i32, height: i32) -> bool {
    (1..=LARGEST).contains(&width) && (1..=LARGEST).contains(&height)
}

/// Replaces places in a palette with its colors.
pub fn color(pixels: &[u8], out: &mut [Pixel], palette: &[Pixel; 256]) {
    for (out, &pixel) in out.iter_mut().zip(pixels) {
        *out = palette[usize::from(pixel)];
    }
}

/// Reads a number at a place that is in the file.
fn number(file: &[u8], place: usize) -> i32 {
    let bytes = file.get(place..).and_then(<[u8]>::first_chunk);
    i32::from_le_bytes(*bytes.unwrap_or(&[0; 4]))
}

/// The start of a texture of Quake 2 (WAL).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wal {
    /// The width in pixels, not checked.
    pub width: i32,
    /// The height in pixels, not checked.
    pub height: i32,
    start: i32,
    /// The next texture of an animation.
    pub next: [u8; 32],
    /// Properties of the surface.
    pub flags: i32,
    /// What is behind the surface.
    pub contents: i32,
    /// How much it shines.
    pub value: i32,
}

impl Wal {
    /// The size in the file.
    const SIZE: usize = 100;

    /// Reads it. `None` if the file is too short.
    pub fn read(file: &[u8]) -> Option<Self> {
        let file = file.get(..Self::SIZE)?;
        // Its name is at the start, and there are three smaller sizes.
        Some(Self {
            width: number(file, 32),
            height: number(file, 36),
            start: number(file, 40),
            next: *file[56..].first_chunk()?,
            flags: number(file, 88),
            contents: number(file, 92),
            value: number(file, 96),
        })
    }

    /// Whether it has some pixels, but not too many.
    pub fn is_valid(&self) -> bool {
        is_valid(self.width, self.height)
    }

    /// The pixels of a valid image, if all are in the file.
    pub fn pixels<'a>(&self, file: &'a [u8]) -> Option<&'a [u8]> {
        let size = self.width as usize * self.height as usize;
        file.get(usize::try_from(self.start).ok()?..)?.get(..size)
    }
}

/// A picture for the menu and the status bar of Quake (LMP).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Picture {
    /// The width in pixels, not checked.
    pub width: i32,
    /// The height in pixels, not checked.
    pub height: i32,
}

impl Picture {
    /// Reads its size. `None` if nothing else is in the file.
    pub fn read(file: &[u8]) -> Option<Self> {
        (file.len() > 8).then(|| Self {
            width: number(file, 0),
            height: number(file, 4),
        })
    }

    /// Whether it has some pixels, but not too many.
    pub fn is_valid(&self) -> bool {
        is_valid(self.width, self.height)
    }

    /// The pixels, if the picture is valid and all are in the file.
    pub fn pixels<'a>(&self, file: &'a [u8]) -> Option<&'a [u8]> {
        if !self.is_valid() {
            return None;
        }
        file.get(8..)?
            .get(..self.width as usize * self.height as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixels_have_to_be_in_the_file() {
        let mut file = [2, 3_i32].map(i32::to_le_bytes).concat();
        assert_eq!(Picture::read(&file), None);
        file.extend([1, 2, 3, 4, 5, 6]);
        let picture = Picture::read(&file).unwrap();
        assert_eq!(picture.pixels(&file), Some(&[1, 2, 3, 4, 5, 6][..]));
        assert_eq!(picture.pixels(&file[..13]), None);
        for sizes in [[0, 3], [-1, 3], [2, 32769], [i32::MIN; 2]] {
            let [width, height] = sizes;
            assert_eq!(Picture { width, height }.pixels(&file), None);
        }
    }

    #[test]
    fn textures_have_a_start() {
        let mut file = vec![0; 104];
        let mut set = |place: usize, number: i32| {
            file[place..place + 4].copy_from_slice(&number.to_le_bytes());
            Wal::read(&file).unwrap().pixels(&file).map(<[u8]>::len)
        };
        set(32, 2);
        assert_eq!(set(36, 2), Some(4));
        assert_eq!(set(40, 100), Some(4));
        for start in [101, 105] {
            assert_eq!(set(40, start), None);
        }
        assert_eq!(Wal::read(&[0; 99]), None);
    }
}
