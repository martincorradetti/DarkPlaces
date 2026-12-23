//! WAD files: archives of images from Quake and Half-Life.
//!
//! They come from downloads, so nothing in them can be trusted.

use crate::palette::{Bgra, read};

/// A name in a WAD file. Shorter names are filled up with zeros.
pub type Name = [u8; 16];

/// Prepares a name for a search: small letters, at most 16 of them.
pub fn clean(name: impl IntoIterator<Item = u8>) -> Name {
    let mut clean = [0; 16];
    let name = name.into_iter().take_while(|&c| c != 0);
    for (to, from) in clean.iter_mut().zip(name) {
        *to = from.to_ascii_lowercase();
    }
    clean
}

/// The `N`th number, 32 bits each.
fn number<const N: usize>(bytes: &[u8]) -> Option<i32> {
    let bytes = bytes.get(4 * N..)?.first_chunk()?;
    Some(i32::from_le_bytes(*bytes))
}

/// The start of a WAD file, after the four letters that tell its version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    /// How many entries there should be.
    pub count: i32,
    /// Where the list of entries starts.
    pub table: i32,
}

impl Header {
    /// The size in the file, with the version.
    pub const SIZE: usize = 12;

    /// Reads it. `None` if the file is too short.
    pub fn read(file: &[u8]) -> Option<Self> {
        Some(Self {
            count: number::<1>(file)?,
            table: number::<2>(file)?,
        })
    }
}

/// An entry of a WAD file, which is usually an image.
#[derive(Clone, Copy, Debug)]
pub struct Entry {
    name: Name,
    /// Where it starts.
    pub position: i32,
    /// How many bytes it has in the file.
    pub stored: i32,
    /// How many bytes it would have without compression. Nothing supports that, so
    /// both sizes should be equal.
    pub size: i32,
}

impl Entry {
    /// The size of an entry in the list.
    pub const SIZE: usize = 32;

    /// Reads the list of entries, up to the last complete one.
    pub fn read_all(table: &[u8]) -> Vec<Self> {
        table
            .chunks_exact(Self::SIZE)
            .map(|entry| Self {
                name: clean(entry[16..].iter().copied()),
                position: number::<0>(entry).unwrap_or(0),
                stored: number::<1>(entry).unwrap_or(0),
                size: number::<2>(entry).unwrap_or(0),
            })
            .collect()
    }
}

/// The first entry with a name. Names without a zero at the end aren't valid, and
/// never found.
pub fn find<'a>(entries: &'a [Entry], name: &Name) -> Option<&'a Entry> {
    if name[15] != 0 {
        return None;
    }
    entries.iter().find(|entry| entry.name == *name)
}

/// The file `gfx.wad` of Quake, with the pictures of the menu and the status bar.
#[derive(Debug)]
pub struct Pictures {
    file: Vec<u8>,
    entries: Vec<Entry>,
}

impl Pictures {
    /// Reads the list of entries. `None` if this isn't such a file. Entries that would
    /// be beyond the end are left out.
    pub fn new(file: Vec<u8>) -> Option<Self> {
        if !file.starts_with(b"WAD2") {
            return None;
        }
        let entries = Self::table(&file).map_or_else(Vec::new, Entry::read_all);
        Some(Self { file, entries })
    }

    fn table(file: &[u8]) -> Option<&[u8]> {
        let header = Header::read(file)?;
        let table = file.get(usize::try_from(header.table).ok()?..)?;
        let size = usize::try_from(header.count)
            .ok()?
            .saturating_mul(Entry::SIZE);
        Some(&table[..size.min(table.len())])
    }

    /// Finds an entry. Returns what is in the file from there on, and the size of the
    /// entry. The size is never more than there is, but negative if the file says so.
    pub fn find(&self, name: &Name) -> Option<(&[u8], i64)> {
        let entry = find(&self.entries, name)?;
        let data = self.file.get(usize::try_from(entry.position).ok()?..)?;
        Some((data, i64::from(entry.size).min(data.len() as i64)))
    }
}

/// The start of a texture from Half-Life: its name, its size, and where to find it in
/// four sizes. At the end of a file, the numbers that are missing are -1.
#[derive(Clone, Copy, Debug)]
pub struct TextureHeader {
    transparent: bool,
    /// The width in pixels, not checked.
    pub width: i32,
    /// The height in pixels, not checked.
    pub height: i32,
    levels: [i32; 4],
}

impl TextureHeader {
    /// The size in the file.
    pub const SIZE: usize = 40;

    /// Reads it from the start of a texture.
    pub fn read(texture: &[u8]) -> Self {
        Self {
            transparent: texture.first() == Some(&b'{'),
            width: number::<4>(texture).unwrap_or(-1),
            height: number::<5>(texture).unwrap_or(-1),
            levels: [
                number::<6>(texture).unwrap_or(-1),
                number::<7>(texture).unwrap_or(-1),
                number::<8>(texture).unwrap_or(-1),
                number::<9>(texture).unwrap_or(-1),
            ],
        }
    }

