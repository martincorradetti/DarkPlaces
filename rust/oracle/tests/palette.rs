//! `palette.c` against its Rust replacement.

use std::ffi::{CStr, CString, c_int};
use std::ptr::{null, null_mut};
use std::sync::{Mutex, PoisonError};

use dp_ffi::palette::*;
use dp_ffi::r_modules::{MODULES, R_Modules_NewMap, R_Modules_Shutdown, R_Modules_Start};
use dp_oracle::utf8lib::{oracle_same_setting, oracle_setting_size};
use dp_oracle::{Rng, com_ents4::oracle_allocations, console, files::*, palette::*, r_modules::*};

/// The tables are the same for all threads.
static TABLES: Mutex<()> = Mutex::new(());

/// The name of the first table that isn't the same in both versions.
fn difference() -> Option<&'static str> {
    macro_rules! compare {
        ($($c:ident $rust:ident,)*) => {
            // SAFETY: only used by the thread that has the lock.
            $(if unsafe { $c } != $rust.get() {
                return Some(stringify!($rust));
            })*
        };
    }
    compare! {
        c_palette_rgb palette_rgb,
        c_palette_rgb_pantscolormap palette_rgb_pantscolormap,
        c_palette_rgb_shirtcolormap palette_rgb_shirtcolormap,
        c_palette_rgb_pantsscoreboard palette_rgb_pantsscoreboard,
        c_palette_rgb_shirtscoreboard palette_rgb_shirtscoreboard,
        c_palette_bgra_complete palette_bgra_complete,
        c_palette_bgra_font palette_bgra_font,
        c_palette_bgra_alpha palette_bgra_alpha,
        c_palette_bgra_nocolormap palette_bgra_nocolormap,
        c_palette_bgra_nocolormapnofullbrights palette_bgra_nocolormapnofullbrights,
        c_palette_bgra_nofullbrights palette_bgra_nofullbrights,
        c_palette_bgra_nofullbrights_transparent palette_bgra_nofullbrights_transparent,
        c_palette_bgra_onlyfullbrights palette_bgra_onlyfullbrights,
        c_palette_bgra_onlyfullbrights_transparent palette_bgra_onlyfullbrights_transparent,
        c_palette_bgra_pantsaswhite palette_bgra_pantsaswhite,
        c_palette_bgra_shirtaswhite palette_bgra_shirtaswhite,
        c_palette_bgra_transparent palette_bgra_transparent,
        c_palette_bgra_embeddedpic palette_bgra_embeddedpic,
        c_palette_featureflags palette_featureflags,
        c_q2palette_bgra_complete q2palette_bgra_complete,
    }
    None
}

/// How many blocks of memory are in use.
fn allocations() -> c_int {
    // SAFETY: no conditions.
    unsafe { oracle_allocations() }
}

/// Sets what the program was started with while `run` runs.
fn with_arguments(arguments: &[CString], run: impl FnOnce()) {
    let mut list: Vec<_> = arguments.iter().map(|a| a.as_ptr()).collect();
    list.push(null());
    // SAFETY: the list ends as it has to, and is replaced before it is gone.
    unsafe {
        oracle_set_arguments(arguments.len() as c_int, list.as_ptr());
        run();
        oracle_set_arguments(0, [null()].as_ptr());
    }
}

/// Lets both versions load the palettes, and compares everything. Returns what was
/// printed.
fn load(first: bool) -> Vec<u8> {
    let before = allocations();
    // SAFETY: the caller has the lock.
    unsafe {
        clear_modules();
        c_Palette_Init();
        // It has nothing to do when the graphics device is lost or restored.
        let [_, _, _, _, _, lost, restored] = c_rendermodule[0];
        assert_eq!([lost, restored], [0, 0]);
        if !first {
            console();
            c_R_Modules_Start();
            c_R_Modules_NewMap();
            c_R_Modules_Shutdown();
        }
    }
    let printed = console();
    let left = allocations() - before;
    Palette_Init();
    // SAFETY: as above.
    let modules = unsafe { MODULES.with(|modules| format!("{modules:?}")) };
    assert!(
        modules.contains("device_lost: None, device_restored: None"),
        "{modules}"
    );
    if !first {
        console();
        // SAFETY: as above.
        unsafe {
            R_Modules_Start();
            R_Modules_NewMap();
            R_Modules_Shutdown();
        }
    }
    assert_eq!(console(), printed);
    assert_eq!(allocations() - before, 2 * left);
    printed
}

