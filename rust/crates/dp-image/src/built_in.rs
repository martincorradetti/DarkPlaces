//! Images that are a part of the engine, for games that don't have them.

use crate::pixels::Pixel;
use crate::tga::Header;

/// A picture that is written as text.
#[derive(Debug, PartialEq, Eq)]
struct Drawing {
    name: &'static [u8],
    width: usize,
    pixels: &'static [u8],
}

/// The pictures by name. Each character is a color of [`crate::palette::embedded`].
const DRAWINGS: [Drawing; 9] = [
    Drawing {
        name: b"gfx/prydoncursor001",
        width: 16,
        pixels: b"\
            477777774.......\
            77.....6........\
            7.....6.........\
            7....6..........\
            7.....6.........\
            7..6...6........\
            7.6.6...6.......\
            76...6...6......\
            4.....6.6.......\
            .......6........\
            ................\
            ................\
            ................\
            ................\
            ................\
            ................\
        ",
    },
    Drawing {
        name: b"ui/mousepointer",
        width: 16,
        pixels: b"\
            477777774.......\
            77.....6........\
            7.....6.........\
            7....6..........\
            7.....6.........\
            7..6...6........\
            7.6.6...6.......\
            76...6...6......\
            4.....6.6.......\
            .......6........\
            ................\
            ................\
            ................\
            ................\
            ................\
            ................\
        ",
    },
    Drawing {
        name: b"gfx/crosshair1",
        width: 16,
        pixels: b"\
            ................\
            ................\
            ................\
            ...33......33...\
            ...355....553...\
            ....577..775....\
            .....77..77.....\
            ................\
            ................\
            .....77..77.....\
            ....577..775....\
            ...355....553...\
            ...33......33...\
            ................\
            ................\
            ................\
        ",
    },
    Drawing {
        name: b"gfx/crosshair2",
        width: 16,
        pixels: b"\
            ................\
            ................\
            ................\
            ...3........3...\
            ....5......5....\
            .....7....7.....\
            ......7..7......\
            ................\
            ................\
            ......7..7......\
            .....7....7.....\
            ....5......5....\
            ...3........3...\
            ................\
            ................\
            ................\
        ",
    },
    Drawing {
        name: b"gfx/crosshair3",
        width: 16,
        pixels: b"\
            ................\
            .......77.......\
            .......77.......\
            ................\
            ................\
            .......44.......\
            .......44.......\
            .77..44..44..77.\
            .77..44..44..77.\
            .......44.......\
            .......44.......\
            ................\
            ................\
            .......77.......\
            .......77.......\
            ................\
        ",
    },
    Drawing {
        name: b"gfx/crosshair4",
        width: 16,
        pixels: b"\
            ................\
            ................\
            ................\
            ................\
            ................\
            ................\
            ................\
            ................\
            ........7777777.\
            ........752.....\
            ........72......\
            ........7.......\
            ........7.......\
            ........7.......\
            ........7.......\
            ................\
        ",
    },
    Drawing {
        name: b"gfx/crosshair5",
        width: 8,
        pixels: b"\
            ........\
            ........\
            ....7...\
            ........\
            ..7.7.7.\
            ........\
            ....7...\
            ........\
        ",
    },
    Drawing {
        name: b"gfx/crosshair6",
        width: 2,
        pixels: b"\
            77\
            77\
        ",
    },
    Drawing {
        name: b"gfx/crosshair7",
        width: 16,
        pixels: b"\
            ................\
            .3............3.\
            ..5...2332...5..\
            ...7.3....3.7...\
            ....7......7....\
            ...3.7....7.3...\
            ..2...7..7...2..\
            ..3..........3..\
            ..3..........3..\
            ..2...7..7...2..\
            ...3.7....7.3...\
            ....7......7....\
            ...7.3....3.7...\
            ..5...2332...5..\
            .3............3.\
            ................\
        ",
    },
];

/// The characters for text, as a TGA file.
static CHARACTERS: &[u8] = include_bytes!("conchars.tga");

/// An image that is a part of the engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuiltIn(Kind);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Drawing(&'static Drawing),
    White,
    Characters,
    Dither,
}

impl BuiltIn {
    /// Finds one.
    pub fn find(name: &[u8]) -> Option<Self> {
        let drawing = DRAWINGS.iter().find(|drawing| drawing.name == name);
        let kind = match name {
            _ if drawing.is_some() => Kind::Drawing(drawing?),
            b"white" | b"#white" | b"*white" | b"$whiteimage" => Kind::White,
            b"gfx/conchars" => Kind::Characters,
            b"gfx/colorcontrol/ditherpattern" => Kind::Dither,
            _ => return None,
        };
        Some(Self(kind))
    }

