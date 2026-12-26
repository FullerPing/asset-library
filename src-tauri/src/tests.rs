use crate::{db, gemini, media, pieces, scan};
use rusqlite::Connection;
use std::{fs, path::Path};

fn new_db() -> Connection {
    let c = Connection::open_in_memory().unwrap();
    db::init(&c).unwrap();
    c
}
fn rescan(c: &mut Connection, id: i64, dir: &Path) {
    let found = scan::walk(dir).unwrap();
    scan::sync(c, id, &found).unwrap();
}
fn names(c: &Connection, q: db::Query) -> Vec<String> {
    db::query(c, &db::Query { limit: 100, ..q }).unwrap().items.into_iter().map(|a| a.name).collect()
}
fn text(t: &str) -> db::Query {
    db::Query { text: t.into(), ..Default::default() }
}

#[test]
fn finds_files_and_keeps_tags_when_they_move() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    fs::create_dir_all(d.join("props")).unwrap();
    fs::create_dir_all(d.join("node_modules")).unwrap();
    for f in ["props/old_lamp.FBX", "100%_metal.png", "notes.txt", "node_modules/skip.png"] {
        fs::write(d.join(f), f).unwrap();
    }
    let mut c = new_db();
    let id = scan::add_root(&mut c, d, false).unwrap();
    rescan(&mut c, id, d);
    assert_eq!(names(&c, text("")), ["100%_metal", "old_lamp"]);
    assert_eq!(names(&c, text("lamp props")), ["old_lamp"]);
    assert_eq!(names(&c, text("0%_m")), ["100%_metal"]);
    assert!(names(&c, text("lamp%props")).is_empty());

    let lamp = db::query(&c, &db::Query { limit: 1, ..text("lamp") }).unwrap().items[0].id;
    db::set_tags(&mut c, lamp, &["Medieval".into(), " medieval ".into(), "".into()]).unwrap();
    fs::rename(d.join("props/old_lamp.FBX"), d.join("old_lamp.FBX")).unwrap();
    rescan(&mut c, id, d);
    let a = db::asset(&c, lamp).unwrap();
    assert_eq!(a.tags, ["Medieval"]);
    assert!(!a.path.contains("props"));
    assert_eq!(names(&c, text("medieval")), ["old_lamp"]);

    fs::remove_file(d.join("old_lamp.FBX")).unwrap();
    rescan(&mut c, id, d);
    assert!(names(&c, text("lamp")).is_empty());
}

#[test]
fn sorts_with_unknown_values_last_and_filters_ranges() {
    let mut c = new_db();
    let id = scan::add_root(&mut c, Path::new("C:\\lib"), false).unwrap();
    for (n, t) in [("a", Some(500)), ("b", None), ("c", Some(20000))] {
        c.execute(
            "INSERT INTO assets (root_id, path, name, ext, kind, size, mtime, triangles) VALUES (?, ?, ?, 'glb', 'model', 1, 1, ?)",
            rusqlite::params![id, format!("C:\\lib\\{n}.glb"), n, t],
        )
        .unwrap();
    }
    assert_eq!(names(&c, db::Query { sort: "triangles".into(), desc: true, ..Default::default() }), ["c", "a", "b"]);
    assert_eq!(names(&c, db::Query { sort: "triangles".into(), ..Default::default() }), ["a", "c", "b"]);
    assert_eq!(names(&c, db::Query { kind: Some("model".into()), min: Some(1000.0), ..Default::default() }), ["c"]);
}

#[test]
fn parent_folder_takes_over_child_and_child_is_refused() {
    let mut c = new_db();
    scan::add_root(&mut c, Path::new("C:\\art\\props"), false).unwrap();
    scan::add_root(&mut c, Path::new("C:\\art"), false).unwrap();
    assert!(scan::add_root(&mut c, Path::new("c:\\ART\\props"), false).is_err());
    scan::add_root(&mut c, Path::new("C:\\art2"), false).unwrap();
    let n: i64 = c.query_row("SELECT count(*) FROM roots", [], |r| r.get(0)).unwrap();
    assert_eq!(n, 2);
}

