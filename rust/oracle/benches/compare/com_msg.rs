use std::ffi::c_int;
use std::hint::black_box;
use std::mem::MaybeUninit;

use dp_ffi::com_msg::*;
use dp_oracle::com_msg::*;

use crate::Bench;

const DP7: c_int = 2;
const QUAKE: c_int = 11;

/// About what an update of 32 entities contains.
macro_rules! write {
    ($sb:ident, $protocol:ident, $long:ident, $short:ident, $byte:ident, $vector:ident, $angle:ident) => {
        for i in 0..32 {
            let f = i as f32 * 3.7;
            $short($sb, i);
            $long($sb, i << 20);
            $byte($sb, i);
            $vector($sb, &[f, -f, 0.5 * f], $protocol);
            $angle($sb, f, $protocol);
        }
    };
}

macro_rules! read {
    ($sb:ident, $protocol:ident, $long:ident, $short:ident, $vector:ident, $angle:ident) => {
        for _ in 0..32 {
            let mut v = [0.0; 3];
            black_box($short($sb));
            black_box($long($sb));
            $vector($sb, &mut v, $protocol);
            black_box((v, $angle($sb, $protocol)));
        }
    };
}

pub fn run(bench: &Bench) {
    let mut data = [0_u8; 1024];
    let mut message = MaybeUninit::uninit();
    let (sb, data) = (message.as_mut_ptr(), data.as_mut_ptr());
    for (name, protocol) in [("DP7", DP7), ("Quake", QUAKE)] {
        bench.compare(
            &format!("MSG_Write, 32 entities, {name}"),
            // SAFETY: everything fits into the message.
            &mut || unsafe {
                oracle_message(sb, data, 1024, false);
                write!(
                    sb,
                    protocol,
                    c_MSG_WriteLong,
                    c_MSG_WriteShort,
                    c_MSG_WriteByte,
                    c_MSG_WriteVector,
                    c_MSG_WriteAngle
                );
            },
            // SAFETY: as above.
            &mut || unsafe {
                oracle_message(sb, data, 1024, false);
                write!(
                    sb,
                    protocol,
                    MSG_WriteLong, MSG_WriteShort, MSG_WriteByte, MSG_WriteVector, MSG_WriteAngle
                );
            },
        );
        bench.compare(
            &format!("MSG_Read, 32 entities, {name}"),
            // SAFETY: the message is valid.
            &mut || unsafe {
                c_MSG_InitReadBuffer(sb, data, 1024);
                read!(
                    sb,
                    protocol,
                    c_MSG_ReadLittleLong,
                    c_MSG_ReadLittleShort,
                    c_MSG_ReadVector,
                    c_MSG_ReadAngle
                );
            },
            // SAFETY: as above.
            &mut || unsafe {
                MSG_InitReadBuffer(sb, data, 1024);
                read!(
                    sb,
                    protocol,
                    MSG_ReadLittleLong,
                    MSG_ReadLittleShort,
                    MSG_ReadVector,
                    MSG_ReadAngle
                );
            },
        );
    }
    let mut text = *b"a line of text that a server prints on the screen of a player\n\0";
    let mut out = [0; 256];
    let (length, text, out) = (text.len(), text.as_mut_ptr(), out.as_mut_ptr());
    bench.compare(
        "MSG_ReadString, 62 characters",
        // SAFETY: the text fits into the buffer.
        &mut || unsafe {
            c_MSG_InitReadBuffer(sb, text, length as c_int);
            black_box(c_MSG_ReadString_len(sb, out, 256));
        },
        // SAFETY: as above.
        &mut || unsafe {
            MSG_InitReadBuffer(sb, text, length as c_int);
            black_box(MSG_ReadString_len(sb, out, 256));
        },
    );
}
