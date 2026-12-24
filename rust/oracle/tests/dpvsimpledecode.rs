//! `dpvsimpledecode.c` against its Rust replacement: the same pictures, sounds, messages and
//! errors.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::mem::offset_of;
use std::ptr::null;

use dp_ffi::dpvsimpledecode::*;
use dp_oracle::com_ents4::oracle_allocations;
use dp_oracle::dpvsimpledecode::*;
use dp_oracle::wad::oracle_open_files;
use dp_oracle::{Rng, console, files::with_files};

type Open = unsafe extern "C" fn(*mut Video, *mut c_char, *mut *const c_char) -> *mut c_void;

const NAME: &CStr = c"video/test.dpv";
const BGRA: Format = Format([0xff0000, 0xff00, 0xff], 4);

/// The bits of red, green and blue, and the number of bytes for a pixel.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Format([u32; 3], u32);

/// Formats of 4 and 2 bytes, of which some are unusual.
const FORMATS: [Format; 12] = [
    BGRA,
    BGRA,
    Format([0xff, 0xff00, 0xff0000], 4),
    Format([0xff00_0000, 0xff_0000, 0xff00], 4),
    Format([0x3ff0_0000, 0xffc00, 0x3ff], 4),
    Format([0x8000_0000, 0x7fff_fffe, 1], 4),
    Format([0xf800, 0x7e0, 0x1f], 4),
    Format([0xf800, 0x7e0, 0x1f], 2),
    Format([0x7c00, 0x3e0, 0x1f], 2),
    Format([0x1f, 0x7e0, 0xf800], 2),
    Format([0xf000, 0xf0, 0xf], 2),
    Format([0xffc0, 0x3e, 1], 2),
];

/// The problems with formats that aren't possible, in the order in which they are found.
const WRONG_FORMATS: [(Format, c_int); 17] = [
    (Format([0, 0, 0], 3), 4),
    (Format([1, 0, 0], 3), 5),
    (Format([1, 2, 0], 3), 6),
    (Format([3, 2, 4], 3), 7),
    (Format([4, 2, 4], 3), 7),
    (Format([1, 4, 4], 3), 7),
    (Format([5, 0x50, 0x500], 3), 9),
    (Format([1, 2, 4], 0), 9),
    (Format([1, 2, 4], 1), 9),
    (Format([1, 2, 4], 8), 9),
    (Format([0xff0000, 0xff00, 0xff], 2), 8),
    (Format([1, 2, 0x10000], 2), 8),
    (Format([5, 0x50, 0x500], 4), 4),
    (Format([4, 0x50, 0x500], 4), 5),
    (Format([4, 0x30, 0x500], 4), 6),
    (Format([0xf800, 0x7e0, 0x15], 2), 6),
    (Format([0x8000_0001, 2, 4], 4), 4),
];

/// What to do with a video.
#[derive(Clone, Debug)]
struct Play<'a> {
    file: &'a [u8],
    name: &'a CStr,
    /// The channel for the sound.
    channel: c_int,
    /// The format for each frame.
    formats: &'a [Format],
    /// The size of the image, and how many more pixels each of its rows has.
    image: [usize; 2],
    more: usize,
}

/// Everything that can be observed.
#[derive(Debug, PartialEq)]
struct Seen {
    problem: Option<CString>,
    /// Width, height, frame rate and aspect ratio.
    info: Option<[u64; 4]>,
    /// The number of the error and the image, for each frame.
    frames: Vec<(c_int, Vec<u32>)>,
    messages: String,
}

/// What is in an image before the first frame.
const EMPTY: u32 = 0x5a5a_a5a5;

