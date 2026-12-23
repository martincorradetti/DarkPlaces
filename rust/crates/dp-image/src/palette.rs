//! The 256 colors of old images, and the variants of them for parts of an image.
//!
//! An image can have parts that glow in the dark, or that take the color of a player.
//! Each of these parts has its own range of colors, and is drawn separately, with a
//! palette in which all other colors are missing.

use std::ops::Range;

/// A color as red, green and blue.
pub type Rgb = [u8; 3];

/// A color as the renderer wants it: blue, green, red and opacity, in this order in
/// memory.
pub type Bgra = u32;

/// The colors that shirts are drawn with. They become the player's color.
const SHIRT: Range<usize> = 16..32;
/// The same for pants.
const PANTS: Range<usize> = 96..112;
/// The ranges in here go from light to dark. All others go from dark to light.
const REVERSED: Range<usize> = 128..224;
/// The color that is invisible in some images.
const TRANSPARENT: usize = 255;

/// The properties of a color that decide how an image has to be drawn.
pub mod feature {
    /// None of the others.
    pub const STANDARD: u8 = 1;
    /// In a range that goes from light to dark.
    pub const REVERSED: u8 = 2;
    /// Takes the color of a player's pants.
    pub const PANTS: u8 = 4;
    /// Takes the color of a player's shirt.
    pub const SHIRT: u8 = 8;
    /// Glows in the dark.
    pub const GLOW: u8 = 16;
    /// The first color.
    pub const ZERO: u8 = 32;
    /// Invisible in some images.
    pub const TRANSPARENT: u8 = 128;
}

/// Makes a color out of its parts.
pub(crate) fn bgra([red, green, blue]: Rgb, opacity: u8) -> Bgra {
    Bgra::from_ne_bytes([blue, green, red, opacity])
}

/// Reads colors from the start of a file. `None` if it is too short.
pub fn read<const N: usize>(file: &[u8]) -> Option<[Rgb; N]> {
    let bytes = file.get(..3 * N)?;
    Some(std::array::from_fn(|i| {
        [bytes[3 * i], bytes[3 * i + 1], bytes[3 * i + 2]]
    }))
}

/// Reads the palette at the end of an image in the PCX format. `None` if the file is
/// too short.
pub fn read_pcx(file: &[u8]) -> Option<[Rgb; 256]> {
    read(file.last_chunk::<768>()?)
}

/// The palette for the renderer, with a new brightness for each of the 256 levels.
pub fn opaque(colors: &[Rgb; 256], brightness: &[u8; 256]) -> [Bgra; 256] {
    colors.map(|color| bgra(color.map(|part| brightness[usize::from(part)]), 255))
}

/// The first of the colors that glow, which go up to the end. The number of them is
/// behind the tables for light levels in the file `colormap.lmp`.
pub fn first_glowing(colormap: &[u8]) -> usize {
    256 - usize::from(colormap.get(64 * 256).copied().unwrap_or(0))
}

/// The palettes that are made from the complete one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Variants {
    /// Black is invisible.
    pub font: [Bgra; 256],
    /// White, except for the last color. Shows what is visible with `transparent`.
    pub alpha: [Bgra; 256],
    /// Without the colors of players.
    pub no_players: [Bgra; 256],
    /// Without the colors of players, and without those that glow.
    pub no_players_no_glow: [Bgra; 256],
    /// Those that glow are black.
    pub no_glow: [Bgra; 256],
    /// The same, and the last color is invisible.
    pub no_glow_transparent: [Bgra; 256],
    /// Only those that glow.
    pub only_glow: [Bgra; 256],
    /// The same, and the last color is invisible.
    pub only_glow_transparent: [Bgra; 256],
    /// Only the colors of pants, in gray.
    pub pants: [Bgra; 256],
    /// Only the colors of shirts, in gray.
    pub shirt: [Bgra; 256],
    /// The last color is invisible.
    pub transparent: [Bgra; 256],
    /// The [`feature`] of each color.
    pub features: [u8; 256],
}

