//! Music: the words that the user controls it with, and lists of tracks that are played in
//! turn.

/// What the user can do with the music. The names are from a time when it came from a CD.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// Allows music.
    On,
    /// Stops it, and doesn't allow any more.
    Off,
    /// Stops it, and forgets the names that were given to tracks.
    Reset,
    /// Stops it, and starts again.
    Rescan,
    /// Gives names to tracks.
    Remap,
    /// Does nothing without a CD.
    Close,
    /// Plays a track once.
    Play,
    /// Repeats a track.
    Loop,
    /// Stops the track.
    Stop,
    /// Stops the track for some time.
    Pause,
    /// Continues with it.
    Resume,
    /// Does nothing without a CD.
    Eject,
    /// Tells what is played.
    Info,
}

impl Command {
    /// All of them, with the word for each one.
    pub const ALL: [(&str, Self); 13] = [
        ("on", Self::On),
        ("off", Self::Off),
        ("reset", Self::Reset),
        ("rescan", Self::Rescan),
        ("remap", Self::Remap),
        ("close", Self::Close),
        ("play", Self::Play),
        ("loop", Self::Loop),
        ("stop", Self::Stop),
        ("pause", Self::Pause),
        ("resume", Self::Resume),
        ("eject", Self::Eject),
        ("info", Self::Info),
    ];

    /// The one for a word, in upper or lower case.
    pub fn parse(word: &[u8]) -> Option<Self> {
        let found = Self::ALL
            .iter()
            .find(|(name, _)| word.eq_ignore_ascii_case(name.as_bytes()));
        found.map(|&(_, command)| command)
    }

    /// Whether the user can't do this while a list of tracks is played.
    pub fn is_for_single_tracks(self) -> bool {
        matches!(
            self,
            Self::Play | Self::Loop | Self::Stop | Self::Pause | Self::Resume
        )
    }
}

/// Whether the name of a track is a number, or empty, which counts as 0.
pub fn is_number(name: &[u8]) -> bool {
    name.iter().all(u8::is_ascii_digit)
}

/// The next track of a list with `count` tracks, or the first one after the last one. A
/// negative number stays as it is. `random` is between 0 and 1, if any track can be the next.
pub fn next_track(current: i32, count: i32, random: Option<f64>) -> i32 {
    let next = match random {
        Some(random) => (random * f64::from(count)) as i32,
        None => current.wrapping_add(1),
    };
    keep_inside(next, count)
}

/// The same track, or the first one if the list has become shorter.
pub fn keep_inside(current: i32, count: i32) -> i32 {
    if current >= count { 0 } else { current }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words() {
        assert_eq!(Command::parse(b"play"), Some(Command::Play));
        assert_eq!(Command::parse(b"ReMap"), Some(Command::Remap));
        assert_eq!(Command::parse(b"o"), None);
        assert_eq!(Command::parse(b""), None);
        assert!(Command::Pause.is_for_single_tracks());
        assert!(!Command::Info.is_for_single_tracks());
    }

    #[test]
    fn numbers() {
        assert!(is_number(b"007") && is_number(b""));
        assert!(!is_number(b"-1") && !is_number(b"7b") && !is_number(b" 7"));
    }

    #[test]
    fn tracks() {
        assert_eq!(next_track(0, 3, None), 1);
        assert_eq!(next_track(2, 3, None), 0);
        assert_eq!(next_track(-5, 3, None), -4);
        assert_eq!(next_track(i32::MAX, 3, None), i32::MIN);
        assert_eq!(next_track(0, 3, Some(0.0)), 0);
        assert_eq!(next_track(0, 3, Some(0.999)), 2);
        assert_eq!(keep_inside(3, 3), 0);
        assert_eq!(keep_inside(2, 3), 2);
        assert_eq!(keep_inside(-1, 3), -1);
    }
}
