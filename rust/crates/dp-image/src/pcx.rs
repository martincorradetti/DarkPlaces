//! Images in the PCX format, with 256 colors.

use crate::palette;
use crate::pixels::Pixel;

/// The size of the start of a file, and of the palette at its end.
const HEADER: usize = 128;
const PALETTE: usize = 768;

/// An image. Its size can be anything that fits in the file, also negative.
#[derive(Clone, Copy, Debug)]
pub struct Image<'a> {
    /// The width in pixels.
    pub width: i32,
    /// The height in pixels.
    pub height: i32,
    supported: bool,
    data: &'a [u8],
    palette: &'a [u8; PALETTE],
}

impl<'a> Image<'a> {
    /// Reads the start of a file. `None` if it is too short.
    pub fn new(file: &'a [u8]) -> Option<Self> {
        let (rest, palette) = file.split_last_chunk()?;
        let (header, data) = rest.split_first_chunk::<HEADER>()?;
        let number =
            |place: usize| i32::from(u16::from_le_bytes([header[place], header[place + 1]]));
        Some(Self {
            width: number(8) + 1 - number(4),
            height: number(10) + 1 - number(6),
            // The format, its version, packed, 8 bits for each pixel.
            supported: header.starts_with(&[10, 5, 1, 8]),
            data,
            palette,
        })
    }

    /// Whether the format is known, and the image has some pixels, but not too many.
    pub fn is_valid(&self, most: i32) -> bool {
        let sizes = 1..=most;
        self.supported && sizes.contains(&self.width) && sizes.contains(&self.height)
    }

    /// Reads a valid image. What is missing has the first color.
    pub fn read(&self, out: &mut [Pixel]) {
        let colors = palette::read(self.palette).unwrap_or([[0; 3]; 256]);
        let colors = colors.map(|[red, green, blue]| [blue, green, red, 255]);
        let width = self.width as usize;
        let mut data = self.data.iter();
        out.fill(colors[0]);
        for row in out.chunks_exact_mut(width) {
            let mut x = 0;
            while x < width {
                let Some((color, count)) = group(&mut data) else {
                    return;
                };
                // Groups that are too long are common enough.
                let end = width.min(x + count);
                row[x..end].fill(colors[usize::from(color)]);
                x = end;
            }
        }
    }

    /// Reads a valid image without its palette, cut or filled up to another size. Returns whether
    /// nothing is wrong with it.
    pub fn read_cut(&self, out: &mut [u8], out_width: usize) -> bool {
        let (width, height) = (self.width as usize, self.height as usize);
        let mut data = self.data.iter();
        for (y, row) in out.chunks_exact_mut(out_width.max(1)).enumerate() {
            if data.as_slice().is_empty() {
                break;
            }
            if y >= height {
                row.fill(0);
                continue;
            }
            let mut x = 0;
            while x < width {
                let Some((color, count)) = group(&mut data).filter(|(_, count)| x + count <= width)
                else {
                    return false;
                };
                let end = out_width.min(x + count);
                if let Some(pixels) = row.get_mut(x..end) {
                    pixels.fill(color);
                }
                x += count;
            }
            if let Some(rest) = row.get_mut(x..) {
                rest.fill(0);
            }
        }
        true
    }
}

/// Reads some equal pixels, or none.
fn group(data: &mut core::slice::Iter<'_, u8>) -> Option<(u8, usize)> {
    let &byte = data.next()?;
    if byte < 0xc0 {
        return Some((byte, 1));
    }
    data.next().map(|&color| (color, usize::from(byte & 0x3f)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(width: u16, height: u16, data: &[u8]) -> Vec<u8> {
        let mut file = vec![10, 5, 1, 8, 0, 0, 0, 0];
        file.extend((width - 1).to_le_bytes());
        file.extend((height - 1).to_le_bytes());
        file.resize(HEADER, 0);
        file.extend(data);
        file.extend((0..768).map(|i| (i / 3) as u8));
        file
    }

    #[test]
    fn groups_are_cut_at_the_end_of_rows() {
        let file = file(3, 2, &[0xc2, 200, 9, 0xc5, 7]);
        let image = Image::new(&file).unwrap();
        assert!(image.is_valid(3) && !image.is_valid(2));
        let mut pixels = [[0; 4]; 6];
        image.read(&mut pixels);
        assert_eq!(pixels.map(|pixel| pixel[0]), [200, 200, 9, 7, 7, 7]);
        assert_eq!(pixels[0][3], 255);
        // Here, this is an error.
        assert!(!image.read_cut(&mut [0; 6], 3));
    }

    #[test]
    fn images_get_another_size() {
        let file = file(3, 1, &[1, 2, 3, 4]);
        let image = Image::new(&file).unwrap();
        let mut out = [9; 8];
        assert!(image.read_cut(&mut out, 4));
        assert_eq!(out, [1, 2, 3, 0, 0, 0, 0, 0]);
        let mut out = [9; 2];
        assert!(image.read_cut(&mut out, 2));
        assert_eq!(out, [1, 2]);
        assert!(image.read_cut(&mut [], 0));
        assert!(Image::new(&file[1..]).is_some() && Image::new(&file[5..]).is_none());
    }
}
