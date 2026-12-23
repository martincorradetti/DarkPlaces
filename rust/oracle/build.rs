//! Compiles the original C files under different symbol names, so that a test
//! can call the C and the Rust version of a function side by side.

use std::path::Path;

/// Each migrated C file with the symbols it exports.
const FILES: &[(&str, &[&str])] = &[
    ("bih.c", &["BIH_Build", "BIH_GetTriangleListForBox"]),
    (
        "com_crc16.c",
        &[
            "CRC_Block",
            "CRC_Block_CaseInsensitive",
            "COM_BlockSequenceCRCByteQW",
        ],
    ),
    (
        "com_ents.c",
        &[
            "EntityFrame_AllocDatabase",
            "EntityFrame_FreeDatabase",
            "EntityFrame_ClearDatabase",
            "EntityFrame_Clear",
            "EntityFrame_AckFrame",
            "EntityFrame_FetchFrame",
        ],
    ),
    (
        "com_ents4.c",
        &[
            "EntityFrame4_AllocDatabase",
            "EntityFrame4_FreeDatabase",
            "EntityFrame4_ResetDatabase",
            "EntityFrame4_GetReferenceEntity",
            "EntityFrame4_AddCommitEntity",
            "EntityFrame4_AckFrame",
        ],
    ),
    (
        "com_infostring.c",
        &[
            "InfoString_GetValue",
            "InfoString_SetValue",
            "InfoString_Print",
        ],
    ),
    (
        "curves.c",
        &[
            "Q3PatchDimForTess",
            "Q3PatchTesselateFloat",
            "Q3PatchTesselationOnX",
            "Q3PatchTesselationOnY",
            "Q3PatchTriangleElements",
            "Q3PatchAdjustTesselation",
        ],
    ),
    (
        "fractalnoise.c",
        &["fractalnoise", "fractalnoisequick", "noise4f"],
    ),
    ("hmac.c", &["hmac"]),
    (
        "mathlib.c",
        &[
            "VectorVectors",
            "CeilPowerOf2",
            "PlaneClassify",
            "BoxOnPlaneSide",
            "AngleVectors",
            "AngleVectorsFLU",
            "AngleVectorsDuke3DFLU",
            "AnglesFromVectors",
            "VectorNormalizeLength",
            "R_ConcatTransforms",
            "Mathlib_Init",
            "Matrix4x4_Print",
            "Math_atov",
            "BoxFromPoints",
            "LoopingFrameNumberFromDouble",
            "Math_RandomSeed_FromInts",
            "Math_randomf",
            "Math_crandomf",
            "vec3_origin",
            "ixtable",
            "m_bytenormals",
        ],
    ),
    (
        "mdfour.c",
        &["mdfour", "Com_BlockChecksum", "Com_BlockFullChecksum"],
    ),
    (
        "polygon.c",
        &[
            "PolygonF_QuadForPlane",
            "PolygonD_QuadForPlane",
            "PolygonF_Clip",
            "PolygonD_Clip",
            "PolygonF_Divide",
            "PolygonD_Divide",
        ],
    ),
    ("svbsp.c", &["SVBSP_Init", "SVBSP_AddPolygon"]),
];

fn main() {
    let engine = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut build = cc::Build::new();
    // The flags of the engine's release build (OPTIM_RELEASE in makefile.inc),
    // since they decide how floating point code behaves.
    build
        .include(&engine)
        .no_default_flags(true)
        .flag("-O3")
        .flag("-fno-math-errno")
        .flag("-fno-trapping-math")
        .flag("-fPIC")
        .flag("-D_FILE_OFFSET_BITS=64")
        .flag("-D__KERNEL_STRICT_NAMES")
        .warnings(false);
    if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86_64") {
        build.flag("-mno-avx");
    }

    // Both sides call these. The linker reads the library before it knows that
    // the Rust side needs them, so ask for one of them from the start.
    let services = "src/engine.c";
    println!("cargo::rerun-if-changed={services}");
    println!("cargo::rustc-link-arg=-Wl,-u,Con_Printf");
    build.file(services);

    // The files need this table, but not the rest of `protocol.c`, which would
    // need half of the engine.
    let protocol = engine.join("protocol.c");
    println!("cargo::rerun-if-changed={}", protocol.display());
    let text = std::fs::read_to_string(protocol).unwrap();
    let (table, _) = text.split_once("\n};\n").expect("the end of defaultstate");
    let copy = Path::new(&std::env::var("OUT_DIR").unwrap()).join("defaultstate.c");
    std::fs::write(&copy, format!("{table}\n}};\n")).unwrap();
    build.file(copy);

    for (file, symbols) in FILES {
        let path = engine.join(file);
        println!("cargo::rerun-if-changed={}", path.display());
        build.file(path);
        for symbol in *symbols {
            build.define(symbol, format!("c_{symbol}").as_str());
        }
    }
    build.compile("dp_original_c");
}
