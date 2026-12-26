//! Images in the TGA format, which nearly all games for this engine use.

use core::fmt;

use crate::pixels::Pixel;

/// The start of a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    /// The size of a comment behind this.
    comment: u8,
    /// If it isn't 0, a palette follows, even if the image doesn't use it.
    has_palette: u8,
    kind: u8,
    palette_start: u16,
    palette_length: u16,
    palette_bits: u8,
    x: u16,
    y: u16,
    /// The width in pixels, not checked.
    pub width: u16,
    /// The height in pixels, not checked.
    pub height: u16,
    pixel_bits: u8,
    attributes: u8,
}

impl Header {
    const SIZE: usize = 18;

    /// Reads it. `None` if the file ends here or earlier.
    pub fn read(file: &[u8]) -> Option<Self> {
        let (start, rest) = file.split_first_chunk::<{ Self::SIZE }>()?;
        if rest.is_empty() {
            return None;
        }
        let number = |place| u16::from_le_bytes([start[place], start[place + 1]]);
        Some(Self {
            comment: start[0],
            has_palette: start[1],
            kind: start[2],
            palette_start: number(3),
            palette_length: number(5),
            palette_bits: start[7],
            x: number(8),
            y: number(10),
            width: number(12),
            height: number(14),
            pixel_bits: start[16],
            attributes: start[17],
        })
    }

    /// Finds the pixels in the file that this comes from.
    pub fn image(self, file: &[u8]) -> Result<Image<'_>, Problem> {
        let problem = |cause| Problem {
            cause,
            header: self,
        };
        if !(1..=32768).contains(&self.width) || !(1..=32768).contains(&self.height) {
            return Err(problem(Cause::Size));
        }
        let start = Self::SIZE + usize::from(self.comment);
        let mut data = file.get(start..).unwrap_or(&[]);
        let mut palette = [[0; 4]; 256];
        if self.has_palette != 0 {
            let colors = palette
                .get_mut(..usize::from(self.palette_length))
                .ok_or(problem(Cause::PaletteLength))?;
            if self.palette_start != 0 {
                return Err(problem(Cause::PaletteStart));
            }
            data = match self.palette_bits {
                24 => read_palette::<3>(colors, data),
                32 => read_palette::<4>(colors, data),
                _ => return Err(problem(Cause::PaletteBits)),
            };
        }
        let direct = match self.kind & !PACKED {
            2 if matches!(self.pixel_bits, 24 | 32) => true,
            2 => return Err(problem(Cause::DirectBits)),
            1 | 3 if self.pixel_bits != 8 => return Err(problem(Cause::IndexedBits)),
            1 => false,
            3 => {
                palette = std::array::from_fn(|i| [i as u8, i as u8, i as u8, 255]);
                false
            }
            _ => return Err(problem(Cause::Kind)),
        };
        if self.attributes & 0x10 != 0 {
            return Err(problem(Cause::Origin));
        }
        let alpha = match self.attributes & 0x0f {
            0 => false,
            8 => true,
            _ => return Err(problem(Cause::AlphaBits)),
        };
        let pixels = match (direct, self.pixel_bits, alpha) {
            (false, ..) => Pixels::Indexed(Box::new(palette)),
            (true, 32, true) => Pixels::Alpha,
            (true, 32, false) => Pixels::Unused,
            _ => Pixels::Opaque,
        };
        Ok(Image {
            header: self,
            pixels,
            data,
        })
    }
}

/// Reads colors, and returns what is behind them. If the file is too short, the rest is black.
fn read_palette<'a, const N: usize>(palette: &mut [Pixel], data: &'a [u8]) -> &'a [u8] {
    let size = N * palette.len();
    let (colors, rest) = data.split_at_checked(size).unwrap_or((data, &[]));
    let mut bytes = colors.iter().copied().chain(core::iter::repeat(0));
    for color in palette {
        color[3] = 255;
        for (part, byte) in color[..N].iter_mut().zip(&mut bytes) {
            *part = byte;
        }
    }
    rest
}

/// A flag of the kind: equal pixels are stored once.
const PACKED: u8 = 8;

/// Why an image can't be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cause {
    Size,
    PaletteLength,
    PaletteStart,
    PaletteBits,
    DirectBits,
    IndexedBits,
    Kind,
    Origin,
    AlphaBits,
}