#[test]
fn managed_copy_never_overwrites() {
    let dir = tempfile::tempdir().unwrap();
    let (src, lib) = (dir.path().join("src"), dir.path().join("lib"));
    fs::create_dir_all(src.join("tex")).unwrap();
    fs::write(src.join("a.png"), "one").unwrap();
    fs::write(src.join("tex/b.mtl"), "two").unwrap();
    scan::copy_in(&src.join("a.png"), &lib).unwrap();
    scan::copy_in(&src.join("a.png"), &lib).unwrap();
    scan::copy_in(&src, &lib).unwrap();
    assert!(lib.join("a.png").exists() && lib.join("a (2).png").exists() && lib.join("src/tex/b.mtl").exists());
    assert!(scan::copy_in(dir.path(), &lib).is_err());
    assert!(scan::copy_in(&lib.join("a.png"), &lib).is_err());
    assert!(src.join("a.png").exists());
}

#[test]
fn reads_images_and_audio() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    fs::create_dir_all(d.join("cache")).unwrap();
    let mut img = image::RgbaImage::from_pixel(640, 320, image::Rgba([200, 90, 30, 255]));
    img.put_pixel(0, 0, image::Rgba([0, 0, 0, 0]));
    img.save(d.join("t.tga")).unwrap();
    let i = media::image(&d.join("t.tga"), "tga", d, 7).unwrap();
    assert_eq!((i.width, i.height, i.alpha), (640, 320, true));
    assert!(media::thumb_path(d, 7).exists() && media::icon_path(d, 7).exists() && media::large_path(d, 7).exists());

    // One second of 8 kHz mono: silence, then full volume.
    let mut wav = b"RIFF".to_vec();
    wav.extend((36u32 + 16000).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    for v in [1u16, 1] {
        wav.extend(v.to_le_bytes());
    }
    wav.extend(8000u32.to_le_bytes());
    wav.extend(16000u32.to_le_bytes());
    for v in [2u16, 16] {
        wav.extend(v.to_le_bytes());
    }
    wav.extend(b"data");
    wav.extend(16000u32.to_le_bytes());
    for n in 0..8000 {
        wav.extend((if n < 4000 { 0i16 } else { 30000 }).to_le_bytes());
    }
    fs::write(d.join("s.wav"), wav).unwrap();
    let a = media::audio(&d.join("s.wav"), "wav").unwrap();
    assert!((a.duration - 1.0).abs() < 0.01);
    assert_eq!((a.sample_rate, a.channels, a.peaks.len()), (8000, 1, 120));
    assert!(a.peaks[5] < 0.01 && a.peaks[115] > 0.9);
}

#[test]
fn reads_map_names() {
    let m = |s: &str| scan::map_of(s).map(|(b, k)| format!("{b}:{k}"));
    assert_eq!(m("HB_Steel_color").as_deref(), Some("HB_Steel:color"));
    assert_eq!(m("Bricks001_2K_NormalDX").as_deref(), Some("Bricks001:normaldx"));
    assert_eq!(m("old_brick_nor_gl_4k").as_deref(), Some("old_brick:normal"));
    assert_eq!(m("crate_Base_Color").as_deref(), Some("crate:color"));
    assert_eq!(m("kestrel_9_color").as_deref(), Some("kestrel_9:color"));
    assert_eq!(m("normal"), None);
    assert_eq!(m("rare_metal_logo"), None);
}

