//! The numbers that the server keeps a client up to date about: health, ammunition,
//! monsters and so on.

/// How many there are.
pub const COUNT: usize = 256;

/// One bit for each of them.
pub type Marks = [u8; COUNT / 8];

/// What a client was told, and what it has to be told again: the last fields of
/// `client_t` that are about this.
#[repr(C)]
#[derive(Debug)]
pub struct Stats {
    changed: Marks,
    values: [i32; COUNT],
}

impl Stats {
    /// Takes new values, and marks those that differ.
    pub fn update(&mut self, new: &[i32; COUNT]) {
        for (i, (value, &new)) in self.values.iter_mut().zip(new).enumerate() {
            if *value != new {
                self.changed[i / 8] |= 1 << (i % 8);
                *value = new;
            }
        }
    }

    /// Marks stats that have to be sent again.
    pub fn mark(&mut self, stats: &Marks) {
        for (changed, stats) in self.changed.iter_mut().zip(stats) {
            *changed |= stats;
        }
    }

    /// The value of a stat that is marked, which removes the mark.
    pub fn take_change(&mut self, stat: u8) -> Option<i32> {
        let (byte, mask) = (usize::from(stat / 8), 1 << (stat % 8));
        let changed = self.changed[byte] & mask != 0;
        self.changed[byte] &= !mask;
        changed.then_some(self.values[usize::from(stat)])
    }
}

/// The stats that protocols without other means get as reliable messages. Quake
/// itself only sent the totals once, but a mod may add monsters during the game, and
/// a client may miss the messages about found secrets and killed monsters. Quake
/// sends the others from the first 32, which old clients know, in each frame.
pub const RELIABLE: [u8; 6] = [
    11, // secrets in the map
    12, // monsters in the map
    13, // found secrets
    14, // killed monsters
    16, // height of the view, for the client FTEQW
    21, // zoom
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_are_taken_once() {
        let mut stats = Stats {
            changed: [0; COUNT / 8],
            values: [0; COUNT],
        };
        let mut new = [0; COUNT];
        (new[0], new[13], new[255]) = (1, -5, 7);
        stats.update(&new);
        let taken = |stats: &mut Stats| [0, 1, 13, 255].map(|stat| stats.take_change(stat));
        assert_eq!(taken(&mut stats), [Some(1), None, Some(-5), Some(7)]);
        assert_eq!(taken(&mut stats), [None; 4]);
    }
}