/// Why an image can't be read, as a message for the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Problem {
    cause: Cause,
    header: Header,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Header {
            comment,
            has_palette,
            kind,
            palette_start,
            palette_length,
            palette_bits,
            x,
            y,
            width,
            height,
            pixel_bits,
            attributes,
        } = self.header;
        f.write_str("LoadTGA: ")?;
        f.write_str(match self.cause {
            Cause::Size => "invalid size",
            Cause::PaletteLength => "only up to 256 colormap_length supported",
            Cause::PaletteStart => "colormap_index not supported",
            Cause::PaletteBits => "Only 32 and 24 bit colormap_size supported",
            Cause::DirectBits => {
                "only 24bit and 32bit pixel sizes supported for type 2 and type 10 images"
            }
            Cause::IndexedBits => {
                "only 8bit pixel size for type 1, 3, 9, and 11 images supported"
            }
            Cause::Kind => {
                "Only type 1, 2, 3, 9, 10, and 11 targa RGB images supported, image_type = "
            }
            Cause::Origin => {
                "origin must be in top left or bottom left, top right and bottom right are not supported"
            }
            Cause::AlphaBits => "only 0 or 8 attribute (alpha) bits supported",
        })?;
        if self.cause == Cause::Kind {
            write!(f, "{kind}")?;
        }
        writeln!(f)?;
        if matches!(self.cause, Cause::Origin | Cause::AlphaBits) {
            return Ok(());
        }
        writeln!(f, "TargaHeader:")?;
        writeln!(f, "uint8 id_length = {comment};")?;
        writeln!(f, "uint8 colormap_type = {has_palette};")?;
        writeln!(f, "uint8 image_type = {kind};")?;
        writeln!(f, "uint16 colormap_index = {palette_start};")?;
        writeln!(f, "uint16 colormap_length = {palette_length};")?;
        writeln!(f, "uint8 colormap_size = {palette_bits};")?;
        writeln!(f, "uint16 x_origin = {x};")?;
        writeln!(f, "uint16 y_origin = {y};")?;
        writeln!(f, "uint16 width = {width};")?;
        writeln!(f, "uint16 height = {height};")?;
        writeln!(f, "uint8 pixel_size = {pixel_bits};")?;
        writeln!(f, "uint8 attributes = {attributes};")
    }
}

/// How pixels are stored.
#[derive(Debug)]
enum Pixels {
    /// As places in this palette.
    Indexed(Box<[Pixel; 256]>),
    /// As three bytes.
    Opaque,
    /// As four bytes. The last one means nothing.
    Unused,
    /// As four bytes.
    Alpha,
}

/// An image that can be read.
#[derive(Debug)]
pub struct Image<'a> {
    header: Header,
    pixels: Pixels,
    data: &'a [u8],
}

impl Image<'_> {
    /// Reads all pixels, which have to be invisible before. Without a palette for an image that
    /// needs one, they stay so, and also if the file is too short. If only a part can be read,
    /// this returns `false`.
    pub fn read(&self, out: &mut [Pixel]) -> bool {
        let opaque = |blue, green, red| [blue, green, red, 255];
        match &self.pixels {
            Pixels::Indexed(palette) => self.read_with(out, |&[i]| palette[usize::from(i)]),
            Pixels::Opaque => self.read_with(out, |&[b, g, r]| opaque(b, g, r)),
            Pixels::Unused => self.read_with(out, |&[b, g, r, _]| opaque(b, g, r)),
            Pixels::Alpha => self.read_with(out, |&pixel| pixel),
        }
    }

    fn read_with<const N: usize>(
        &self,
        out: &mut [Pixel],
        pixel: impl Fn(&[u8; N]) -> Pixel,
    ) -> bool {
        let width = usize::from(self.header.width);
        // The first row is at the bottom if this flag is missing.
        let upwards = self.header.attributes & 0x20 == 0;
        let last = out.len() / width - 1;
        let place = |y| width * if upwards { last - y } else { y };
        let mut data = self.data;

        if self.header.kind & PACKED == 0 {
            if let Some(data) = data.get(..N * out.len()) {
                for (y, row) in data.chunks_exact(N * width).enumerate() {
                    read_pixels(&mut out[place(y)..][..width], row, &pixel);
                }
            }
            return true;
        }
        (0..=last).all(|y| unpack(&mut out[place(y)..][..width], &mut data, &pixel).is_some())
    }
}