#[test]
fn joins_maps_and_keeps_pieces_with_their_file() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    fs::create_dir_all(d.join("cache")).unwrap();
    fs::create_dir_all(d.join("art/tex")).unwrap();
    for f in ["tex/safe_color.png", "tex/safe_normal.png", "tex/lone_color.png", "props.fbx"] {
        fs::write(d.join("art").join(f), f).unwrap();
    }
    let mut c = new_db();
    let art = d.join("art");
    let root = scan::add_root(&mut c, &art, false).unwrap();
    rescan(&mut c, root, &art);
    assert_eq!(names(&c, text("")), ["lone_color", "props", "safe"]);
    let one = |c: &Connection, t: &str| db::query(c, &db::Query { limit: 1, ..text(t) }).unwrap().items.remove(0);
    let safe = one(&c, "safe");
    assert_eq!((safe.kind.as_str(), pieces::maps(&c, safe.id, None).unwrap().len()), ("material", 2));

    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
    let stats = || serde_json::json!({"triangles":1,"vertices":3,"dims":[1,1,1],"unit":"m","materials":1,"textures":0,"maxTexture":0,"rigged":false,"animated":false});
    let split = |state: &str, list: &[(&str, &[&str])]| -> pieces::Split {
        let p: Vec<_> = list.iter().map(|(n, k)| serde_json::json!({"name":n,"keys":k,"tags":["steel"],"png":png,"stats":stats()})).collect();
        serde_json::from_value(serde_json::json!({"state":state,"units":"[]","plan":"[]","pieces":p})).unwrap()
    };
    let props = one(&c, "props");
    let st: pieces::Stats = serde_json::from_value(stats()).unwrap();
    pieces::finish(&mut c, d, props.id, props.mtime, png, &st, Some(split("auto", &[("safe", &["a"]), ("crate", &["b"])]))).unwrap();
    assert_eq!(names(&c, text("props")), ["crate", "safe"]);
    let piece = one(&c, "props safe");
    assert_eq!(piece.tags, ["steel"]);
    assert_eq!(pieces::maps(&c, piece.id, None).unwrap().len(), 2);
    db::set_tags(&mut c, piece.id, &["mine".into()]).unwrap();

    // Moving the file and renaming pieces, even swapping names, keeps each piece's own tags.
    fs::rename(art.join("props.fbx"), art.join("tex/props.fbx")).unwrap();
    rescan(&mut c, root, &art);
    let moved = db::asset(&c, piece.id).unwrap();
    assert!(moved.source.unwrap().ends_with("tex\\props.fbx") && moved.path.ends_with("props.fbx#safe"));
    pieces::arrange(&mut c, props.id, Some("[]".into())).unwrap();
    pieces::finish(&mut c, d, props.id, props.mtime, png, &st, Some(split("auto", &[]))).unwrap();
    assert_eq!(names(&c, text("props")).len(), 2, "a late automatic result must not undo the user's choice");
    pieces::finish(&mut c, d, props.id, props.mtime, png, &st, Some(split("user", &[("crate", &["a"]), ("safe", &["b"])]))).unwrap();
    let kept = db::asset(&c, piece.id).unwrap();
    assert_eq!((kept.name.as_str(), kept.tags), ("crate", vec!["mine".to_string()]));

    pieces::arrange(&mut c, props.id, None).unwrap();
    assert_eq!(names(&c, text("props")), ["props"]);
}

#[test]
fn hides_preview_renders_but_not_artwork() {
    let is = |p: &str| scan::is_preview(Path::new("Z:\\preview\\assets"), &Path::new("Z:\\preview\\assets").join(p));
    for p in ["kit\\preview_crate_b.jpg", "Nature_preview.png", "models\\previews\\mole.png", "review_gun_top.png", "contact-sheet.png", "renders\\a.png", "item_icons_sheet.png", "sheet_1.png", "ref_sheet_icon_v2.png", "models\\sheets\\props.jpg", "gun_3d_sheets\\a.png"] {
        assert!(is(p), "{p}");
    }
    for p in ["thumbnails\\thumb_03.png", "crate_color.png", "sheet_metal.png", "sprite_sheet.png", "ui\\store\\Boost.png"] {
        assert!(!is(p), "{p}");
    }
    let dir = tempfile::tempdir().unwrap();
    for f in ["preview_a.png", "b.png"] {
        fs::write(dir.path().join(f), f).unwrap();
    }
    let mut c = new_db();
    let id = scan::add_root(&mut c, dir.path(), false).unwrap();
    rescan(&mut c, id, dir.path());
    assert_eq!(names(&c, text("")), ["b"]);
    assert_eq!(names(&c, db::Query { previews: true, ..Default::default() }), ["preview_a"]);
    // The user's own choice survives a rescan.
    c.execute("UPDATE assets SET preview_user = 0 WHERE name = 'preview_a'", []).unwrap();
    rescan(&mut c, id, dir.path());
    assert_eq!(names(&c, text("")), ["b", "preview_a"]);
}

