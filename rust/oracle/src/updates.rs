//! Random updates of entities for the protocols DP1 to DP4.

use std::ffi::c_int;

use dp_net::entity::EntityState;
use dp_net::update::part;

use crate::Rng;

/// `PROTOCOL_DARKPLACES2`
const DP2: c_int = 7;
/// All `E_` flags with a meaning, without those that extend them.
const PARTS: u32 = 0x187f_7f7f;

/// How many bytes an entity with these parts has.
fn size(parts: u32, flags: u8, protocol: c_int) -> usize {
    let count = |mask: u32| (parts & mask).count_ones() as usize;
    let is_low = flags & 16 != 0;
    let origin = if is_low || protocol == DP2 { 2 } else { 4 };
    let angle = if (3..=4).contains(&protocol) && !is_low {
        2
    } else {
        1
    };
    let bytes = PARTS & !(7 | 7 << 3 | part::LIGHT | part::ATTACHMENT);
    count(7) * origin
        + count(7 << 3) * angle
        + count(bytes)
        + count(part::LIGHT) * 8
        + count(part::ATTACHMENT) * 3
}

/// Appends an update with random contents.
pub fn update(rng: &mut Rng, number: usize, protocol: c_int, bytes: &mut Vec<u8>) {
    let mut parts = match rng.below(4) {
        0 => PARTS,
        1 => rng.bits() as u32 & PARTS,
        _ => (rng.bits() & rng.bits() & rng.bits()) as u32 & PARTS,
    };
    // Some always have a low precision, others never.
    let is_low = number % 3 == 0;
    let mut flags = rng.bits() as u8 & !16;
    if is_low {
        flags |= 16;
        parts |= part::FLAGS;
    }
    let mut extended = parts;
    for (limit, extend) in [(8, 1 << 7), (16, 1 << 15), (24, 1 << 23)] {
        if parts >> limit != 0 {
            extended |= extend;
        }
    }
    bytes.extend((number as u16).to_le_bytes());
    bytes.push(extended as u8);
    for (shift, extend) in [(8, 1 << 7), (16, 1 << 15), (24, 1 << 23)] {
        if extended & extend != 0 {
            bytes.push((extended >> shift) as u8);
        }
    }
    let fields = bytes.len();
    bytes.extend(rng.bytes(size(parts, flags, protocol)));
    if parts & part::FLAGS != 0 {
        // With DP2, they are in front of the attachment, light and so on.
        let place = if protocol == DP2 {
            size(
                parts
                    & !(part::FLAGS
                        | part::ATTACHMENT
                        | part::LIGHT
                        | part::LIGHT_STYLE
                        | part::LIGHT_FLAGS),
                flags,
                protocol,
            )
        } else {
            0
        };
        bytes[fields + place] = flags;
    }
    // Floats that aren't numbers are rare in a game.
    if protocol != DP2 && !is_low && rng.below(20) > 0 {
        let start = fields + usize::from(parts & part::FLAGS != 0);
        for i in 0..(parts & 7).count_ones() as usize {
            let x = rng.signed() as f32 * 5_000.0;
            bytes[start + i * 4..][..4].copy_from_slice(&x.to_le_bytes());
        }
    }
}

/// Whether two states have the same bits.
pub fn are_equal(a: &EntityState, b: &EntityState) -> bool {
    // NaN isn't equal to itself, and only these can be NaN.
    let split = |state: &EntityState| {
        let bits = [state.origin, state.angles].map(|x| x.map(f32::to_bits));
        let (origin, angles) = ([0.0; 3], [0.0; 3]);
        (
            bits,
            EntityState {
                origin,
                angles,
                ..*state
            },
        )
    };
    split(a) == split(b)
}