impl Variants {
    /// Makes them. The colors from `first_glowing` on glow.
    pub fn new(complete: &[Bgra; 256], first_glowing: usize) -> Self {
        let table = |color: &dyn Fn(usize) -> Option<Bgra>| -> [Bgra; 256] {
            std::array::from_fn(|i| color(i).unwrap_or(0))
        };
        let visible = |i| i != TRANSPARENT;
        let glows = |i| i >= first_glowing;
        let players = |i| PANTS.contains(&i) || SHIRT.contains(&i);
        let part =
            |range: Range<usize>| table(&|i| range.contains(&i).then(|| complete[i - range.start]));
        let no_glow = |i| complete[if glows(i) { 0 } else { i }];
        Self {
            font: table(&|i| (i != 0).then_some(complete[i])),
            alpha: table(&|i| Some(bgra([255; 3], if visible(i) { 255 } else { 0 }))),
            no_players: table(&|i| (!players(i)).then_some(complete[i])),
            no_players_no_glow: table(&|i| (!players(i) && !glows(i)).then_some(complete[i])),
            no_glow: table(&|i| Some(no_glow(i))),
            no_glow_transparent: table(&|i| visible(i).then(|| no_glow(i))),
            only_glow: table(&|i| glows(i).then_some(complete[i])),
            only_glow_transparent: table(&|i| (glows(i) && visible(i)).then_some(complete[i])),
            pants: part(PANTS),
            shirt: part(SHIRT),
            transparent: table(&|i| visible(i).then_some(complete[i])),
            features: std::array::from_fn(|i| match i {
                0 => feature::ZERO,
                TRANSPARENT => feature::TRANSPARENT,
                _ if glows(i) => feature::GLOW,
                _ if SHIRT.contains(&i) => feature::SHIRT,
                _ if PANTS.contains(&i) => feature::PANTS,
                _ if REVERSED.contains(&i) => feature::REVERSED,
                _ => feature::STANDARD,
            }),
        }
    }
}

/// The palette for images that are part of the engine, written as text: the digits
/// from 1 to 7 are white with increasing opacity, everything else is invisible.
pub fn embedded() -> [Bgra; 256] {
    std::array::from_fn(|i| match i as u8 {
        digit @ b'1'..=b'7' => bgra([255; 3], (u32::from(digit - b'0') * 255 / 7) as u8),
        _ => 0,
    })
}

/// The colors that players can choose, once for the player and once for the list of
/// scores.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayerColors {
    /// For shirts.
    pub shirt: [Rgb; 16],
    /// For shirts, in the list of scores.
    pub shirt_scores: [Rgb; 16],
    /// For pants.
    pub pants: [Rgb; 16],
    /// For pants, in the list of scores.
    pub pants_scores: [Rgb; 16],
}

impl PlayerColors {
    /// Takes them from a file, which has them in the order of the fields. Without the
    /// second half, pants are like shirts. If the first half is missing too, both come
    /// from the palette.
    pub fn new(file: &[u8], palette: &[Rgb; 256]) -> Self {
        let half = |file| read::<32>(file).map(|colors| Self::split(&colors));
        let (shirt, shirt_scores) = half(file).unwrap_or_else(|| {
            // One color out of each range of 16, a brighter one for the reversed ones.
            let middle = |i| if (8..=13).contains(&i) { 4 } else { 12 };
            (
                std::array::from_fn(|i| palette[16 * i + middle(i)]),
                std::array::from_fn(|i| palette[16 * i + 8]),
            )
        });
        let (pants, pants_scores) = file
            .get(3 * 32..)
            .and_then(half)
            .unwrap_or((shirt, shirt_scores));
        Self {
            shirt,
            shirt_scores,
            pants,
            pants_scores,
        }
    }

    fn split(colors: &[Rgb; 32]) -> ([Rgb; 16], [Rgb; 16]) {
        (
            std::array::from_fn(|i| colors[i]),
            std::array::from_fn(|i| colors[16 + i]),
        )
    }
}