#[test]
fn tries_unopened_files_again_but_not_broken_ones() {
    let mut c = new_db();
    let root = scan::add_root(&mut c, Path::new("C:\\lib"), false).unwrap();
    for (n, e) in [("locked", "The file couldn't be opened"), ("broken", "This file is damaged")] {
        c.execute(
            "INSERT INTO assets (root_id, path, name, ext, kind, size, mtime, status, error) VALUES (?1, ?2, ?2, 'glb', 'model', 1, 1, 'error', ?3)",
            rusqlite::params![root, n, e],
        )
        .unwrap();
    }
    scan::reopen(&c).unwrap();
    let status = |n: &str| c.query_row("SELECT status FROM assets WHERE name = ?", [n], |r| r.get::<_, String>(0)).unwrap();
    assert_eq!((status("locked").as_str(), status("broken").as_str()), ("pending", "error"));
}

#[test]
fn hides_model_textures_frames_and_test_renders() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let mut files: Vec<String> = [
        "models/fox.fbx", "models/fox.fbm/fox_skin.png", "models/textures/fox.png", "models/textures/fox_color.png", "models/textures/brick.png",
        "tools/new_axe_steel_3d.glb", "tools/maps/axe_steel_color.png", "tools/maps/axe_steel_normal.png",
        "materials/axe_steel_color.png", "materials/axe_steel_normal.png", "gun_meshes/finishes/heat.png", "icons/fox.png", "fx/frost.png", "out/render.png", "out/cutout.png", "out/icons/bell.png",
    ]
    .map(String::from)
    .to_vec();
    for i in 0..8 {
        files.push(format!("fx/parts/frost_{i:02}.png"));
        files.push(format!("frames/bolt_{i:02}.png"));
        files.push(format!("badges/badge_{i:02}.png"));
    }
    for f in &files {
        let p = d.join(f);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, f).unwrap();
    }
    let mut c = new_db();
    let id = scan::add_root(&mut c, d, false).unwrap();
    rescan(&mut c, id, d);
    c.execute("UPDATE assets SET alpha = (name = 'cutout') WHERE kind = 'image'", []).unwrap();
    rescan(&mut c, id, d);
    let mut left = names(&c, db::Query { kind: Some("image".into()), ..Default::default() });
    left.retain(|n| !n.starts_with("badge_"));
    left.sort();
    assert_eq!(left, ["bell", "brick", "cutout", "fox", "frost"]);
    let materials = db::query(&c, &db::Query { kind: Some("material".into()), limit: 9, ..Default::default() }).unwrap().items;
    assert_eq!(materials.len(), 1, "maps made for a model are not a material");
    assert!(materials[0].path.contains("materials"));
    assert_eq!(names(&c, text("badge_")).len(), 8, "a numbered set of artwork is not an animation");
}