#[test]
fn palettes_match() {
    let _lock = TABLES.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(41);
    let c_setting = (&raw const c_r_colormap_palette).cast_mut().cast();
    let rust_setting = (&raw const r_colormap_palette).cast_mut().cast();
    // The program always gets some list of arguments.
    with_arguments(&[], || {
        load(true);
    });
    assert_eq!(difference(), None);
    // SAFETY: both are settings.
    unsafe {
        assert_eq!(size_of_val(&r_colormap_palette), oracle_setting_size());
        assert!(oracle_same_setting(c_setting, rust_setting));
    }

    // How often each table was the built-in one or came from a file.
    let mut fallbacks = 0;
    for case in 0..5_000 {
        let sizes = [
            [0, 767, 768, 800],
            [95, 96, 191, 192],
            [16_384, 16_385, 16_385, 20_000],
            [767, 768, 769, 3_000],
        ];
        let mut files = sizes.map(|sizes| {
            let size = sizes[rng.below(4)];
            (rng.below(5) > 0).then(|| rng.bytes(size))
        });
        // Few or many colors that glow.
        if let Some(count) = files[2].as_mut().and_then(|f| f.get_mut(16_384)) {
            *count = [0, 1, 32, 100, 150, 230, 255, *count][rng.below(8)];
        }
        let path = [c"gfx/colormap_palette.lmp", c"other.lmp", c""][rng.below(3)];
        // SAFETY: a string that is never gone.
        unsafe {
            oracle_change_text(c_setting, path.as_ptr());
            oracle_change_text(rust_setting, path.as_ptr());
        }
        let mut arguments = vec![c"darkplaces".to_owned()];
        for name in [c"-texgamma", c"-texcontrast", c"-texbrightness"] {
            if rng.below(3) == 0 {
                let value = match rng.below(12) {
                    0 => "x".to_owned(),
                    1 => "nan".to_owned(),
                    2 => "-3".to_owned(),
                    3 => "inf".to_owned(),
                    4 => "0".to_owned(),
                    5 => "11".to_owned(),
                    _ => format!("{}", 1.0 + rng.signed()),
                };
                arguments.extend([name.to_owned(), CString::new(value).unwrap()]);
            }
        }
        let names: [&CStr; 4] = [
            c"gfx/palette.lmp",
            path,
            c"gfx/colormap.lmp",
            c"pics/colormap.pcx",
        ];
        let mut list: Vec<_> = names
            .iter()
            .copied()
            .zip(files.iter().map(|f| f.as_deref()))
            .collect();
        list.retain(|(name, _)| !name.is_empty());
        with_files(&list, || {
            with_arguments(&arguments, || {
                let printed = load(case % 2 == 0);
                fallbacks += usize::from(printed.windows(12).any(|text| text == b"falling back"));
            });
        });
        assert_eq!(difference(), None, "case {case}, {arguments:?}");
    }
    assert!((1_000..4_000).contains(&fallbacks), "{fallbacks}");
}

/// C stops the program here.
#[test]
fn missing_values_of_arguments_have_no_effect() {
    let _lock = TABLES.lock().unwrap_or_else(PoisonError::into_inner);
    with_arguments(&[], || Palette_Init());
    let expected = palette_bgra_complete.get();
    with_arguments(&[c"darkplaces".into(), c"-texgamma".into()], || {
        Palette_Init()
    });
    assert_eq!(palette_bgra_complete.get(), expected);
}

