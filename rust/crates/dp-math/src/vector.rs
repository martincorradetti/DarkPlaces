//! Vectors, boxes and transforms.

/// Three coordinates.
pub type Vec3 = [f32; 3];

/// Three rows of four: a rotation with the translation in the last column.
pub type Transform = [[f32; 4]; 3];

/// Dot product.
pub fn dot(a: Vec3, b: Vec3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The vector with length 1, and the length it had. A zero vector stays as it is.
pub fn normalize(v: Vec3) -> (Vec3, f32) {
    let length = dot(v, v).sqrt();
    if length == 0.0 {
        return (v, length);
    }
    let scale = 1.0 / length;
    (v.map(|x| x * scale), length)
}

/// Like [`normalize`], but rounds differently: only once between the squared
/// length and its inverse. Some C code depends on one, some on the other.
pub fn normalize_once(v: Vec3) -> Vec3 {
    let mut scale = dot(v, v);
    if scale != 0.0 {
        scale = (1.0 / f64::from(scale).sqrt()) as f32;
    }
    v.map(|x| x * scale)
}

/// The right and the up direction for something that looks forward without roll.
/// The same as converting to angles and back.
pub fn right_and_up(forward: Vec3) -> (Vec3, Vec3) {
    let [x, y, z] = forward;
    if x == 0.0 && y == 0.0 {
        let up = if z > 0.0 { -1.0 } else { 1.0 };
        return ([0.0, -1.0, 0.0], [up, 0.0, 0.0]);
    }
    (
        normalize_once([y, -x, 0.0]),
        normalize_once([-z * x, -z * y, x * x + y * y]),
    )
}

/// Cross product.
pub fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// The transform that applies `inner` first and then `outer`.
pub fn concat(outer: &Transform, inner: &Transform) -> Transform {
    outer.map(|row| {
        let mut out: [f32; 4] = std::array::from_fn(|column| {
            row[0] * inner[0][column] + row[1] * inner[1][column] + row[2] * inner[2][column]
        });
        out[3] += row[3];
        out
    })
}

/// The smallest box around some points, as its lowest and highest corner.
pub fn bounds(first: Vec3, others: &[Vec3]) -> (Vec3, Vec3) {
    let (mut mins, mut maxs) = (first, first);
    for point in others {
        for axis in 0..3 {
            let x = point[axis];
            mins[axis] = if mins[axis] < x { mins[axis] } else { x };
            maxs[axis] = if maxs[axis] > x { maxs[axis] } else { x };
        }
    }
    (mins, maxs)
}

/// Reads up to three numbers from text such as `'1 2 3'`, with or without the
/// quotes. `number` reads the one at an offset in the text, or gives zero if there
/// is none.
///
/// Returns the vector, with zeros for what is missing, and the number of the
/// element where reading stopped: 3 if there was nothing after the last one.
pub fn parse(text: &[u8], number: impl Fn(usize) -> f32) -> (Vec3, usize) {
    let mut out = [0.0; 3];
    let mut element = 0;
    let mut at = usize::from(text.starts_with(b"'"));
    while element < 3 {
        at += skip(&text[at..], |c| matches!(c, b' ' | b'\t'));
        out[element] = number(at);
        let is_number = matches!(text.get(at), Some(b'-' | b'+' | b'0'..=b'9'));
        if out[element] == 0.0 && !is_number {
            break;
        }
        at += skip(&text[at..], |c| !matches!(c, b' ' | b'\t' | b'\''));
        if text.get(at) == Some(&b'\'') {
            break;
        }
        element += 1;
    }
    (out, element)
}

/// How many bytes at the start of the text meet a condition.
fn skip(text: &[u8], condition: impl Fn(u8) -> bool) -> usize {
    text.iter()
        .position(|&c| !condition(c))
        .unwrap_or(text.len())
}

/// `1 / n` for every index `n`, and 0 for 0.
pub const fn reciprocals<const N: usize>() -> [f32; N] {
    let mut table = [0.0; N];
    let mut n = 1;
    while n < N {
        table[n] = 1.0 / n as f32;
        n += 1;
    }
    table
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vectors_are_parsed_with_and_without_quotes() {
        let read = |text: &str| {
            parse(text.as_bytes(), |at| {
                let word = text[at..].split([' ', '\t', '\'']).next().unwrap();
                word.parse().unwrap_or(0.0)
            })
        };
        assert_eq!(read("'1 -2.5  3'"), ([1.0, -2.5, 3.0], 2));
        assert_eq!(read("1\t0 3"), ([1.0, 0.0, 3.0], 3));
        assert_eq!(read(" 7 x 3"), ([7.0, 0.0, 0.0], 1));
        assert_eq!(read(""), ([0.0; 3], 0));
    }

    #[test]
    fn the_axes_of_a_direction_are_perpendicular() {
        let forward = normalize([1.0, 2.0, -3.0]).0;
        let (right, up) = right_and_up(forward);
        for (a, b) in [(forward, right), (forward, up), (right, up)] {
            assert!(dot(a, b).abs() < 1e-6);
        }
        assert!(up[2] > 0.0);
    }
}