#[test]
fn gemini_answers_fill_gaps_but_never_replace_a_chosen_style() {
    let mut c = new_db();
    let root = scan::add_root(&mut c, Path::new("C:\\lib"), false).unwrap();
    for n in ["sure", "unsure", "mine"] {
        c.execute(
            "INSERT INTO assets (root_id, path, name, ext, kind, size, mtime, status, thumb, style) VALUES (?, ?, ?, 'glb', 'model', 1, 1, 'ready', 1, ?)",
            rusqlite::params![root, format!("C:\\lib\\{n}.glb"), n, (n == "mine").then_some("Clay")],
        )
        .unwrap();
    }
    let reply = |conf: f64| {
        serde_json::json!({ "answers": {
            "style": { "type": "choice", "choice": "Low-poly", "confidence": conf },
            "boat": { "type": "noul", "noul": 0.97 }, "tree": { "type": "noul", "noul": 0.4 } } })
    };
    assert_eq!(gemini::left(&c).unwrap(), 3);
    for conf in [0.9, 0.4, 0.9] {
        let (id, ..) = gemini::next(&c).unwrap().unwrap();
        gemini::apply(&mut c, id, &reply(conf)).unwrap();
    }
    assert!(gemini::next(&c).unwrap().is_none());
    let get = |n: &str| db::query(&c, &db::Query { limit: 1, ..text(&format!("\\{n}.")) }).unwrap().items.remove(0);
    assert_eq!((get("sure").style.as_deref(), get("sure").style_hint), (Some("Low-poly"), None));
    assert_eq!((get("unsure").style, get("unsure").style_hint.as_deref()), (None, Some("Low-poly")));
    assert_eq!((get("mine").style.as_deref(), get("mine").tags), (Some("Clay"), vec!["boat".to_string()]));
    assert_eq!(names(&c, db::Query { review: true, ..Default::default() }), ["unsure"]);
    // A skipped project is never sent.
    c.execute_batch("UPDATE assets SET ai = 0; UPDATE roots SET ai_skip = 1;").unwrap();
    assert!(gemini::next(&c).unwrap().is_none());
    assert_eq!(gemini::used_today(&c, 1).unwrap(), 1);
    assert_eq!(gemini::used_today(&c, 1).unwrap(), 2);
}

#[test]
fn tile_colour_follows_the_picture() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("t.png");
    image::RgbaImage::from_fn(20, 20, |x, _| if x < 10 { image::Rgba([20, 60, 230, 255]) } else { image::Rgba([255, 0, 0, 0]) }).save(&p).unwrap();
    let (hue, sat) = media::tint(&p).unwrap();
    assert!((225.0..235.0).contains(&hue) && sat > 0.9);
}

fn owner(c: &Connection, name: &str) -> i64 {
    c.query_row("SELECT root_id FROM assets WHERE name = ? AND missing = 0", [name], |r| r.get(0)).unwrap()
}

#[test]
fn a_move_keeps_tags_even_if_the_new_folder_is_scanned_first() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (dir.path().join("a"), dir.path().join("b"));
    fs::create_dir_all(&a).unwrap();
    fs::create_dir_all(&b).unwrap();
    fs::write(a.join("rock.png"), "rock").unwrap();
    let mut c = new_db();
    let from = scan::add_root(&mut c, &a, false).unwrap();
    let to = scan::add_root(&mut c, &b, false).unwrap();
    rescan(&mut c, from, &a);
    let id: i64 = c.query_row("SELECT id FROM assets", [], |r| r.get(0)).unwrap();
    db::set_tags(&mut c, id, &["keep".into()]).unwrap();
    fs::rename(a.join("rock.png"), b.join("rock.png")).unwrap();
    rescan(&mut c, to, &b);
    rescan(&mut c, from, &a);
    assert_eq!(db::asset(&c, id).unwrap().tags, ["keep"]);
    assert_eq!(owner(&c, "rock"), to);
}

#[test]
fn an_unchanged_folder_is_not_gone_through_again() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (dir.path().join("a"), dir.path().join("b"));
    fs::create_dir_all(&b).unwrap();
    fs::create_dir_all(&a).unwrap();
    for f in ["brick_color.png", "brick_normal.png", "wood_color.png", "wood_normal.png"] {
        fs::write(a.join(f), f).unwrap();
    }
    let mut c = new_db();
    let root = scan::add_root(&mut c, &a, false).unwrap();
    let other = scan::add_root(&mut c, &b, false).unwrap();
    rescan(&mut c, root, &a);
    let writes = |c: &Connection| -> i64 { c.query_row("SELECT total_changes()", [], |r| r.get(0)).unwrap() };
    let materials = |c: &Connection| names(c, db::Query { kind: Some("material".into()), ..Default::default() });
    assert_eq!(materials(&c), ["brick", "wood"]);
    let before = writes(&c);
    rescan(&mut c, root, &a);
    assert_eq!(writes(&c), before);

    // A preview worker noticed that the file was gone before the scan did.
    let id: i64 = c.query_row("SELECT id FROM assets WHERE name = 'brick_normal'", [], |r| r.get(0)).unwrap();
    fs::remove_file(a.join("brick_normal.png")).unwrap();
    scan::preview_failed(&c, id, &a.join("brick_normal.png"), "no").unwrap();
    rescan(&mut c, root, &a);
    assert_eq!(materials(&c), ["wood"]);

    // The folder a file moved to was scanned first.
    fs::rename(a.join("wood_normal.png"), b.join("wood_normal.png")).unwrap();
    rescan(&mut c, other, &b);
    rescan(&mut c, root, &a);
    assert!(materials(&c).is_empty());

    // Another version may sort files differently.
    c.execute("UPDATE roots SET synced = '0.0.1'", []).unwrap();
    let before = writes(&c);
    rescan(&mut c, root, &a);
    assert!(writes(&c) > before);
}

