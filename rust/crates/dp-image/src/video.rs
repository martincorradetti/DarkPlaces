//! Videos in the DPV format.
//!
//! A file has a header and then the frames, each with its size before it. The picture is
//! divided into blocks of 8 by 8 pixels, from left to right and then from top to bottom.
//! Each frame has a bit for each block, which says whether it changes. If it does, it gets up
//! to 128 colors, and each pixel the number of one of them.
//!
//! The sound isn't in the file.
//!
//! Derived from `dpvsimpledecode.c`.

/// The width and height of a block.
const BLOCK: usize = 8;

/// The most colors of a block.
const COLORS: usize = 128;

/// The most bytes of a picture.
const MAX_SIZE: usize = i32::MAX as usize;

/// Why a file can't be shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// It isn't a video in this format.
    Unknown,
    /// It has another version, or none.
    Version,
    /// It ends in its header, or has no frame rate.
    Info,
    /// The picture has no pixels, or 2 GiB or more of them.
    Size,
}

/// What the header says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Info {
    /// How many pixels a picture is wide, at least 1.
    pub width: u16,
    /// How many pixels it is high, at least 1.
    pub height: u16,
    /// How many frames to show in a second, more than 0.
    pub frame_rate: f64,
}

impl Info {
    /// The size of the header.
    pub const SIZE: usize = 22;

    /// Reads the header. `start` is the start of the file, up to [`Self::SIZE`] bytes.
    pub fn read(start: &[u8]) -> Result<Self, Refusal> {
        let rest = start.strip_prefix(b"DPVideo\0").ok_or(Refusal::Unknown)?;
        let rest = rest.strip_prefix(&[0, 1]).ok_or(Refusal::Version)?;
        // The last 4 bytes have no meaning, but they have to be there.
        let &[w0, w1, h0, h1, r0, r1, r2, r3, _, _, _, _] =
            rest.first_chunk::<12>().ok_or(Refusal::Info)?;
        let rate = u32::from_be_bytes([r0, r1, r2, r3]);
        if rate == 0 {
            return Err(Refusal::Info);
        }
        let info = Self {
            width: u16::from_be_bytes([w0, w1]),
            height: u16::from_be_bytes([h0, h1]),
            frame_rate: f64::from(rate) * (1.0 / 65536.0),
        };
        let size = info.pixels().checked_mul(size_of::<u32>());
        match size {
            Some(1..=MAX_SIZE) => Ok(info),
            _ => Err(Refusal::Size),
        }
    }

    /// How many pixels a picture has.
    pub fn pixels(&self) -> usize {
        usize::from(self.width).saturating_mul(self.height.into())
    }

    /// The width divided by the height.
    pub fn aspect_ratio(&self) -> f64 {
        f64::from(self.width) / f64::from(self.height)
    }
}

/// Why there is no other frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// The video is over.
    Regular,
    /// There is something else.
    Damaged,
}

/// The size of the header of a frame.
pub const FRAME_HEADER_SIZE: usize = 8;

/// Reads the header of a frame, which is `None` at the end of the file. Returns how many
/// bytes follow it.
pub fn frame_size(header: Option<[u8; FRAME_HEADER_SIZE]>) -> Result<usize, End> {
    match header {
        Some([b'V', b'I', b'D', b'0', size @ ..]) => {
            // A negative number is an empty frame.
            Ok(usize::try_from(i32::from_be_bytes(size)).unwrap_or(0))
        }
        None | Some([0, ..]) => Err(End::Regular),
        Some(_) => Err(End::Damaged),
    }
}

/// The bits of a frame, from the highest to the lowest of each byte. Zeros follow them.
struct Bits<'a> {
    rest: &'a [u8],
    /// The next bits, from the highest one.
    store: u64,
    /// How many of them are valid. The others are zeros, or the start of `rest`.
    count: u32,
}

impl Bits<'_> {
    /// How many bits there are at least after [`Self::fill`].
    const FILLED: u32 = 56;

    /// Makes sure that there are enough bits for the next few steps.
    #[inline(always)]
    fn fill(&mut self) {
        if let Some(&next) = self.rest.first_chunk() {
            self.store |= u64::from_be_bytes(next) >> self.count;
            let bytes = (63 - self.count) / 8;
            self.rest = &self.rest[bytes as usize..];
            self.count += bytes * 8;
        } else {
            self.fill_from_end();
        }
    }

    #[cold]
    fn fill_from_end(&mut self) {
        while self.count < Self::FILLED {
            if let Some((&next, rest)) = self.rest.split_first() {
                self.store |= u64::from(next) << (56 - self.count);
                self.rest = rest;
            }
            self.count += 8;
        }
    }

    /// The next bits as a number, from 1 to 32 of them. They have to be there.
    #[inline(always)]
    fn take(&mut self, count: u32) -> u32 {
        debug_assert!(count <= self.count);
        let bits = self.store >> (64 - count);
        self.store <<= count;
        self.count -= count;
        bits as u32
    }
}

