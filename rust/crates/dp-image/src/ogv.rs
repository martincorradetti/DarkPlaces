//! Videos in Ogg files, with pictures that are compressed as Theora and sound as Vorbis. The
//! libraries do most of the work. This is what they are asked for, and in which order the
//! pages of the two streams are written.
//!
//! Derived from `cap_ogg.c`.

/// What the user wants the pictures to be like.
#[derive(Clone, Copy, Debug, Default)]
pub struct Wishes {
    /// In 1000 bits per second. The quality decides if it isn't positive.
    pub bitrate: i32,
    /// From 0 to 63, which is the best. The bitrate decides if it is something else.
    pub quality: i32,
    /// How many times the bitrate a key frame can have, at least 1.
    pub key_frame_factor: f32,
    /// How many frames there are at most from a key frame to the next one.
    pub key_frame_most: i32,
    /// How many frames there are at least from a key frame to the next one.
    pub key_frame_least: i32,
    /// From 0 to 100: how different a picture is that becomes a key frame.
    pub key_frame_threshold: i32,
    /// From 0 to 6.
    pub noise_sensitivity: i32,
    /// From 0 to 2.
    pub sharpness: i32,
}

/// How to compress the pictures, in the terms of `libtheora`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Encoding {
    /// Bits per second, or -1.
    pub bitrate: i32,
    /// From 0 to 63.
    pub quality: i32,
    /// Bits per second for key frames, or -1 as an unsigned number.
    pub key_frame_bitrate: u32,
    /// How many frames there are at most from a key frame to the next one.
    pub key_frame_most: u32,
    /// How many frames are at least between two key frames, which is one less than the
    /// distance.
    pub key_frame_least: u32,
    /// Whether the library decides which frames are key frames.
    pub key_frame_auto: bool,
    /// From 0 to 100.
    pub key_frame_threshold: i32,
    /// From 0 to 6.
    pub noise_sensitivity: i32,
    /// From 0 to 2.
    pub sharpness: i32,
    /// Whether the user wants a bitrate that isn't sensible.
    pub odd_bitrate: bool,
}

impl Encoding {
    /// Brings the wishes into their ranges.
    pub fn new(wishes: &Wishes) -> Self {
        let mut bitrate = wishes.bitrate.wrapping_mul(1000);
        let has_bitrate = bitrate > 0;
        // This is -1 for the library.
        let mut key_frame_bitrate = u32::MAX;
        if has_bitrate {
            // Not `max`, which would hide a factor that isn't a number.
            let factor = wishes.key_frame_factor;
            let most = bitrate as f32 * if 1.0 > factor { 1.0 } else { factor };
            // What is too large becomes this, as with C on x86.
            let fits = most < 2_147_483_648.0;
            key_frame_bitrate = if fits { most as u32 } else { 1 << 31 };
        } else {
            bitrate = -1;
        }
        let odd_bitrate = has_bitrate && !(45_000..=2_000_000).contains(&bitrate);

        let mut quality = wishes.quality;
        if !(0..=63).contains(&quality) {
            quality = 63;
            if !has_bitrate {
                bitrate = i32::MAX;
                key_frame_bitrate = i32::MAX as u32;
            }
        }

        let most = wishes.key_frame_most.clamp(1, 1000);
        let least = wishes.key_frame_least.clamp(1, most);
        Self {
            bitrate,
            quality,
            key_frame_bitrate,
            key_frame_most: most as u32,
            key_frame_least: least as u32 - 1,
            key_frame_auto: most != least,
            key_frame_threshold: wishes.key_frame_threshold.clamp(0, 100),
            noise_sensitivity: wishes.noise_sensitivity.clamp(0, 6),
            sharpness: wishes.sharpness.clamp(0, 2),
            odd_bitrate,
        }
    }
}

/// How well the sound is compressed, in the terms of `libvorbisenc`, for what the user wants,
/// from -1 to 10.
pub fn sound_quality(wish: f32) -> f32 {
    let wish = if wish >= -1.0 { wish.min(10.0) } else { -1.0 };
    (f64::from(wish) * 0.099) as f32
}

/// For each speaker of the engine its place in a Vorbis stream with 1 to 8 of them. Vorbis
/// doesn't define those with 7 and 8.
pub fn speaker_places(speakers: usize) -> &'static [usize] {
    match speakers {
        0 | 1 => &[0],
        2 => &[0, 1],
        3 => &[0, 1, 2],
        4 => &[0, 1, 2, 3],
        // The front ones, the rear ones, and then the center.
        5 => &[0, 2, 3, 4, 1],
        6 => &[0, 2, 3, 4, 1, 5],
        7 => &[0, 2, 3, 4, 1, 5, 6],
        _ => &[0, 2, 3, 4, 1, 5, 6, 7],
    }
}

