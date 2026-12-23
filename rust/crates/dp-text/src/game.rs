//! The games that the engine knows, with their names and directories, and how it finds
//! out which one it is running.
//!
//! Derived from `com_game.c`.

use core::ffi::CStr;

/// A game. The numbers are those of `gamemode_t`.
#[allow(missing_docs, reason = "the names say it all")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub enum Mode {
    Normal,
    Hipnotic,
    Rogue,
    Quoth,
    Nehahra,
    Nexuiz,
    Xonotic,
    Transfusion,
    GoodVsBad2,
    Teu,
    BattleMech,
    Zymotic,
    Setheral,
    Tenebrae,
    Neoteric,
    OpenQuartz,
    Prydon,
    DeluxeQuake,
    TheHunted,
    DefeatInDetail2,
    Darsana,
    ContagionTheory,
    Edu2p,
    Prophecy,
    BloodOmnicide,
    SteelStorm,
    SteelStorm2,
    SteelStormAmmo,
    SteelStormRevenants,
    TomesOfMephistopheles,
    StrapBomb,
    MoonHelm,
    VoreTournament,
    Doombringer,
    BattleMetal,
    Quake15,
    Ad,
    Ctsj2,
}

/// What the engine knows about a game.
#[derive(Debug)]
pub struct Game {
    /// Which one it is.
    pub mode: Mode,
    /// Changing directories while the engine runs can only switch between games with the
    /// same group.
    pub group: Mode,
    /// The program is for this game if its name contains this, in lower case.
    program: &'static str,
    /// The argument of the program that selects the game.
    pub option: &'static CStr,
    /// The name.
    pub name: &'static CStr,
    /// The name for lists of servers.
    pub network_name: &'static CStr,
    /// Where its files are.
    pub directory: &'static CStr,
    /// Where the files are that replace some of those.
    pub mod_directory: Option<&'static CStr>,
    /// How the names of screenshots start.
    pub screenshot_name: &'static CStr,
    /// The directory for the files of a user.
    pub user_directory: &'static CStr,
}

/// The mode, the group, a part of the name of the program, the option, the name, the name
/// for lists of servers if that is another one, the directories, the name of screenshots,
/// and the directory for users.
macro_rules! games {
    ($($mode:ident of $group:ident: $program:literal, $option:literal,
        $name:literal $(as $network:literal)?, $directory:literal $(+ $mod:literal)?,
        $screenshot:literal, $user:literal;)*) => {
        [$(Game {
            mode: Mode::$mode,
            group: Mode::$group,
            program: $program,
            option: $option,
            name: $name,
            network_name: games!(@first $($network)? $name),
            directory: $directory,
            mod_directory: games!(@optional $($mod)?),
            screenshot_name: $screenshot,
            user_directory: $user,
        }),*]
    };
    (@first $first:literal $($other:literal)?) => { $first };
    (@optional) => { None };
    (@optional $value:literal) => { Some($value) };
}