fn play_with(open: Open, play: &Play) -> Seen {
    let files = [(play.name, Some(play.file))];
    with_files(&files, || {
        // SAFETY: the names are C strings, the image is as large as the video says, and
        // all numbers and pointers of a video can be zero.
        unsafe {
            console();
            let blocks = oracle_allocations();
            oracle_set_video_channel(play.channel);
            let mut video: Box<Video> = Box::new(std::mem::zeroed());
            let mut problem = c"not set".as_ptr();
            let stream = open(&mut *video, play.name.as_ptr().cast_mut(), &mut problem);
            let mut seen = Seen {
                problem: (!problem.is_null()).then(|| CStr::from_ptr(problem).to_owned()),
                info: None,
                frames: Vec::new(),
                messages: String::new(),
            };
            if stream.is_null() {
                assert!(video.close.is_none() && video.decode_frame.is_none());
            } else {
                seen.info = Some([
                    video.get_width.unwrap()(stream).into(),
                    video.get_height.unwrap()(stream).into(),
                    video.get_frame_rate.unwrap()(stream).to_bits(),
                    video.get_aspect_ratio.unwrap()(stream).to_bits(),
                ]);
                let [width, height] = play.image;
                let width = width + play.more;
                (video.width, video.height) = (width as c_int, height as c_int);
                let mut image = vec![EMPTY; width * height];
                for &Format([red, green, blue], bytes) in play.formats {
                    let error = video.decode_frame.unwrap()(
                        stream,
                        image.as_mut_ptr().cast(),
                        red,
                        green,
                        blue,
                        bytes,
                        width as c_int * bytes as c_int,
                    );
                    seen.frames.push((error, image.clone()));
                }
                video.close.unwrap()(stream);
            }
            assert_eq!((oracle_allocations(), oracle_open_files()), (blocks, 0));
            seen.messages = String::from_utf8(console()).unwrap();
            seen
        }
    })
}

/// Plays a video with both versions.
fn compare(play: &Play) -> Seen {
    let [c, rust] =
        [c_dpvsimpledecode_open, dpvsimpledecode_open].map(|open| play_with(open, play));
    if c != rust {
        let frames = c.frames.iter().zip(&rust.frames);
        let first = frames.enumerate().find(|(_, (c, rust))| c != rust);
        let first = first.map(|(i, (c, rust))| (i, c.0, rust.0));
        assert_eq!(
            (&c.problem, c.info, &c.messages),
            (&rust.problem, rust.info, &rust.messages)
        );
        panic!(
            "frame {first:?} differs: {:?}",
            Play {
                file: &[],
                ..play.clone()
            }
        );
    }
    rust
}

fn simple<'a>(file: &'a [u8], formats: &'a [Format], image: [usize; 2]) -> Play<'a> {
    Play {
        file,
        name: NAME,
        channel: 5,
        formats,
        image,
        more: 0,
    }
}

#[test]
fn layout_matches() {
    let mut c = [0; 40];
    // SAFETY: there is enough space.
    let count = unsafe { oracle_video_layout(c.as_mut_ptr()) };
    let rust = [
        size_of::<Video>(),
        offset_of!(Video, state),
        offset_of!(Video, stream),
        offset_of!(Video, start_time),
        offset_of!(Video, frame_number),
        offset_of!(Video, frame_rate),
        offset_of!(Video, image),
        offset_of!(Video, picture),
        offset_of!(Video, name),
        offset_of!(Video, width),
        offset_of!(Video, height),
        offset_of!(Video, close),
        offset_of!(Video, get_width),
        offset_of!(Video, get_height),
        offset_of!(Video, get_frame_rate),
        offset_of!(Video, get_aspect_ratio),
        offset_of!(Video, decode_frame),
        offset_of!(Video, last_time),
        offset_of!(Video, is_suspended),
        offset_of!(Video, file_name),
        MAX_NAME,
    ];
    assert_eq!(c[..count as usize], rust.map(|x| x as c_int));
}

/// Videos with blocks of all kinds, in all formats.
#[test]
fn videos_match() {
    let mut rng = Rng(11);
    let mut sizes = [[false; 8]; 2];
    let (mut unchanged, mut same) = (0, 0);
    for case in 0..6_000 {
        let size = |rng: &mut Rng| match rng.below(3) {
            0 => 1 + rng.below(8),
            1 => 8 * (1 + rng.below(4)),
            _ => 1 + rng.below(70),
        };
        let [width, height] = [size(&mut rng), size(&mut rng)];
        sizes[0][width % 8] = true;
        sizes[1][height % 8] = true;
        let mut file = header(width as u16, height as u16, 1 + rng.bits() as u32 / 2);
        let mut picture = vec![0; width * height];
        let mut pictures = Vec::new();
        let count = 1 + rng.below(6);
        for _ in 0..count {
            let change = [0.0, 0.3, 0.8, 1.0][rng.below(4)];
            let most = [0, 1, 7, 7][rng.below(4)];
            let mut data = change_picture(&mut rng, &mut picture, width, change, most);
            if rng.below(4) == 0 {
                // What isn't needed.
                let more = rng.below(20);
                data.extend(rng.bytes(more));
            }
            file.extend(frame(&data));
            pictures.push(picture.clone());
            unchanged += usize::from(change == 0.0);
        }
        // Also more frames than there are.
        let formats: Vec<_> = (0..count + 2)
            .map(|_| FORMATS[rng.below(FORMATS.len())])
            .collect();
        let seen = compare(&Play {
            channel: [5, 0, -1, -2][case % 4],
            more: [0, 0, 1, 9][rng.below(4)],
            ..simple(&file, &formats, [width, height])
        });
        assert_eq!(seen.problem, None);
        for (i, (error, image)) in seen.frames.iter().enumerate() {
            assert_eq!(*error, c_int::from(i >= count));
            if i < count && formats[i] == BGRA && image.len() == width * height {
                assert_eq!(*image, pictures[i]);
                same += 1;
            }
        }
    }
    assert_eq!(sizes, [[true; 8]; 2]);
    assert!(unchanged > 3_000 && same > 1_000, "{unchanged} {same}");
}