#[test]
fn a_library_from_an_older_version_is_gone_through_once() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("rock.png"), "rock").unwrap();
    let mut c = new_db();
    let root = scan::add_root(&mut c, dir.path(), false).unwrap();
    rescan(&mut c, root, dir.path());
    let id: i64 = c.query_row("SELECT id FROM assets", [], |r| r.get(0)).unwrap();
    db::set_tags(&mut c, id, &["keep".into()]).unwrap();
    c.execute_batch("DROP TRIGGER assets_unsynced; ALTER TABLE roots DROP COLUMN synced; PRAGMA user_version = 5;").unwrap();
    db::init(&c).unwrap();
    let synced = |c: &Connection| -> Option<String> { c.query_row("SELECT synced FROM roots", [], |r| r.get(0)).unwrap() };
    assert_eq!(synced(&c), None);
    rescan(&mut c, root, dir.path());
    assert!(synced(&c).is_some());
    assert_eq!(db::asset(&c, id).unwrap().tags, ["keep"]);
}

#[test]
fn managed_library_inside_an_added_folder_owns_its_files() {
    let dir = tempfile::tempdir().unwrap();
    let lib = dir.path().join("lib");
    fs::create_dir_all(&lib).unwrap();
    fs::write(lib.join("tree.png"), "tree").unwrap();
    let mut c = new_db();
    let outer = scan::add_root(&mut c, dir.path(), false).unwrap();
    rescan(&mut c, outer, dir.path());
    let managed = scan::add_root(&mut c, &lib, true).unwrap();
    rescan(&mut c, managed, &lib);
    rescan(&mut c, outer, dir.path());
    assert_eq!(owner(&c, "tree"), managed);
}

#[test]
fn a_parent_folder_keeps_the_gemini_exclusion() {
    let mut c = new_db();
    let child = scan::add_root(&mut c, Path::new("C:\\work\\secret"), false).unwrap();
    c.execute("UPDATE roots SET ai_skip = 1 WHERE id = ?", [child]).unwrap();
    let parent = scan::add_root(&mut c, Path::new("C:\\work"), false).unwrap();
    let skip: bool = c.query_row("SELECT ai_skip FROM roots WHERE id = ?", [parent], |r| r.get(0)).unwrap();
    assert!(skip);
}

#[test]
fn a_preview_of_an_absent_file_stays_queued() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("sky.png");
    fs::write(&file, "sky").unwrap();
    let mut c = new_db();
    let root = scan::add_root(&mut c, dir.path(), false).unwrap();
    rescan(&mut c, root, dir.path());
    let id: i64 = c.query_row("SELECT id FROM assets", [], |r| r.get(0)).unwrap();
    let state = |c: &Connection| -> (String, bool) { c.query_row("SELECT status, missing FROM assets", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap() };
    scan::preview_failed(&c, id, &dir.path().join("gone.png"), "no").unwrap();
    assert_eq!(state(&c), ("pending".into(), true));
    scan::preview_failed(&c, id, &file, "bad").unwrap();
    assert_eq!(state(&c).0, "error");
}