/// How large a page of an Ogg file can be, from RFC 3533.
pub const PAGE_SIZE: usize = 65307;

/// Space for a page of one stream, which waits until it is clear that no page of the other
/// stream comes first. It is large, and all zeros is an empty one.
#[derive(Debug)]
pub struct Page {
    used: usize,
    /// When it ends, in seconds.
    time: f64,
    data: [u8; PAGE_SIZE],
}

impl Page {
    /// Whether there is no page here.
    pub fn is_empty(&self) -> bool {
        self.used == 0
    }

    /// Stores a page that ends at `time`. Returns false if it is too large.
    pub fn store(&mut self, header: &[u8], body: &[u8], time: f64) -> bool {
        let used = header.len() + body.len();
        let Some(data) = self.data.get_mut(..used) else {
            return false;
        };
        let (start, rest) = data.split_at_mut(header.len());
        start.copy_from_slice(header);
        rest.copy_from_slice(body);
        (self.used, self.time) = (used, time);
        true
    }

    /// What to write. Empty if there is no page here. Another one can be stored afterwards.
    pub fn take(&mut self) -> &[u8] {
        let used = std::mem::take(&mut self.used);
        &self.data[..used]
    }
}

/// The page that ends first, or the one with sound if both do at the same time. `None` if one
/// of them isn't there yet.
pub fn first_page<'a>(pictures: &'a mut Page, sound: &'a mut Page) -> Option<&'a mut Page> {
    if pictures.is_empty() || sound.is_empty() {
        None
    } else if pictures.time < sound.time {
        Some(pictures)
    } else {
        Some(sound)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page() -> Box<Page> {
        Box::new(Page {
            used: 0,
            time: 0.0,
            data: [0; PAGE_SIZE],
        })
    }

    #[test]
    fn bitrate_or_quality() {
        let mut wishes = Wishes {
            bitrate: -1,
            quality: 48,
            key_frame_factor: 1.5,
            key_frame_most: 64,
            key_frame_least: 8,
            ..Wishes::default()
        };
        let encoding = Encoding::new(&wishes);
        assert_eq!((encoding.bitrate, encoding.quality), (-1, 48));
        assert_eq!(encoding.key_frame_bitrate, u32::MAX);
        assert_eq!((encoding.key_frame_most, encoding.key_frame_least), (64, 7));
        assert!(encoding.key_frame_auto && !encoding.odd_bitrate);

        wishes.quality = -1;
        let encoding = Encoding::new(&wishes);
        assert_eq!((encoding.bitrate, encoding.quality), (i32::MAX, 63));

        (wishes.bitrate, wishes.key_frame_most) = (3000, 5);
        let encoding = Encoding::new(&wishes);
        assert_eq!((encoding.bitrate, encoding.quality), (3_000_000, 63));
        assert_eq!(encoding.key_frame_bitrate, 4_500_000);
        assert!(!encoding.key_frame_auto && encoding.odd_bitrate);
    }

    #[test]
    fn speakers_have_different_places() {
        for speakers in 1..=8 {
            let mut places = speaker_places(speakers).to_vec();
            places.sort_unstable();
            assert!(places.into_iter().eq(0..speakers));
        }
    }

    #[test]
    fn pages_are_ordered_by_time() {
        let (mut pictures, mut sound) = (page(), page());
        assert!(pictures.store(b"head", b"one", 1.0));
        assert!(first_page(&mut pictures, &mut sound).is_none());
        assert!(sound.store(b"head", b"two", 1.0));
        let first = first_page(&mut pictures, &mut sound).unwrap();
        assert_eq!(first.take(), b"headtwo");
        assert!(first.is_empty());
        assert!(sound.store(b"head", b"three", 1.5));
        let first = first_page(&mut pictures, &mut sound).unwrap();
        assert_eq!(first.take(), b"headone");
    }

    #[test]
    fn a_page_has_a_largest_size() {
        let mut page = page();
        assert!(!page.store(&[0; 1], &[0; PAGE_SIZE], 0.0));
        assert!(page.is_empty());
        assert!(page.store(&[0; 1], &[0; PAGE_SIZE - 1], 0.0));
        assert_eq!(page.take().len(), PAGE_SIZE);
    }
}