/// How bright each level of a color becomes.
#[derive(Clone, Copy, Debug)]
pub struct Curve {
    /// The brightest level before the change, usually 1.
    pub prescale: f32,
    /// Above 1, medium levels become brighter.
    pub gamma: f32,
    /// A factor for the result.
    pub scale: f32,
    /// What is added to the result.
    pub base: f32,
    /// Above 1, dark levels become brighter.
    pub contrast_boost: f32,
}

impl Curve {
    /// The results for a number of evenly spaced levels, from 0 to 255.
    pub fn bytes(self, levels: u32) -> impl Iterator<Item = u8> {
        let power = self.power();
        self.boosted(levels).map(move |(boosted, divisor)| {
            let level = if divisor == 0.0 {
                0.0
            } else {
                boosted / divisor
            };
            self.finish(level, power, 255) as u8
        })
    }

    /// The results for a number of evenly spaced levels, from 0 to 65535.
    pub fn words(self, levels: u32) -> impl Iterator<Item = u16> {
        let power = self.power();
        self.boosted(levels)
            .map(move |(boosted, divisor)| self.finish(boosted / divisor, power, 65_535) as u16)
    }

    fn power(self) -> f64 {
        1.0 / f64::from(self.gamma)
    }

    /// The levels with more contrast, as two numbers that have to be divided.
    fn boosted(self, levels: u32) -> impl Iterator<Item = (f64, f64)> {
        let step = (f64::from(self.prescale) / (f64::from(levels) - 1.0)) as f32;
        let more = f64::from(self.contrast_boost - 1.0);
        (0..levels).map(move |i| {
            let level = f64::from(i as f32 * step);
            (f64::from(self.contrast_boost) * level, more * level + 1.0)
        })
    }

    /// The rest of the calculation, rounded. A result that doesn't fit into an `i32`
    /// gives 0, as C does on x86.
    fn finish(self, level: f64, power: f64, max: i32) -> i32 {
        let level = level.powf(power) * f64::from(self.scale) + f64::from(self.base);
        let level = f64::from(max) * level + 0.5;
        if level < 2_147_483_648.0 {
            (level as i32).clamp(0, max)
        } else {
            0
        }
    }
}