/// Pictures in larger images.
#[test]
fn images_can_have_another_size() {
    let mut rng = Rng(12);
    for _ in 0..500 {
        let [width, height] = [(); 2].map(|()| 1 + rng.below(30));
        let mut picture = vec![0; width * height];
        let data = change_picture(&mut rng, &mut picture, width, 1.0, 7);
        let file = [header(width as u16, height as u16, 9), frame(&data)].concat();
        let image = [width + rng.below(9), height + rng.below(9)];
        let seen = compare(&simple(&file, &[BGRA], image));
        let rows = seen.frames[0].1.chunks_exact(image[0]);
        for (y, row) in rows.enumerate() {
            for (x, pixel) in row.iter().enumerate() {
                let inside = x < width && y < height;
                assert_eq!(
                    *pixel,
                    if inside {
                        picture[y * width + x]
                    } else {
                        EMPTY
                    }
                );
            }
        }
    }
}

/// Frames that are read in several parts.
#[test]
fn large_frames_match() {
    let mut rng = Rng(13);
    let (width, height) = (1000, 900);
    let mut picture = vec![0; width * height];
    let mut file = header(width as u16, height as u16, 25 << 16);
    let mut ends = Vec::new();
    for change in [0.1, 1.0, 0.5, 1.0] {
        let data = change_picture(&mut rng, &mut picture, width, change, 7);
        assert!((change == 1.0) == (data.len() > (1 << 20) + 5000));
        ends.push(file.len() + 8 + (1 << 20));
        file.extend(frame(&data));
    }
    let seen = compare(&simple(&file, &[BGRA; 5], [width, height]));
    assert_eq!(seen.frames[3], (0, picture));
    // Files that end around the end of a part.
    let whole = seen;
    let mut partly = 0;
    for frame in [1, 3] {
        for end in [
            ends[frame] - 1,
            ends[frame],
            ends[frame] + 1,
            ends[frame] + 5000,
        ] {
            let seen = compare(&simple(&file[..end], &[BGRA; 5], [width, height]));
            assert_eq!(seen.frames[..frame], whole.frames[..frame]);
            assert_eq!((seen.frames[frame].0, seen.frames[4].0), (0, 1));
            let before = &seen.frames[frame - 1].1;
            let changed = seen.frames[frame].1 != *before;
            assert_eq!(changed, end >= ends[frame]);
            assert_ne!(seen.frames[frame], whole.frames[frame]);
            partly += usize::from(changed);
        }
    }
    assert_eq!(partly, 6);
}