/// Changes a picture to the next one. `data` is what follows the header of the frame. If
/// that isn't enough, the rest stays as it is. The colors have 8 bits each: red from the 16th
/// bit, green from the 8th, and blue.
pub fn decode(data: &[u8], width: usize, pixels: &mut [u32]) {
    let mut bits = Bits {
        rest: data,
        store: 0,
        count: 0,
    };
    let mut colors = [0; COLORS];
    for rows in pixels.chunks_mut(width * BLOCK) {
        for left in (0..width).step_by(BLOCK) {
            bits.fill();
            if bits.take(1) == 0 {
                continue;
            }
            let size = bits.take(3);
            for color in &mut colors[..1 << size] {
                bits.fill();
                *color = bits.take(24);
            }
            let right = width.min(left + BLOCK);
            for row in rows.chunks_exact_mut(width) {
                let row = &mut row[left..right];
                if size == 0 {
                    row.fill(colors[0]);
                    continue;
                }
                // Enough for 8 pixels with 7 bits.
                bits.fill();
                for pixel in row {
                    *pixel = colors[bits.take(size) as usize % COLORS];
                }
            }
        }
    }
}

/// What is wrong with a description of a pixel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormatProblem {
    /// Red has no bits, or some that aren't next to each other.
    Red,
    /// The same for green.
    Green,
    /// The same for blue.
    Blue,
    /// Some bits belong to more than one color.
    Overlap,
    /// They don't fit into 2 bytes.
    TooLarge,
    /// A pixel has neither 2 nor 4 bytes.
    Bytes,
}

/// Where a color is in a pixel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Channel {
    /// The bits that are lost, and those before the color in what [`decode`] makes.
    loss: u32,
    mask: u32,
    /// The bits before the color in the format.
    shift: u32,
}

impl Channel {
    /// `place` is where the color starts in what [`decode`] makes. `None` if there are other
    /// bits between those of the mask.
    fn new(mask: u32, place: u32) -> Option<Self> {
        let shift = mask.trailing_zeros();
        let count = (mask >> shift).trailing_ones();
        if count != mask.count_ones() {
            return None;
        }
        // Only the highest 8 bits are used.
        let used = count.min(8);
        Some(Self {
            loss: place + (8 - used),
            mask: (1 << used) - 1,
            shift: shift + (count - used),
        })
    }

    #[inline(always)]
    fn convert(self, color: u32) -> u32 {
        ((color >> self.loss) & self.mask) << self.shift
    }
}

/// How the engine wants the pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PixelFormat {
    channels: [Channel; 3],
    is_wide: bool,
}

impl PixelFormat {
    /// What [`decode`] makes, which is also what the engine wants.
    const DECODED: Self = {
        const fn channel(place: u32) -> Channel {
            Channel {
                loss: place,
                mask: 0xff,
                shift: place,
            }
        }
        Self {
            channels: [channel(16), channel(8), channel(0)],
            is_wide: true,
        }
    };

    /// The bits of red, green and blue, and the number of bytes for each pixel.
    pub fn new(masks: [u32; 3], bytes: u32) -> Result<Self, FormatProblem> {
        let [red, green, blue] = masks;
        let problems = [
            FormatProblem::Red,
            FormatProblem::Green,
            FormatProblem::Blue,
        ];
        if let Some(empty) = masks.iter().position(|&mask| mask == 0) {
            return Err(problems[empty]);
        }
        if red & green != 0 || red & blue != 0 || green & blue != 0 {
            return Err(FormatProblem::Overlap);
        }
        match bytes {
            2 if red | green | blue > 0xffff => return Err(FormatProblem::TooLarge),
            2 | 4 => {}
            _ => return Err(FormatProblem::Bytes),
        }
        Ok(Self {
            channels: [
                Channel::new(red, 16).ok_or(FormatProblem::Red)?,
                Channel::new(green, 8).ok_or(FormatProblem::Green)?,
                Channel::new(blue, 0).ok_or(FormatProblem::Blue)?,
            ],
            is_wide: bytes == 4,
        })
    }

    /// The number of bytes of a pixel.
    pub fn bytes(&self) -> usize {
        if self.is_wide { 4 } else { 2 }
    }

    #[inline(always)]
    fn convert(&self, color: u32) -> u32 {
        let [red, green, blue] = self.channels;
        red.convert(color) | green.convert(color) | blue.convert(color)
    }