#[test]
fn search_ignores_the_case_of_accented_letters() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("Ärger.png"), "x").unwrap();
    let mut c = new_db();
    let id = scan::add_root(&mut c, dir.path(), false).unwrap();
    rescan(&mut c, id, dir.path());
    assert_eq!(names(&c, text("ärger")), ["Ärger"]);
    assert_eq!(names(&c, text("ÄRGER")), ["Ärger"]);
}

#[test]
fn a_folder_copy_follows_links_but_not_back_into_the_library() {
    let dir = tempfile::tempdir().unwrap();
    let (src, lib, shared) = (dir.path().join("src"), dir.path().join("lib"), dir.path().join("shared"));
    for d in [&src, &lib, &shared] {
        fs::create_dir_all(d).unwrap();
    }
    fs::write(shared.join("t.png"), "t").unwrap();
    let junction = |at: &Path, to: &Path| {
        assert!(std::process::Command::new("cmd").args(["/C", "mklink", "/J"]).arg(at).arg(to).output().unwrap().status.success());
    };
    junction(&src.join("textures"), &shared);
    junction(&src.join("back"), dir.path());
    junction(&src.join("self"), &src);
    scan::copy_in(&src, &lib).unwrap();
    assert!(lib.join("src/textures/t.png").is_file());
    assert!(!lib.join("src/back").exists());
}

#[test]
fn a_renamed_texture_folder_keeps_the_materials_tags() {
    let dir = tempfile::tempdir().unwrap();
    let old = dir.path().join("old");
    fs::create_dir_all(&old).unwrap();
    for f in ["brick_basecolor.png", "brick_normal.png"] {
        fs::write(old.join(f), f).unwrap();
    }
    let mut c = new_db();
    let root = scan::add_root(&mut c, dir.path(), false).unwrap();
    rescan(&mut c, root, dir.path());
    let id: i64 = c.query_row("SELECT id FROM assets WHERE kind = 'material'", [], |r| r.get(0)).unwrap();
    db::set_tags(&mut c, id, &["wall".into()]).unwrap();
    fs::rename(&old, dir.path().join("new")).unwrap();
    rescan(&mut c, root, dir.path());
    let now: i64 = c.query_row("SELECT id FROM assets WHERE kind = 'material' AND missing = 0", [], |r| r.get(0)).unwrap();
    assert_eq!(now, id);
    assert_eq!(db::asset(&c, id).unwrap().tags, ["wall"]);
}

#[test]
fn dragging_a_model_takes_the_files_it_refers_to() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    fs::create_dir_all(d.join("tex")).unwrap();
    for f in ["a b.bin", "tex/c.png", "m.mtl", "wood grain.png"] {
        fs::write(d.join(f), "x").unwrap();
    }
    fs::write(d.join("m.gltf"), r#"{"buffers":[{"uri":"a%20b.bin"},{"uri":"../out.bin"}],"images":[{"uri":"tex/c.png"},{"uri":"data:x"}]}"#).unwrap();
    assert_eq!(crate::companions::with_model(&d.join("m.gltf")), [d.join("m.gltf"), d.join("a b.bin"), d.join("tex")]);
    fs::write(d.join("m.obj"), "mtllib m.mtl\nv 0 0 0\n").unwrap();
    fs::write(d.join("m.mtl"), "newmtl a\nmap_Kd wood grain.png\nbump -bm 1 tex/c.png\n").unwrap();
    assert_eq!(crate::companions::with_model(&d.join("m.obj")), [d.join("m.obj"), d.join("wood grain.png"), d.join("tex"), d.join("m.mtl")]);
}

#[test]
fn a_project_can_be_renamed_and_named_back() {
    let mut c = new_db();
    let id = scan::add_root(&mut c, Path::new("C:\\work\\assets"), false).unwrap();
    let label = |c: &Connection| -> Option<String> { c.query_row("SELECT label FROM roots", [], |r| r.get(0)).unwrap() };
    db::rename_root(&c, id, "  Dungeon game ").unwrap();
    assert_eq!(label(&c).as_deref(), Some("Dungeon game"));
    db::rename_root(&c, id, " ").unwrap();
    assert_eq!(label(&c), None);
}
