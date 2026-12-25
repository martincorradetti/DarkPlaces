//! Which part of the engine a block belongs to.
//!
//! The name of the file says it, except for files that allocate memory for others. For these,
//! the pool does.

/// The start of names of files, and the part of the engine. The first one that fits counts.
const FILES: [(&str, &str); 71] = [
    ("cl_collision", "client"),
    ("cl_gecko", "interface"),
    ("cl_particles", "renderer"),
    ("cl_screen", "interface"),
    ("cl_video", "video"),
    ("clvm_", "game programs"),
    ("cl_", "client"),
    ("csprogs", "game programs"),
    ("mvm_", "game programs"),
    ("svvm_", "game programs"),
    ("prvm_", "game programs"),
    ("program", "game programs"),
    ("bih", "maps and models"),
    ("collision", "maps and models"),
    ("curves", "maps and models"),
    ("mod_", "maps and models"),
    ("model_", "maps and models"),
    ("polygon", "maps and models"),
    ("portals", "maps and models"),
    ("svbsp", "maps and models"),
    ("dpvsimpledecode", "video"),
    ("dpsoftrast", "renderer"),
    ("cap_", "video"),
    ("vid_", "renderer"),
    ("gl_", "renderer"),
    ("r_", "renderer"),
    ("meshqueue", "renderer"),
    ("draw", "renderer"),
    ("image", "textures"),
    ("jpeg", "textures"),
    ("palette", "textures"),
    ("wad", "textures"),
    ("ft2", "fonts"),
    ("snd_", "sound"),
    ("sound", "sound"),
    ("cd_", "sound"),
    ("sv_", "server"),
    ("phys", "server"),
    ("world", "server"),
    ("view", "client"),
    ("host", "engine"),
    ("sys_", "engine"),
    ("thread_", "engine"),
    ("taskqueue", "engine"),
    ("zone", "engine"),
    ("crypto", "network"),
    ("hmac", "network"),
    ("mdfour", "network"),
    ("lhnet", "network"),
    ("libcurl", "network"),
    ("net", "network"),
    ("protocol", "network"),
    ("com_msg", "network"),
    ("com_ents", "network"),
    ("com_infostring", "network"),
    ("message", "network"),
    ("database", "network"),
    ("recording", "network"),
    ("demo", "network"),
    ("com_game", "engine"),
    ("com_", "engine"),
    ("cmd", "console"),
    ("console", "console"),
    ("cvar", "console"),
    ("filematch", "files"),
    ("fs", "files"),
    ("file", "files"),
    ("keys", "interface"),
    ("menu", "interface"),
    ("sbar", "interface"),
    ("utf8lib", "engine"),
];

/// Files that allocate memory for others.
const HELPERS: [&str; 6] = ["common.", "fs.", "file.", "utf8lib.", "zone.", "cmd."];

/// Names of pools, and the part of the engine.
const POOLS: [(&str, &str); 20] = [
    ("commands", "console"),
    ("Command buffer", "console"),
    ("server", "server"),
    ("Server Progs", "game programs"),
    ("client (per-level memory)", "client"),
    ("client (long term memory)", "client"),
    ("file management", "files"),
    ("Renderer", "renderer"),
    ("VMPARTICLESPAWNER", "game programs"),
    ("collision cache", "maps and models"),
    ("FONT", "fonts"),
    ("FONTS", "fonts"),
    ("sound", "sound"),
    ("crypto", "network"),
    ("modelinfo", "maps and models"),
    ("q3shaders", "textures"),
    ("texture management", "textures"),
    ("network connections", "network"),
    ("Temporary Memory", "temporary"),
    ("Zone", "engine"),
];

/// Endings of names of files that have a pool of their own.
const POOL_ENDINGS: [(&str, &str); 1] = [(".dat", "game programs")];

/// The name of a file without the way to it from where the compiler ran.
pub fn short(file: &str) -> &str {
    file.rfind("../").map_or(file, |place| &file[place + 3..])
}

/// The part of the engine that allocates memory here for a pool with this name.
pub fn subsystem(file: &str, pool: &str) -> &'static str {
    let file = short(file);
    let is_helper = HELPERS.iter().any(|name| file.starts_with(name));
    if !is_helper {
        if let Some((_, part)) = FILES.iter().find(|(start, _)| file.starts_with(start)) {
            return part;
        }
    }
    let known = POOLS.iter().find(|&&(name, _)| name == pool);
    let known = known.or_else(|| POOL_ENDINGS.iter().find(|(end, _)| pool.ends_with(end)));
    match known {
        Some((_, part)) => part,
        // The others are named after models.
        None if pool.contains('.') || pool.starts_with('*') => "maps and models",
        None => "other",
    }
}