    /// Finds the image. `None` if anything about it looks wrong.
    pub fn image(self, texture: &[u8]) -> Option<Image<'_>> {
        let Self { width, height, .. } = self;
        if !(0..=4096).contains(&width) || !(0..=4096).contains(&height) {
            return None;
        }
        // Each size is half as wide and high as the one before. The number of pixels is
        // rounded in this way by the engine; what others do doesn't matter.
        let mut expected = Self::SIZE as i32;
        for (level, start) in self.levels.into_iter().enumerate() {
            if start != expected {
                return None;
            }
            let divisor = 1 << level;
            expected += width / divisor * height / divisor;
        }
        // The colors are behind the smallest size and their number.
        let palette = read(texture.get(expected as usize + 2..)?)?;
        let size = (width * height) as usize;
        Some(Image {
            pixels: texture.get(Self::SIZE..)?.get(..size)?,
            palette,
            transparent: self.transparent,
        })
    }
}

/// The image of a texture from Half-Life.
#[derive(Debug)]
pub struct Image<'a> {
    pixels: &'a [u8],
    palette: [[u8; 3]; 256],
    transparent: bool,
}

impl Image<'_> {
    /// How many pixels it has.
    pub fn len(&self) -> usize {
        self.pixels.len()
    }

    /// Whether it has no pixels.
    pub fn is_empty(&self) -> bool {
        self.pixels.is_empty()
    }

    /// The colors of the pixels, row by row. If the name of the texture starts with a
    /// brace, the last color is invisible.
    pub fn colors(&self) -> impl Iterator<Item = Bgra> {
        let mut colors = self.palette.map(|color| crate::palette::bgra(color, 255));
        if self.transparent {
            colors[255] = 0;
        }
        self.pixels
            .iter()
            .map(move |&pixel| colors[usize::from(pixel)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(id: &[u8; 4], numbers: [i32; 2], rest: &[u8]) -> Vec<u8> {
        [&id[..], numbers.map(i32::to_le_bytes).as_flattened(), rest].concat()
    }

    fn entry(name: &[u8], numbers: [i32; 3]) -> Vec<u8> {
        let mut bytes = numbers.map(i32::to_le_bytes).concat();
        bytes.extend([0; 4]);
        bytes.extend(name);
        bytes.resize(Entry::SIZE, 0);
        bytes
    }

    #[test]
    fn names_are_cut_and_lowered() {
        assert_eq!(clean(*b"ConChars\0X"), *b"conchars\0\0\0\0\0\0\0\0");
        assert_eq!(clean(*b"0123456789ABCDEFG"), *b"0123456789abcdef");
    }

    #[test]
    fn sizes_and_places_stay_inside_of_the_file() {
        let data = b"picture";
        let entries = [
            entry(b"GOOD", [12, 4, 4]),
            entry(b"large", [14, 4, 1000]),
            entry(b"negative", [12, 4, -1]),
            entry(b"before", [-1, 4, 4]),
            entry(b"behind", [5000, 4, 4]),
        ]
        .concat();
        let pictures = |count, table| {
            let rest = [&data[..], &entries].concat();
            Pictures::new(file(b"WAD2", [count, table], &rest)).unwrap()
        };
        let all = pictures(i32::MAX, 19);
        let find = |name: &[u8]| all.find(&clean(name.iter().copied()));
        let (found, size) = find(b"good").unwrap();
        assert_eq!((&found[..4], size), (&b"pict"[..], 4));
        let (found, size) = find(b"large").unwrap();
        assert_eq!((&found[..5], size), (&b"cture"[..], found.len() as i64));
        assert_eq!(find(b"negative").unwrap().1, -1);
        assert!(find(b"before").is_none() && find(b"behind").is_none());
        // The list has other limits.
        for (count, table) in [(5, -1), (5, 5000), (-1, 19), (0, 19)] {
            assert!(pictures(count, table).find(&clean(*b"good")).is_none());
        }
        assert!(Pictures::new(b"WAD2".to_vec()).is_some());
        assert!(Pictures::new(b"WAD3 and more".to_vec()).is_none());
    }

    #[test]
    fn textures_need_all_their_bytes() {
        let numbers = [8, 8, 40, 104, 120, 124_i32];
        let mut texture = b"{fence\0\0\0\0\0\0\0\0\0\0".to_vec();
        texture.extend(numbers.map(i32::to_le_bytes).as_flattened());
        texture.extend([1; 63]);
        texture.push(255);
        texture.extend([0; 16 + 4 + 1 + 2]);
        texture.extend((0..768).map(|i| i as u8));
        let header = TextureHeader::read(&texture);
        let image = header.image(&texture).unwrap();
        let colors: Vec<_> = image.colors().map(Bgra::to_ne_bytes).collect();
        assert_eq!((image.len(), colors[0]), (64, [5, 4, 3, 255]));
        assert_eq!(colors[63], [0; 4]);
        texture.pop();
        assert!(header.image(&texture).is_none());
        assert!(TextureHeader::read(&[]).image(&[]).is_none());
    }
}
