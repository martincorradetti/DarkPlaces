use std::ffi::{CString, c_uint};
use std::hint::black_box;
use std::ptr;

use dp_ffi::cvar::cvars_all;
use dp_oracle::cvar::*;
use dp_oracle::sv_save::oracle_written;

use crate::Bench;

const FLAGS: c_uint = 3;

pub fn run(bench: &Bench) {
    // About as many as a game has.
    let names: Vec<CString> = (0..3000)
        .map(|i| {
            let group = ["cl_", "sv_", "r_shadow_", "g_balance_", "hud_panel_"][i % 5];
            CString::new(format!("{group}{}", i * 7919 % 3001)).unwrap()
        })
        .collect();
    let lists = [(C, &raw mut c_cvars_all, 0), (RUST, &raw mut cvars_all, 1)];
    // SAFETY: only this thread uses the lists, and the settings stay where they are.
    unsafe {
        for (f, settings, version) in &lists {
            oracle_forget_settings(*settings, *version);
            oracle_setting_state(*version, 0, false, 0, 0);
            for (i, name) in names.iter().enumerate() {
                let archive = if i % 4 == 0 { 1 << 5 } else { 0 };
                let value = c"0.25".as_ptr();
                (f.Cvar_Get)(
                    *settings,
                    name.as_ptr(),
                    value,
                    FLAGS | archive,
                    ptr::null(),
                );
            }
        }
    }

    let compare = |name: &str, call: &dyn Fn(&Functions, *mut dp_ffi::cvar::Settings)| {
        let [c, rust] = &lists;
        bench.compare(name, &mut || call(&c.0, c.1), &mut || call(&rust.0, rust.1));
    };
    // SAFETY: the lists are complete, and the texts are strings.
    unsafe {
        compare("Cvar_FindVar 3000", &|f, settings| {
            for name in &names {
                black_box((f.Cvar_FindVar)(settings, name.as_ptr(), FLAGS));
            }
        });
        compare("Cvar_VariableValue 3000", &|f, settings| {
            for name in &names {
                black_box((f.Cvar_VariableValue)(settings, name.as_ptr(), FLAGS));
            }
        });
        compare("Cvar_Set twice", &|f, settings| {
            (f.Cvar_Set)(settings, names[5].as_ptr(), c"12.5".as_ptr());
            (f.Cvar_Set)(settings, names[5].as_ptr(), c"100".as_ptr());
        });
        compare("Cvar_SetValue twice", &|f, settings| {
            (f.Cvar_SetValue)(settings, names[6].as_ptr(), 0.75);
            (f.Cvar_SetValue)(settings, names[6].as_ptr(), 3.0);
        });
        compare("Cvar_Get and Cvar_Del_f", &|f, settings| {
            let name = c"r_temporary";
            (f.Cvar_Get)(settings, name.as_ptr(), c"1".as_ptr(), FLAGS, ptr::null());
            let words = [c"unset".as_ptr(), name.as_ptr()];
            (f.Cvar_Del_f)(oracle_setting_command(settings, FLAGS, 2, words.as_ptr()));
        });
        compare("Cvar_CompleteCountPossible", &|f, settings| {
            black_box((f.Cvar_CompleteCountPossible)(
                settings,
                c"r_sha".as_ptr(),
                FLAGS,
            ));
        });
        compare("Cvar_WriteVariables", &|f, settings| {
            (f.Cvar_WriteVariables)(settings, ptr::null_mut());
            let mut length = 0;
            black_box(oracle_written(&mut length));
        });
    }
}
