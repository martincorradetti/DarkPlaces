use std::hint::black_box;

use dp_ffi::protocol::*;
use dp_net::stats::COUNT;
use dp_oracle::protocol::*;

use crate::Bench;

pub fn run(bench: &Bench) {
    // SAFETY: the strings are strings, there is a client, and its message starts again
    // when it is full.
    unsafe {
        bench.compare(
            "Protocol_EnumForName",
            &mut || {
                black_box(c_Protocol_EnumForName(black_box(c"QUAKE".as_ptr())));
            },
            &mut || {
                black_box(Protocol_EnumForName(black_box(c"QUAKE".as_ptr())));
            },
        );
        // What the server does for each client in each frame: a few stats have changed.
        oracle_set_protocol(11);
        let client = oracle_client(8000, true);
        oracle_use_client(client);
        let mut stats = [[0; COUNT]; 2];
        for stat in [0, 3, 13, 14, 40] {
            stats[1][stat] = 100;
        }
        let (mut c, mut rust) = (0, 0);
        bench.compare(
            "Protocol_UpdateClientStats",
            &mut || {
                c ^= 1;
                c_Protocol_UpdateClientStats(&stats[c]);
            },
            &mut || {
                rust ^= 1;
                Protocol_UpdateClientStats(&stats[rust]);
            },
        );
        bench.compare(
            "Protocol_WriteStatsReliable",
            &mut || {
                c ^= 1;
                c_Protocol_UpdateClientStats(&stats[c]);
                c_Protocol_WriteStatsReliable();
            },
            &mut || {
                rust ^= 1;
                Protocol_UpdateClientStats(&stats[rust]);
                Protocol_WriteStatsReliable();
            },
        );
        oracle_free_client(client);
    }
}