fn read_pixels<const N: usize>(out: &mut [Pixel], data: &[u8], pixel: impl Fn(&[u8; N]) -> Pixel) {
    for (out, bytes) in out.iter_mut().zip(data.chunks_exact(N)) {
        if let Some(bytes) = bytes.first_chunk() {
            *out = pixel(bytes);
        }
    }
}

/// Reads one row with groups of equal or different pixels. `None` if a group doesn't fit into the
/// row, or the file ends.
fn unpack<const N: usize>(
    mut row: &mut [Pixel],
    data: &mut &[u8],
    pixel: impl Fn(&[u8; N]) -> Pixel,
) -> Option<()> {
    while !row.is_empty() {
        let (&control, rest) = data.split_first()?;
        let count = usize::from(control & 0x7f) + 1;
        let equal = control & 0x80 != 0;
        let (bytes, rest) = rest.split_at_checked(if equal { N } else { N * count })?;
        let (group, after) = row.split_at_mut_checked(count)?;
        if equal {
            group.fill(pixel(bytes.first_chunk()?));
        } else {
            read_pixels(group, bytes, &pixel);
        }
        (*data, row) = (rest, after);
    }
    Some(())
}

/// The start of a file that isn't packed, with the first row at the bottom.
pub fn header(width: u16, height: u16, alpha: bool) -> [u8; Header::SIZE] {
    let mut header = [0; Header::SIZE];
    header[2] = 2;
    header[12..14].copy_from_slice(&width.to_le_bytes());
    header[14..16].copy_from_slice(&height.to_le_bytes());
    (header[16], header[17]) = if alpha { (32, 8) } else { (24, 0) };
    header
}

/// Makes a file. The opacity is only a part of it if anything isn't completely opaque. The header
/// has only 16 bits for each size.
pub fn write(width: usize, height: usize, pixels: &[Pixel]) -> Vec<u8> {
    let alpha = pixels.iter().any(|pixel| pixel[3] < 255);
    let header = header(width as u16, height as u16, alpha);
    let used = if alpha { 4 } else { 3 };
    let mut file = Vec::with_capacity(header.len() + used * pixels.len());
    file.extend(header);
    for row in pixels.chunks(width.max(1)).rev() {
        if alpha {
            file.extend_from_slice(row.as_flattened());
        } else {
            file.extend(
                row.iter()
                    .flat_map(|&[blue, green, red, _]| [blue, green, red]),
            );
        }
    }
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(file: &[u8]) -> Option<(Vec<Pixel>, bool)> {
        let header = Header::read(file)?;
        let image = header.image(file).ok()?;
        let mut pixels = vec![[0; 4]; usize::from(header.width) * usize::from(header.height)];
        let complete = image.read(&mut pixels);
        Some((pixels, complete))
    }

    #[test]
    fn what_is_written_can_be_read() {
        for alpha in [7, 255] {
            let pixels: Vec<Pixel> = (0..15).map(|i| [i, i + 20, i + 40, alpha]).collect();
            let file = write(5, 3, &pixels);
            assert_eq!(file.len(), 18 + if alpha == 7 { 60 } else { 45 });
            assert_eq!(read(&file).unwrap(), (pixels, true));
            // Nothing is read if there isn't enough.
            let short = &file[..file.len() - 1];
            assert_eq!(read(short).unwrap(), (vec![[0; 4]; 15], true));
        }
    }

    #[test]
    fn groups_stay_inside_of_rows() {
        let mut file = header(4, 2, false).to_vec();
        file[2] = 10;
        file[17] = 0x20;
        // Three equal and a single pixel, and then too many.
        file.extend([0x82, 1, 2, 3, 0, 4, 5, 6, 0x84, 7, 8, 9]);
        let (pixels, complete) = read(&file).unwrap();
        assert!(!complete);
        let first = [1, 2, 3, 255];
        assert_eq!(pixels[..4], [first, first, first, [4, 5, 6, 255]]);
        assert_eq!(pixels[4..], [[0; 4]; 4]);
    }

    #[test]
    fn palettes_have_three_or_four_bytes() {
        let mut file = header(1, 1, false).to_vec();
        (file[1], file[2], file[16]) = (1, 1, 8);
        (file[5], file[7]) = (2, 24);
        file.extend([1, 2, 3, 4, 5, 6, 1]);
        assert_eq!(read(&file).unwrap(), (vec![[4, 5, 6, 255]], true));
        file[7] = 32;
        file.extend([7, 1]);
        assert_eq!(read(&file).unwrap(), (vec![[5, 6, 1, 7]], true));
    }
}
