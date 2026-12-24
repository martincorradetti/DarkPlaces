//! How a file is split into messages for a client that downloads it.

/// `svc_stufftext`: a command for the client.
pub const COMMAND: u8 = 9;
/// `svc_downloaddata`: a part of the file.
pub const DATA: u8 = 50;
/// How much a message with a part of the file has besides that.
pub const HEADER: i32 = 1 + 4 + 2;

/// One of the messages.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    /// The first one: a command that starts the download.
    Start,
    /// The bytes from `start` on.
    Data {
        /// How many there are before these.
        start: usize,
        /// How many these are.
        size: usize,
    },
    /// The last one: a command that ends it.
    End,
}

impl Part {
    /// The message with this number, counted from 0, for a file of `size` bytes, if each
    /// message has space for `space` of them. `None` if there is no such message.
    pub fn new(number: i32, size: usize, space: i32) -> Option<Self> {
        let number = usize::try_from(number).ok()?;
        if number == 0 {
            return Some(Self::Start);
        }
        let space = usize::try_from(space).ok().filter(|&space| space > 0)?;
        let count = size.div_ceil(space);
        if number <= count {
            let start = (number - 1) * space;
            Some(Self::Data {
                start,
                size: (size - start).min(space),
            })
        } else {
            (number == count + 1).then_some(Self::End)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Part::{self, Data, End, Start};

    #[test]
    fn whole_files() {
        let parts = |size, space| -> Vec<Part> {
            (0..)
                .map_while(|i| Part::new(i, size, space))
                .take(10)
                .collect()
        };
        let data = |start, size| Data { start, size };
        assert_eq!(parts(0, 4), [Start, End]);
        assert_eq!(parts(4, 4), [Start, data(0, 4), End]);
        assert_eq!(
            parts(9, 4),
            [Start, data(0, 4), data(4, 4), data(8, 1), End]
        );
        // Without any space, there is nothing after the start.
        assert_eq!(parts(9, 0), [Start]);
        assert_eq!(Part::new(-1, 9, 4), None);
    }
}