/// The palette of Quake, for when there is no file with another one. John Carmack said
/// that it can be considered public domain, because it isn't an important asset to id.
pub const QUAKE: [Rgb; 256] = [
    [0, 0, 0],
    [15, 15, 15],
    [31, 31, 31],
    [47, 47, 47],
    [63, 63, 63],
    [75, 75, 75],
    [91, 91, 91],
    [107, 107, 107],
    [123, 123, 123],
    [139, 139, 139],
    [155, 155, 155],
    [171, 171, 171],
    [187, 187, 187],
    [203, 203, 203],
    [219, 219, 219],
    [235, 235, 235],
    [15, 11, 7],
    [23, 15, 11],
    [31, 23, 11],
    [39, 27, 15],
    [47, 35, 19],
    [55, 43, 23],
    [63, 47, 23],
    [75, 55, 27],
    [83, 59, 27],
    [91, 67, 31],
    [99, 75, 31],
    [107, 83, 31],
    [115, 87, 31],
    [123, 95, 35],
    [131, 103, 35],
    [143, 111, 35],
    [11, 11, 15],
    [19, 19, 27],
    [27, 27, 39],
    [39, 39, 51],
    [47, 47, 63],
    [55, 55, 75],
    [63, 63, 87],
    [71, 71, 103],
    [79, 79, 115],
    [91, 91, 127],
    [99, 99, 139],
    [107, 107, 151],
    [115, 115, 163],
    [123, 123, 175],
    [131, 131, 187],
    [139, 139, 203],
    [0, 0, 0],
    [7, 7, 0],
    [11, 11, 0],
    [19, 19, 0],
    [27, 27, 0],
    [35, 35, 0],
    [43, 43, 7],
    [47, 47, 7],
    [55, 55, 7],
    [63, 63, 7],
    [71, 71, 7],
    [75, 75, 11],
    [83, 83, 11],
    [91, 91, 11],
    [99, 99, 11],
    [107, 107, 15],
    [7, 0, 0],
    [15, 0, 0],
    [23, 0, 0],
    [31, 0, 0],
    [39, 0, 0],
    [47, 0, 0],
    [55, 0, 0],
    [63, 0, 0],
    [71, 0, 0],
    [79, 0, 0],
    [87, 0, 0],
    [95, 0, 0],
    [103, 0, 0],
    [111, 0, 0],
    [119, 0, 0],
    [127, 0, 0],
    [19, 19, 0],
    [27, 27, 0],
    [35, 35, 0],
    [47, 43, 0],
    [55, 47, 0],
    [67, 55, 0],
    [75, 59, 7],
    [87, 67, 7],
    [95, 71, 7],
    [107, 75, 11],
    [119, 83, 15],
    [131, 87, 19],
    [139, 91, 19],
    [151, 95, 27],
    [163, 99, 31],
    [175, 103, 35],
    [35, 19, 7],
    [47, 23, 11],
    [59, 31, 15],
    [75, 35, 19],
    [87, 43, 23],
    [99, 47, 31],
    [115, 55, 35],
    [127, 59, 43],
    [143, 67, 51],
    [159, 79, 51],
    [175, 99, 47],
    [191, 119, 47],
    [207, 143, 43],
    [223, 171, 39],
    [239, 203, 31],
    [255, 243, 27],
    [11, 7, 0],
    [27, 19, 0],
    [43, 35, 15],
    [55, 43, 19],
    [71, 51, 27],
    [83, 55, 35],
    [99, 63, 43],
    [111, 71, 51],
    [127, 83, 63],
    [139, 95, 71],
    [155, 107, 83],
    [167, 123, 95],
    [183, 135, 107],
    [195, 147, 123],
    [211, 163, 139],
    [227, 179, 151],
    [171, 139, 163],
    [159, 127, 151],
    [147, 115, 135],
    [139, 103, 123],
    [127, 91, 111],
    [119, 83, 99],
    [107, 75, 87],
    [95, 63, 75],
    [87, 55, 67],
    [75, 47, 55],
    [67, 39, 47],
    [55, 31, 35],
    [43, 23, 27],
    [35, 19, 19],
    [23, 11, 11],
    [15, 7, 7],
    [187, 115, 159],
    [175, 107, 143],
    [163, 95, 131],
    [151, 87, 119],
    [139, 79, 107],
    [127, 75, 95],
    [115, 67, 83],
    [107, 59, 75],
    [95, 51, 63],
    [83, 43, 55],
    [71, 35, 43],
    [59, 31, 35],
    [47, 23, 27],
    [35, 19, 19],
    [23, 11, 11],
    [15, 7, 7],
    [219, 195, 187],
    [203, 179, 167],
    [191, 163, 155],
    [175, 151, 139],
    [163, 135, 123],
    [151, 123, 111],
    [135, 111, 95],
    [123, 99, 83],
    [107, 87, 71],
    [95, 75, 59],
    [83, 63, 51],
    [67, 51, 39],
    [55, 43, 31],
    [39, 31, 23],
    [27, 19, 15],
    [15, 11, 7],
    [111, 131, 123],
    [103, 123, 111],
    [95, 115, 103],
    [87, 107, 95],
    [79, 99, 87],
    [71, 91, 79],
    [63, 83, 71],
    [55, 75, 63],
    [47, 67, 55],
    [43, 59, 47],
    [35, 51, 39],
    [31, 43, 31],
    [23, 35, 23],
    [15, 27, 19],
    [11, 19, 11],
    [7, 11, 7],
    [255, 243, 27],
    [239, 223, 23],
    [219, 203, 19],
    [203, 183, 15],
    [187, 167, 15],
    [171, 151, 11],
    [155, 131, 7],
    [139, 115, 7],
    [123, 99, 7],
    [107, 83, 0],
    [91, 71, 0],
    [75, 55, 0],
    [59, 43, 0],
    [43, 31, 0],
    [27, 15, 0],
    [11, 7, 0],
    [0, 0, 255],
    [11, 11, 239],
    [19, 19, 223],
    [27, 27, 207],
    [35, 35, 191],
    [43, 43, 175],
    [47, 47, 159],
    [47, 47, 143],
    [47, 47, 127],
    [47, 47, 111],
    [47, 47, 95],
    [43, 43, 79],
    [35, 35, 63],
    [27, 27, 47],
    [19, 19, 31],
    [11, 11, 15],
    [43, 0, 0],
    [59, 0, 0],
    [75, 7, 0],
    [95, 7, 0],
    [111, 15, 0],
    [127, 23, 7],
    [147, 31, 7],
    [163, 39, 11],
    [183, 51, 15],
    [195, 75, 27],
    [207, 99, 43],
    [219, 127, 59],
    [227, 151, 79],
    [231, 171, 95],
    [239, 191, 119],
    [247, 211, 139],
    [167, 123, 59],
    [183, 155, 55],
    [199, 195, 55],
    [231, 227, 87],
    [127, 191, 255],
    [171, 231, 255],
    [215, 255, 255],
    [103, 0, 0],
    [139, 0, 0],
    [179, 0, 0],
    [215, 0, 0],
    [255, 0, 0],
    [255, 243, 147],
    [255, 247, 199],
    [255, 255, 255],
    [159, 91, 83],
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_files_have_no_colors() {
        assert_eq!(read::<2>(&[1, 2, 3, 4, 5]), None);
        assert_eq!(read(&[1, 2, 3, 4, 5, 6, 7]), Some([[1, 2, 3], [4, 5, 6]]));
        assert_eq!(read_pcx(&[0; 767]), None);
        assert_eq!(first_glowing(&[0; 16_384]), 256);
        assert_eq!(first_glowing(&[32; 16_385]), 224);
    }

    #[test]
    fn variants_split_the_palette() {
        let complete = opaque(&QUAKE, &std::array::from_fn(|i| i as u8));
        let all = Variants::new(&complete, 224);
        for i in 0..256 {
            // Every color is in the part that glows or in the other one.
            let parts = [all.only_glow[i], all.no_glow[i]];
            let expected = if i < 224 {
                [0, complete[i]]
            } else {
                [complete[i], complete[0]]
            };
            assert_eq!(parts, expected);
        }
        assert_eq!(all.pants[96], complete[0]);
        assert_eq!(all.shirt[31], complete[15]);
        assert_eq!(all.features[16], feature::SHIRT);
        assert_eq!(all.features[255], feature::TRANSPARENT);
    }

    #[test]
    fn players_take_what_the_file_has() {
        let file: Vec<_> = (0..192).collect();
        let both = PlayerColors::new(&file, &QUAKE);
        assert_eq!(both.shirt_scores[0], [48, 49, 50]);
        assert_eq!(both.pants[0], [96, 97, 98]);
        let half = PlayerColors::new(&file[..191], &QUAKE);
        assert_eq!((half.shirt, half.pants), (both.shirt, both.shirt));
        let none = PlayerColors::new(&file[..95], &QUAKE);
        assert_eq!(none.shirt[1], QUAKE[16 + 12]);
        assert_eq!(none.pants[8], QUAKE[128 + 4]);
    }

    #[test]
    fn a_neutral_curve_changes_nothing() {
        let curve = Curve {
            prescale: 1.0,
            gamma: 1.0,
            scale: 1.0,
            base: 0.0,
            contrast_boost: 1.0,
        };
        assert!(curve.bytes(256).eq(0..=255));
        assert!(curve.words(256).eq((0..=255).map(|i| i * 257)));
    }
}