/// Whether all results fit into an `int`. If not, what C does is undefined.
fn defined([prescale, gamma, scale, base, boost]: [f32; 5], size: usize) -> bool {
    let step = f64::from(prescale) as f32 / (size as f32 - 1.0);
    (0..size).all(|i| {
        let level = f64::from(i as f32 * step);
        let level = f64::from(boost) * level / (f64::from(boost - 1.0) * level + 1.0);
        let level = level.powf(1.0 / f64::from(gamma)) * f64::from(scale) + f64::from(base);
        level.abs() < 30_000.0
    })
}

#[test]
fn gamma_tables_match() {
    let mut rng = Rng(42);
    let (mut middle, mut total, mut skipped) = (0, 0, 0);
    for case in 0..60_000 {
        let size = [1, 2, 3, 16, 17, 256, 300][rng.below(7)];
        let mut value = |low: f64, high: f64| {
            let special = [0.0, -0.0, 1.0, f64::NAN, f64::INFINITY, -1.0, 1e-30, 1e10];
            if rng.below(30) == 0 {
                special[rng.below(8)] as f32
            } else {
                (low + (high - low) * (rng.signed() + 1.0) / 2.0) as f32
            }
        };
        let prescale = if case % 3 == 0 { value(0.0, 3.0) } else { 1.0 };
        let parameters = [
            prescale,
            value(0.1, 5.0),
            value(0.0, 5.0),
            value(-1.0, 1.0),
            value(0.0, 5.0),
        ];
        let [prescale, gamma, scale, base, boost] = parameters;
        // One value more, to see that nothing is written behind the table.
        let mut bytes = [[7; 301]; 2];
        let mut words = [[7; 301]; 2];
        // SAFETY: the tables are large enough.
        unsafe {
            let count = size as c_int;
            if !defined(parameters, size) {
                // Has to end, and not write too much.
                BuildGammaTable8(
                    prescale,
                    gamma,
                    scale,
                    base,
                    boost,
                    bytes[0].as_mut_ptr(),
                    count,
                );
                BuildGammaTable16(
                    prescale,
                    gamma,
                    scale,
                    base,
                    boost,
                    words[0].as_mut_ptr(),
                    count,
                );
                assert_eq!((bytes[0][size], words[0][size]), (7, 7));
                skipped += 1;
                continue;
            }
            let [c, rust] = &mut bytes;
            c_BuildGammaTable8(prescale, gamma, scale, base, boost, c.as_mut_ptr(), count);
            BuildGammaTable8(
                prescale,
                gamma,
                scale,
                base,
                boost,
                rust.as_mut_ptr(),
                count,
            );
            let [c, rust] = &mut words;
            c_BuildGammaTable16(prescale, gamma, scale, base, boost, c.as_mut_ptr(), count);
            BuildGammaTable16(
                prescale,
                gamma,
                scale,
                base,
                boost,
                rust.as_mut_ptr(),
                count,
            );
        }
        for i in 0..301 {
            assert_eq!(
                bytes[1][i], bytes[0][i],
                "8 bits, {i} of {size}: {parameters:?}"
            );
            assert_eq!(
                words[1][i], words[0][i],
                "16 bits, {i} of {size}: {parameters:?}"
            );
        }
        total += size;
        middle += words[0][..size]
            .iter()
            .filter(|w| (1..65_535).contains(*w))
            .count();
    }
    assert!(skipped < 30_000, "{skipped}");
    assert!(middle * 5 > total, "{middle} of {total}");
    // The table with 8 bits has a rule for a division by zero.
    let mut bytes = [[7; 3]; 2];
    // SAFETY: the tables have this size.
    unsafe {
        c_BuildGammaTable8(1.0, 1.0, 1.0, 0.3, 0.0, bytes[0].as_mut_ptr(), 3);
        BuildGammaTable8(1.0, 1.0, 1.0, 0.3, 0.0, bytes[1].as_mut_ptr(), 3);
    }
    assert_eq!(bytes, [[77; 3]; 2]);
    // SAFETY: nothing is written.
    unsafe {
        BuildGammaTable8(1.0, 1.0, 1.0, 0.0, 1.0, null_mut(), 0);
        BuildGammaTable16(1.0, 1.0, 1.0, 0.0, 1.0, null_mut(), -5);
    }
}