    /// The width and the height.
    pub fn size(self) -> [usize; 2] {
        match self.0 {
            Kind::Drawing(drawing) => [drawing.width, drawing.pixels.len() / drawing.width],
            Kind::White => [1; 2],
            Kind::Characters => [256; 2],
            Kind::Dither => [8; 2],
        }
    }

    /// Makes the image. The pixels have to be zero before. Drawings need
    /// [`crate::palette::embedded`], and the characters have colors that aren't always the same,
    /// for which `random` has to return numbers from 0 to 1.
    pub fn make(self, out: &mut [Pixel], drawings: &[Pixel; 256], random: impl FnMut() -> f64) {
        match self.0 {
            Kind::Drawing(drawing) => crate::indexed::color(drawing.pixels, out, drawings),
            Kind::White => out.fill([255; 4]),
            Kind::Characters => make_characters(out, random),
            Kind::Dither => checkers(out, 8, |same| if same { 0 } else { 255 }),
        }
    }
}

/// A pattern of squares, 4 by 4 of them if it is 8 by 8 pixels large.
fn checkers(out: &mut [Pixel], width: usize, gray: impl Fn(bool) -> u8) {
    for (place, pixel) in out.iter_mut().enumerate() {
        let half = width / 2;
        let same = (place % width < half) == (place / width < half);
        let gray = gray(same);
        *pixel = [gray, gray, gray, 255];
    }
}

/// The width and height of [`make_missing`].
pub const MISSING: usize = 16;

/// Makes the image that shows that there is none.
pub fn make_missing(out: &mut [Pixel]) {
    checkers(out, MISSING, |same| if same { 64 } else { 128 });
}

fn make_characters(out: &mut [Pixel], mut random: impl FnMut() -> f64) {
    let image = Header::read(CHARACTERS).and_then(|header| header.image(CHARACTERS).ok());
    if let Some(image) = image {
        image.read(out);
    }
    // Numbers, letters, and both again for the other half: the darkest color, and how much can be
    // added to it.
    let gold = ([23, 71, 83], [16.0, 32.0, 64.0]);
    let white = ([95; 3], [64.0; 3]);
    let red = ([27, 43, 96], [32.0, 32.0, 64.0]);
    for (place, pixel) in out.iter_mut().enumerate() {
        let (color, range): ([u8; 3], [f64; 3]) = match place {
            0..0x2000 | 0x8000..0xa000 => gold,
            0x2000..0x8000 => white,
            _ => red,
        };
        let random = random();
        // The file says how visible each pixel is.
        pixel[3] = pixel[0];
        for i in 0..3 {
            pixel[i] = color[i] + (random * range[i]) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make(name: &[u8]) -> Vec<Pixel> {
        let image = BuiltIn::find(name).unwrap();
        let [width, height] = image.size();
        let mut out = vec![[0; 4]; width * height];
        let palette = crate::palette::embedded().map(u32::to_ne_bytes);
        image.make(&mut out, &palette, || 0.5);
        out
    }

    #[test]
    fn drawings_are_complete() {
        for drawing in &DRAWINGS {
            let [width, height] = BuiltIn::find(drawing.name).unwrap().size();
            assert_eq!((width, width * height), (height, drawing.pixels.len()));
            let valid = |pixel| matches!(pixel, b'.' | b'1'..=b'7');
            assert!(drawing.pixels.iter().copied().all(valid));
            assert!(make(drawing.name).iter().any(|pixel| pixel[3] == 255));
        }
        assert_eq!(BuiltIn::find(b"gfx/crosshair8"), None);
    }

    #[test]
    fn characters_have_different_colors() {
        let characters = make(b"gfx/conchars");
        assert!(characters.iter().any(|pixel| pixel[3] == 255));
        assert_eq!(characters[0], [31, 87, 115, 0]);
        assert_eq!(characters[0x7fff][..3], [127; 3]);
        assert_eq!(characters[0xffff][..3], [43, 59, 128]);
    }

    #[test]
    fn squares_alternate() {
        let dither = make(b"gfx/colorcontrol/ditherpattern");
        assert_eq!([dither[0][0], dither[4][0], dither[36][0]], [0, 255, 0]);
        assert_eq!(make(b"*white"), [[255; 4]]);
        let mut missing = [[0; 4]; MISSING * MISSING];
        make_missing(&mut missing);
        assert_eq!([missing[0][0], missing[8][0]], [64, 128]);
    }
}