    /// Writes a picture from [`decode`] into an image where each row starts `step` bytes after
    /// the one before. What is outside of the image is left out.
    pub fn store(&self, pixels: &[u32], width: usize, image: &mut [u8], step: usize) {
        for (y, row) in pixels.chunks_exact(width).enumerate() {
            let Some(image) = image.get_mut(y.saturating_mul(step)..) else {
                return;
            };
            if *self == Self::DECODED {
                for (out, color) in image.chunks_exact_mut(4).zip(row) {
                    out.copy_from_slice(&color.to_ne_bytes());
                }
            } else if self.is_wide {
                for (out, &color) in image.chunks_exact_mut(4).zip(row) {
                    out.copy_from_slice(&self.convert(color).to_ne_bytes());
                }
            } else {
                for (out, &color) in image.chunks_exact_mut(2).zip(row) {
                    out.copy_from_slice(&(self.convert(color) as u16).to_ne_bytes());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BGRA: [u32; 3] = [0xff0000, 0xff00, 0xff];

    fn header(width: u16, height: u16, rate: u32) -> Vec<u8> {
        let size = [width.to_be_bytes(), height.to_be_bytes()].concat();
        [b"DPVideo\0\0\x01", &size[..], &rate.to_be_bytes(), &[9; 4]].concat()
    }

    #[test]
    fn headers_are_read() {
        let info = Info::read(&header(320, 200, 30 << 16 | 1 << 15)).unwrap();
        assert_eq!((info.width, info.height, info.frame_rate), (320, 200, 30.5));
        assert_eq!((info.pixels(), info.aspect_ratio()), (64_000, 1.6));
        assert_eq!(Info::read(&header(0, 200, 1)), Err(Refusal::Size));
        assert_eq!(
            Info::read(&header(u16::MAX, u16::MAX, 1)),
            Err(Refusal::Size)
        );
        assert_eq!(Info::read(&header(320, 200, 0)), Err(Refusal::Info));
        let file = header(320, 200, 1);
        for size in 0..Info::SIZE {
            let expected = match size {
                0..8 => Refusal::Unknown,
                8..10 => Refusal::Version,
                _ => Refusal::Info,
            };
            assert_eq!(Info::read(&file[..size]), Err(expected));
        }
    }

    #[test]
    fn frames_have_a_size() {
        assert_eq!(frame_size(Some(*b"VID0\0\0\x01\x02")), Ok(258));
        assert_eq!(frame_size(Some(*b"VID0\xff\0\0\0")), Ok(0));
        assert_eq!(frame_size(Some(*b"VID1\0\0\0\0")), Err(End::Damaged));
        assert_eq!(frame_size(Some([0; 8])), Err(End::Regular));
        assert_eq!(frame_size(None), Err(End::Regular));
    }

    #[test]
    fn only_some_blocks_change() {
        // 9 x 2 pixels: the first block stays, and the second one, which is 1 pixel wide, gets
        // 2 colors.
        let mut pixels = [7; 18];
        let bits = "0".to_owned() + "1001" + &format!("{:024b}{:024b}", 0x112233, 0x445566) + "10";
        let bits: Vec<u8> = format!("{bits:0<56}")
            .as_bytes()
            .chunks(8)
            .map(|byte| byte.iter().fold(0, |sum, bit| sum << 1 | (bit - b'0')))
            .collect();
        decode(&bits, 9, &mut pixels);
        let mut expected = [7; 18];
        (expected[8], expected[17]) = (0x445566, 0x112233);
        assert_eq!(pixels, expected);
        decode(&[], 9, &mut pixels);
        assert_eq!(pixels, expected);
    }

    #[test]
    fn pixels_are_converted() {
        let colors = [0x123456, 0xffffff];
        assert_eq!(PixelFormat::new(BGRA, 4), Ok(PixelFormat::DECODED));
        let mut image = [0; 8];
        PixelFormat::new(BGRA, 4)
            .unwrap()
            .store(&colors, 2, &mut image, 8);
        let expected = colors.map(u32::to_ne_bytes);
        assert_eq!(image, expected.as_flattened());
        let mut image = [0; 7];
        PixelFormat::new([0xf800, 0x7e0, 0x1f], 2)
            .unwrap()
            .store(&colors, 1, &mut image, 4);
        let [a, b] = 0x11aa_u16.to_ne_bytes();
        assert_eq!(image, [a, b, 0, 0, 0xff, 0xff, 0]);
    }

    #[test]
    fn formats_are_checked() {
        use FormatProblem::*;
        let problem = |red, green, blue, bytes| PixelFormat::new([red, green, blue], bytes).err();
        assert_eq!(problem(0, 0, 0, 3), Some(Red));
        assert_eq!(problem(1, 0, 0, 3), Some(Green));
        assert_eq!(problem(1, 2, 0, 3), Some(Blue));
        assert_eq!(problem(1, 2, 2, 3), Some(Overlap));
        assert_eq!(problem(5, 2, 8, 3), Some(Bytes));
        assert_eq!(problem(0x10000, 2, 1, 2), Some(TooLarge));
        assert_eq!(problem(5, 0x50, 0x500, 4), Some(Red));
        assert_eq!(problem(4, 0x50, 0x500, 4), Some(Green));
        assert_eq!(problem(4, 0x30, 0x500, 4), Some(Blue));
        assert_eq!(problem(0xffff_0000, 0xff00, 0xff, 4), None);
    }
}