/// All games. If more than one fits, the last one counts, except for directories. The
/// first is for everything else.
pub static GAMES: [Game; 38] = games! {
    Normal of Normal: "", c"-quake", c"DarkPlaces-Quake",
        c"id1", c"dp", c"darkplaces";
    Hipnotic of Normal: "hipnotic", c"-hipnotic", c"Darkplaces-Hipnotic",
        c"id1" + c"hipnotic", c"dp", c"darkplaces";
    Rogue of Normal: "rogue", c"-rogue", c"Darkplaces-Rogue",
        c"id1" + c"rogue", c"dp", c"darkplaces";
    Nehahra of Normal: "nehahra", c"-nehahra", c"DarkPlaces-Nehahra",
        c"id1" + c"nehahra", c"dp", c"darkplaces";
    Quoth of Normal: "quoth", c"-quoth", c"Darkplaces-Quoth",
        c"id1" + c"quoth", c"dp", c"darkplaces";
    Nexuiz of Nexuiz: "nexuiz", c"-nexuiz", c"Nexuiz",
        c"data", c"nexuiz", c"nexuiz";
    Xonotic of Xonotic: "xonotic", c"-xonotic", c"Xonotic",
        c"data", c"xonotic", c"xonotic";
    Transfusion of Transfusion: "transfusion", c"-transfusion", c"Transfusion",
        c"basetf", c"transfusion", c"transfusion";
    GoodVsBad2 of GoodVsBad2: "gvb2", c"-goodvsbad2", c"GoodVs.Bad2",
        c"rts", c"gvb2", c"gvb2";
    Teu of Teu: "teu", c"-teu", c"TheEvilUnleashed",
        c"baseteu", c"teu", c"teu";
    BattleMech of BattleMech: "battlemech", c"-battlemech", c"Battlemech",
        c"base", c"battlemech", c"battlemech";
    Zymotic of Zymotic: "zymotic", c"-zymotic", c"Zymotic",
        c"basezym", c"zymotic", c"zymotic";
    Setheral of Setheral: "setheral", c"-setheral", c"Setheral",
        c"data", c"setheral", c"setheral";
    Tenebrae of Normal: "tenebrae", c"-tenebrae", c"DarkPlaces-Tenebrae",
        c"id1" + c"tenebrae", c"dp", c"darkplaces";
    Neoteric of Normal: "neoteric", c"-neoteric", c"Neoteric",
        c"id1" + c"neobase", c"neo", c"darkplaces";
    OpenQuartz of Normal: "openquartz", c"-openquartz", c"OpenQuartz",
        c"id1", c"openquartz", c"darkplaces";
    Prydon of Normal: "prydon", c"-prydon", c"PrydonGate",
        c"id1" + c"prydon", c"prydon", c"darkplaces";
    DeluxeQuake of DeluxeQuake: "dq", c"-dq", c"Deluxe Quake" as c"Deluxe_Quake",
        c"basedq" + c"extradq", c"basedq", c"dq";
    TheHunted of TheHunted: "thehunted", c"-thehunted", c"The Hunted" as c"The_Hunted",
        c"thdata", c"th", c"thehunted";
    DefeatInDetail2 of DefeatInDetail2: "did2", c"-did2", c"Defeat In Detail 2" as c"Defeat_In_Detail_2",
        c"data", c"did2_", c"did2";
    Darsana of Darsana: "darsana", c"-darsana", c"Darsana",
        c"ddata", c"darsana", c"darsana";
    ContagionTheory of ContagionTheory: "contagiontheory", c"-contagiontheory", c"Contagion Theory" as c"Contagion_Theory",
        c"ctdata", c"ct", c"contagiontheory";
    Edu2p of Edu2p: "edu2p", c"-edu2p", c"EDU2 Prototype" as c"EDU2_Prototype",
        c"id1" + c"edu2", c"edu2_p", c"edu2prototype";
    Prophecy of Prophecy: "prophecy", c"-prophecy", c"Prophecy",
        c"gamedata", c"phcy", c"prophecy";
    BloodOmnicide of BloodOmnicide: "omnicide", c"-omnicide", c"Blood Omnicide" as c"Blood_Omnicide",
        c"kain", c"omnicide", c"omnicide";
    SteelStorm of SteelStorm: "steelstorm", c"-steelstorm", c"Steel-Storm",
        c"gamedata", c"ss", c"steelstorm";
    SteelStorm2 of SteelStorm2: "steelstorm2", c"-steelstorm2", c"Steel Storm 2" as c"Steel_Storm_2",
        c"gamedata", c"ss2", c"steelstorm2";
    SteelStormAmmo of SteelStormAmmo: "steelstorm-ammo", c"-steelstormammo", c"Steel Storm A.M.M.O." as c"Steel_Storm_A.M.M.O.",
        c"gamedata", c"ssammo", c"steelstorm-ammo";
    SteelStormRevenants of SteelStormRevenants: "steelstorm-revenants", c"-steelstormrev", c"Steel Storm: Revenants" as c"Steel_Storm_Revenants",
        c"base", c"ssrev", c"steelstorm-revenants";
    TomesOfMephistopheles of TomesOfMephistopheles: "tomesofmephistopheles", c"-tomesofmephistopheles", c"Tomes of Mephistopheles" as c"Tomes_of_Mephistopheles",
        c"gamedata", c"tom", c"tomesofmephistopheles";
    StrapBomb of StrapBomb: "strapbomb", c"-strapbomb", c"Strap-on-bomb Car" as c"Strap-on-bomb_Car",
        c"id1", c"strap", c"strapbomb";
    MoonHelm of MoonHelm: "moonhelm", c"-moonhelm", c"MoonHelm",
        c"data", c"mh", c"moonhelm";
    VoreTournament of VoreTournament: "voretournament", c"-voretournament", c"Vore Tournament" as c"Vore_Tournament",
        c"data", c"voretournament", c"voretournament";
    Doombringer of Doombringer: "doombringer", c"-doombringer", c"DOOMBRINGER",
        c"dbdata", c"doombringer", c"doombringer";
    BattleMetal of Normal: "battlemetal", c"-battlemetal", c"battlemetal",
        c"metaldata", c"battlemetal", c"battlemetal";
    Quake15 of Normal: "quake15", c"-quake15", c"Quake 1.5" as c"Quake_1.5",
        c"id1" + c"quake15", c"quake15", c"darkplaces";
    Ad of Normal: "ad", c"-ad", c"Arcane Dimensions" as c"Arcane_Dimensions",
        c"id1" + c"ad", c"ad", c"darkplaces";
    Ctsj2 of Normal: "ctsj2", c"-ctsj2", c"Coppertone Summer Jam 2" as c"Coppertone_Summer_Jam_2",
        c"id1" + c"ctsj2", c"ctsj2", c"darkplaces";
};

