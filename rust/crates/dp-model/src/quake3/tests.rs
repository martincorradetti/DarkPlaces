use super::*;

/// A file without anything in its lumps, except those given here.
fn file(version: i32, lumps: &[(Lump, &[i32])]) -> Vec<u8> {
    let mut file = b"IBSP".to_vec();
    file.extend(version.to_le_bytes());
    let mut data = Vec::new();
    for i in 0..18 {
        let here = lumps.iter().filter(|(lump, _)| *lump as usize == i);
        let numbers: Vec<u8> = here
            .flat_map(|(_, x)| *x)
            .flat_map(|x| x.to_le_bytes())
            .collect();
        file.extend((8 + 18 * 8 + data.len() as i32).to_le_bytes());
        file.extend((numbers.len() as i32).to_le_bytes());
        data.extend(numbers);
    }
    file.extend(data);
    file
}

fn text(problem: Problem) -> String {
    format!("{}<name>{}", problem.before, problem.after)
}

#[test]
fn checks_the_header() {
    let short = MapFile::open(&[0; 100]).err().map(text).unwrap();
    assert_eq!(short, "Mod_Q3BSP_Load: <name> is smaller than its header");
    let old = MapFile::open(&file(38, &[])).err().map(text).unwrap();
    assert!(
        old.ends_with("wrong version number (38, should be 46)"),
        "{old}"
    );
    let mut outside = file(46, &[]);
    outside[8..12].copy_from_slice(&1000_i32.to_le_bytes());
    assert!(MapFile::open(&outside).is_err());
    outside[8..12].copy_from_slice(&(-1_i32).to_le_bytes());
    assert!(MapFile::open(&outside).is_err());
}

#[test]
fn sides_have_another_number_in_one_version() {
    let counts = Counts {
        planes: 10,
        textures: 10,
        ..Counts::default()
    };
    let data = [1, 2, 3, 4, 5, 6];
    let sides = |version| {
        let file = file(version, &[(Lump::BrushSides, &data)]);
        let sides = MapFile::open(&file).unwrap().sides(&counts).unwrap();
        sides
            .iter()
            .map(|side| [side.plane, side.texture])
            .collect::<Vec<_>>()
    };
    assert_eq!(sides(46), [[1, 2], [3, 4], [5, 6]]);
    assert_eq!(sides(48), [[1, 2], [4, 5]]);
    let few = Counts {
        planes: 5,
        ..counts
    };
    let data = file(46, &[(Lump::BrushSides, &data)]);
    let problem = MapFile::open(&data).unwrap().sides(&few).err().map(text);
    assert!(problem.unwrap().contains("invalid planeindex 5 (5 planes)"));
}

#[test]
fn reads_the_settings_of_the_world() {
    let read = |text: &str| {
        let mut words = text.split_whitespace().map(|word| word.as_bytes().to_vec());
        WorldSettings::read(move || words.next())
    };
    let settings = read("{ classname worldspawn _GridSize 32 deluxeMaps 2 } { gridsize 9 }");
    assert_eq!(settings.grid_size, [b"32"]);
    assert_eq!(settings.deluxe, Some(false));
    assert_eq!(read("gridsize 9"), WorldSettings::default());
    assert_eq!(read("{ gridsize"), WorldSettings::default());
    assert_eq!(read("{ _"), WorldSettings::default());
}

#[test]
fn lightmaps_share_textures() {
    // 20 with 128 pixels fit in one with 1024 by 512.
    let plan = Lightmaps::new(20, 128, false, 4, 4096);
    assert_eq!(plan.texture_size, [1024, 512]);
    assert_eq!(plan.textures(), 1);
    assert_eq!(plan.tile(9).corner, [128, 128]);
    assert!(plan.tile(19).is_last && !plan.tile(18).is_last);
    // With directions, there are half as many places.
    let plan = Lightmaps::new(20, 128, true, 1, 4096);
    assert_eq!((plan.texture_size, plan.textures()), ([256, 256], 3));
    let tile = plan.tile(11);
    assert_eq!((tile.texture, tile.is_direction), (1, true));
    assert_eq!(tile.corner, [128, 0]);

    let scale = Scale::new(5, [4, 2]);
    assert_eq!(scale.apply([0.0, 1.0]), [0.25, 1.0]);
}

#[test]
fn copies_a_lightmap() {
    let plan = Lightmaps::new(3, 2, false, 0, 4);
    assert_eq!(plan.texture_size, [4, 4]);
    let mut texture = [[0; 4]; 16];
    let pixels: Vec<u8> = (1..=12).collect();
    plan.copy::<3>(&plan.tile(1), &pixels, [2, 1, 0], &mut texture);
    assert_eq!(texture[2..4], [[3, 2, 1, 255], [6, 5, 4, 255]]);
    assert_eq!(texture[6..8], [[9, 8, 7, 255], [12, 11, 10, 255]]);
    assert_eq!(texture.iter().filter(|x| **x != [0; 4]).count(), 4);
}

#[test]
fn finds_lightmaps_with_directions() {
    let detect = |count, used: &[i32], is_black| {
        Lightmaps::detect_deluxe(count, used.iter().copied(), || is_black)
    };
    assert!(detect(4, &[0, 2, -1], false));
    assert!(!detect(4, &[0, 1, 2], false));
    assert!(!detect(3, &[0, 2], false));
    assert!(detect(2, &[0], false));
    assert!(!detect(2, &[0], true));
}

#[test]
fn the_grid_covers_the_map() {
    let grid = LightGrid::new(
        [64.0, 64.0, 128.0],
        [[-100.0, 0.0, 1.0], [100.0, 64.0, 300.0]],
    );
    assert_eq!(grid.corners, [[-1, 0, 1], [1, 1, 2]]);
    assert_eq!((grid.size, grid.count()), ([3, 2, 2], Some(12)));
    let inside_out = LightGrid::new([64.0; 3], [[300.0; 3], [0.0; 3]]);
    assert_eq!(inside_out.count(), None);
}