/// Files that end too early, or have something else in them.
#[test]
fn incomplete_files_match() {
    let mut rng = Rng(14);
    let mut problems = Vec::new();
    let mut errors = [0; 3];
    for _ in 0..20_000 {
        let [width, height] = [(); 2].map(|()| 1 + rng.below(20));
        let mut file = header(width as u16, height as u16, rng.bits() as u32);
        let mut picture = vec![0; width * height];
        for _ in 0..3 {
            let data = change_picture(&mut rng, &mut picture, width, 0.7, 3);
            let mut frame = frame(&data);
            match rng.below(12) {
                0 => frame[7] ^= 1 << rng.below(5),
                1 => frame[4] ^= 0x80,
                2 => frame[rng.below(4)] ^= 1 << rng.below(8),
                3 => frame[0] = 0,
                _ => {}
            }
            file.extend(frame);
        }
        match rng.below(4) {
            0 => file.truncate(rng.below(30)),
            1 => file.truncate(rng.below(file.len())),
            2 => {
                // The size stays as it is, because the image has it.
                let place = [rng.below(10), 14 + rng.below(8)][rng.below(2)];
                file[place] ^= 1 << rng.below(8);
            }
            _ => {}
        }
        if rng.below(20) == 0 {
            // No frame rate.
            file.iter_mut().skip(14).take(4).for_each(|byte| *byte = 0);
        }
        if rng.below(20) == 0 && file.len() > 14 {
            file[10 + 2 * rng.below(2)..][..2].fill(0);
        }
        let seen = compare(&simple(&file, &[BGRA; 5], [width, height]));
        problems.push(seen.problem);
        for (error, _) in seen.frames {
            errors[error as usize] += 1;
        }
    }
    for expected in [
        None,
        Some(c"not a dpvideo file"),
        Some(c"read error"),
        Some(c"error in video info chunk"),
        Some(c"unable to allocate video image buffer"),
    ] {
        let count = problems
            .iter()
            .filter(|problem| problem.as_deref() == expected)
            .count();
        assert!(count > 200, "{expected:?}: {count}");
    }
    assert!(errors.iter().all(|&count| count > 1_000), "{errors:?}");
}

#[test]
fn wrong_formats_match() {
    let mut picture = vec![0; 100];
    let data = change_picture(&mut Rng(15), &mut picture, 10, 1.0, 7);
    let file = [header(10, 10, 1), frame(&data)].concat();
    for (format, error) in WRONG_FORMATS {
        // The frame is still there after that.
        let seen = compare(&simple(&file, &[format, BGRA], [10, 10]));
        assert_eq!(seen.frames[0], (error, vec![EMPTY; 100]), "{format:?}");
        assert_eq!(seen.frames[1], (0, picture.clone()));
    }
    // Any masks.
    let mut rng = Rng(16);
    let mut errors = [0; 10];
    for _ in 0..50_000 {
        let bytes = [2, 4, 4, 4][rng.below(4)];
        let bits = 8 * bytes as usize;
        let mask = |rng: &mut Rng| {
            let mask = ((1_u64 << rng.below(12)) - 1) << rng.below(bits);
            let hole = if rng.below(8) == 0 { rng.bits() } else { 0 };
            (mask & !hole) as u32
        };
        let masks = [(); 3].map(|()| mask(&mut rng));
        let seen = compare(&simple(&file, &[Format(masks, bytes)], [10, 10]));
        errors[seen.frames[0].0 as usize] += 1;
    }
    for error in [0, 4, 5, 6, 7, 8] {
        assert!(errors[error] > 500, "{errors:?}");
    }
}

#[test]
fn sounds_match() {
    let file = header(1, 1, 1);
    for (name, sound) in [
        (c"video/intro.dpv", "video/intro.wav"),
        (c"intro", "intro.wav"),
        (c"a.b/intro", "a.b/intro.wav"),
        (c"a.b/in.tro.dpv", "a.b/in.tro.wav"),
        (c".dpv", ".wav"),
    ] {
        for channel in [-2, -1, 0, 77] {
            let seen = compare(&Play {
                name,
                channel,
                ..simple(&file, &[], [1, 1])
            });
            assert!(seen.messages.contains(&format!("sound {sound}, 0 0\n")));
            assert_eq!(seen.messages.contains("start -1 0, at"), channel != -2);
            assert_eq!(seen.messages.contains("stop channel"), channel >= 0);
        }
    }
    // As long as names in `Video` can be.
    let name = CString::new(vec![b'n'; MAX_NAME - 1]).unwrap();
    let seen = compare(&Play {
        name: &name,
        ..simple(&file, &[], [1, 1])
    });
    assert!(seen.messages.contains("nnn.wav, 0 0\n"));
}

#[test]
fn missing_files_match() {
    // SAFETY: all are C strings, nothing is opened, and null is allowed for the text.
    let [c, rust] = [c_dpvsimpledecode_open, dpvsimpledecode_open].map(|open| unsafe {
        console();
        let mut video: Box<Video> = Box::new(std::mem::zeroed());
        let mut problem = null();
        let name = c"missing.dpv".as_ptr().cast_mut();
        assert!(open(&mut *video, name, std::ptr::null_mut()).is_null());
        assert!(open(&mut *video, name, &mut problem).is_null());
        (CStr::from_ptr(problem), console())
    });
    assert_eq!(c, rust);
    assert_eq!(c.0, c"unable to open file");
}