/// Finds the game that a program is for: the last one whose keyword is in the name of the
/// file, without the extension. Only looks at the first `limit` bytes of that name.
pub fn from_program(path: &[u8], limit: usize) -> &'static Game {
    let is_separator = |byte: &u8| matches!(byte, b'/' | b'\\' | b':');
    let name = path.rsplit(is_separator).next().unwrap_or_default();
    let name = &name[..name.len().min(limit)];
    let end = name.iter().rposition(|&byte| byte == b'.');
    from_keyword(&name[..end.unwrap_or(name.len())])
}

/// Finds the last game whose keyword is in a text.
pub fn from_keyword(text: &[u8]) -> &'static Game {
    let [other, games @ ..] = &GAMES;
    let fits = |game: &&Game| {
        let keyword = game.program.as_bytes();
        let mut parts = text.windows(keyword.len());
        parts.any(|part| part.eq_ignore_ascii_case(keyword))
    };
    games.iter().rev().find(fits).unwrap_or(other)
}

/// Finds the game that belongs to some directories. Only considers those of a group.
///
/// The last directory that belongs to a game decides, and then the first such game. If
/// there is none, it is the one with the mode `default`, but only if that has a directory
/// for a mod. Otherwise it is the first of the group that doesn't have one. `None` if the
/// group has no such game, whatever the directories are.
pub fn from_directories<'a>(
    group: Mode,
    default: Option<Mode>,
    directories: impl DoubleEndedIterator<Item = &'a [u8]>,
) -> Option<&'static Game> {
    let games = || GAMES.iter().filter(move |game| game.group == group);
    let base = games().find(|game| game.mod_directory.is_none())?;
    let belongs = |directory: &[u8], game: &Game| {
        let own = game.mod_directory.unwrap_or(game.directory);
        own.to_bytes().eq_ignore_ascii_case(directory)
    };
    let default =
        || games().find(|game| game.mod_directory.is_some() && Some(game.mode) == default);
    directories
        .rev()
        .find_map(|directory| games().find(|game| belongs(directory, game)))
        .or_else(default)
        .or(Some(base))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn directories(group: Mode, default: Option<Mode>, names: &[&str]) -> Option<Mode> {
        let names = names.iter().map(|name| name.as_bytes());
        from_directories(group, default, names).map(|game| game.mode)
    }

    #[test]
    fn programs_are_recognized_by_the_last_part_of_their_path() {
        let mode = |path: &str| from_program(path.as_bytes(), 100).mode;
        assert_eq!(mode("darkplaces-sdl"), Mode::Normal);
        assert_eq!(mode("/games/quoth/darkplaces"), Mode::Normal);
        assert_eq!(mode("C:\\Games\\Xonotic-SDL.exe"), Mode::Xonotic);
        assert_eq!(mode("darkplaces.rogue"), Mode::Normal);
        assert_eq!(mode("rogue.1.exe"), Mode::Rogue);
        assert_eq!(mode(""), Mode::Normal);
        assert_eq!(from_program(b"xonotic", 6).mode, Mode::Normal);
    }

    #[test]
    fn the_last_keyword_counts() {
        assert_eq!(from_keyword(b"rogue-hipnotic").mode, Mode::Rogue);
        assert_eq!(from_keyword(b"steelstorm").mode, Mode::SteelStorm);
        assert_eq!(from_keyword(b"steelstorm2").mode, Mode::SteelStorm2);
    }

    #[test]
    fn the_last_directory_counts() {
        let quake = |names: &[&str]| directories(Mode::Normal, None, names);
        assert_eq!(quake(&[]), Some(Mode::Normal));
        assert_eq!(quake(&["rogue", "HIPNOTIC", "mymod"]), Some(Mode::Hipnotic));
        // OpenQuartz has the same directory, but comes later.
        assert_eq!(quake(&["rogue", "id1"]), Some(Mode::Normal));
        // Belongs to a game of another group.
        assert_eq!(quake(&["data"]), Some(Mode::Normal));
        assert_eq!(
            directories(Mode::Xonotic, None, &["rogue"]),
            Some(Mode::Xonotic)
        );
    }

    #[test]
    fn mods_stay_selected_without_directories() {
        let start = |mode, names: &[&str]| directories(Mode::Normal, Some(mode), names);
        assert_eq!(start(Mode::Rogue, &[]), Some(Mode::Rogue));
        assert_eq!(start(Mode::Rogue, &["mymod"]), Some(Mode::Rogue));
        assert_eq!(start(Mode::Rogue, &["id1"]), Some(Mode::Normal));
        assert_eq!(start(Mode::OpenQuartz, &[]), Some(Mode::Normal));
    }

    #[test]
    fn some_groups_have_no_base() {
        let mode = Mode::DeluxeQuake;
        assert_eq!(directories(mode, Some(mode), &["extradq"]), None);
    }
}
