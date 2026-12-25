//! `.lno` files, which say where in the source code each statement of a program is.

/// The numbers at the start of a file.
const HEADER: usize = 6;

/// Where the statements of a program are.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Lines<'a> {
    lines: &'a [u8],
    columns: Option<&'a [u8]>,
}

impl<'a> Lines<'a> {
    /// Reads a file. It has to be for a program with this many global variables that have a
    /// name, numbers in all of them, fields with a name, and statements.
    ///
    /// Only the compiler GMQCC saves columns. They are ignored if nothing follows them.
    pub fn new(file: &'a [u8], counts: [usize; 4]) -> Option<Self> {
        let size = counts[3] * 4;
        let (header, rest) = file.split_at_checked(HEADER * 4)?;
        let lines = rest.get(..size)?;
        let expected = [1].into_iter().chain(counts);
        if &header[..4] != b"LNOF"
            || !numbers(&header[4..])
                .map(|x| x as u32 as usize)
                .eq(expected)
        {
            return None;
        }
        let columns = &rest[size..];
        Some(Self {
            lines,
            columns: (columns.len() > size).then(|| &columns[..size]),
        })
    }

    /// The line of each statement.
    pub fn lines(&self) -> impl Iterator<Item = i32> + 'a {
        numbers(self.lines)
    }

    /// The column of each statement.
    pub fn columns(&self) -> Option<impl Iterator<Item = i32> + 'a> {
        self.columns.map(numbers)
    }
}

/// The numbers in a part of the file.
fn numbers(bytes: &[u8]) -> impl Iterator<Item = i32> + '_ {
    (bytes.chunks_exact(4)).map(|x| i32::from_le_bytes([x[0], x[1], x[2], x[3]]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(numbers: &[i32]) -> Vec<u8> {
        let numbers = numbers.iter().flat_map(|x| x.to_le_bytes());
        b"LNOF".iter().copied().chain(numbers).collect()
    }

    #[test]
    fn lines_and_columns() {
        let counts = [5, 6, 7, 2];
        let data = file(&[1, 5, 6, 7, 2, 10, 11]);
        let read = Lines::new(&data, counts).unwrap();
        assert!(read.lines().eq([10, 11]));
        assert!(read.columns().is_none());

        // They only count if something follows them.
        let data = file(&[1, 5, 6, 7, 2, 10, 11, 20, 21]);
        assert!(Lines::new(&data, counts).unwrap().columns().is_none());
        let data = file(&[1, 5, 6, 7, 2, 10, 11, 20, 21, 0]);
        let read = Lines::new(&data, counts).unwrap();
        assert!(read.columns().unwrap().eq([20, 21]));
    }

    #[test]
    fn files_of_other_programs() {
        let counts = [5, 6, 7, 2];
        let good = [1, 5, 6, 7, 2, 10, 11];
        for place in 0..5 {
            let mut numbers = good;
            numbers[place] += 1;
            assert_eq!(Lines::new(&file(&numbers), counts), None);
        }
        let data = file(&good);
        assert_eq!(Lines::new(&data[..data.len() - 1], counts), None);
        assert_eq!(Lines::new(&data[..20], counts), None);
        assert_eq!(Lines::new(b"", counts), None);
        let mut other = data.clone();
        other[3] = b'G';
        assert_eq!(Lines::new(&other, counts), None);
    }
}
