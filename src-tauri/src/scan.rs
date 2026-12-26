//! Finding files on disk and copying them into the managed library.
use crate::db::{err, Res};
use rusqlite::{params, Connection, OptionalExtension, Params, Row};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};
use walkdir::{DirEntry, WalkDir};

pub fn kind_of(ext: &str) -> Option<&'static str> {
    Some(match ext {
        "glb" | "gltf" | "fbx" | "obj" | "blend" => "model",
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "tga" | "tif" | "tiff" | "hdr" | "exr" => "image",
        "wav" | "mp3" | "ogg" | "flac" | "m4a" | "aac" | "aif" | "aiff" => "audio",
        _ => return None,
    })
}

fn wanted(e: &DirEntry) -> bool {
    let name = e.file_name().to_string_lossy();
    e.depth() == 0
        || !(name.starts_with('.')
            || (e.file_type().is_dir()
                && ["node_modules", "$RECYCLE.BIN", "System Volume Information", "__pycache__"].contains(&name.as_ref())))
}

pub struct Found {
    path: String,
    name: String,
    ext: String,
    kind: &'static str,
    size: i64,
    mtime: i64,
}

/// Lists supported files. None means the folder can't be reached (for example an unplugged drive).
pub fn walk(root: &Path) -> Option<Vec<Found>> {
    fs::read_dir(root).ok()?;
    let files = WalkDir::new(root).into_iter().filter_entry(wanted).filter_map(Result::ok).filter(|e| e.file_type().is_file());
    Some(
        files
            .filter_map(|e| {
                let ext = e.path().extension()?.to_str()?.to_lowercase();
                let kind = kind_of(&ext)?;
                let meta = e.metadata().ok()?;
                let mtime = meta.modified().ok()?.duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
                Some(Found {
                    path: e.path().to_str()?.to_string(),
                    name: e.path().file_stem()?.to_str()?.to_string(),
                    ext,
                    kind,
                    size: meta.len() as i64,
                    mtime,
                })
            })
            .collect(),
    )
}

/// Queues files again that couldn't be opened last time. The message is the one from model.ts.
pub fn reopen(db: &Connection) -> Res<()> {
    db.execute(
        "UPDATE assets SET status = 'pending', error = NULL, attempts = 0 WHERE status = 'error' AND error = 'The file couldn''t be opened'",
        [],
    )
    .map(|_| ())
    .map_err(err)
}

/// The entry a new file was moved from: same name, size and date, and no longer where it was. A folder
/// that hasn't been rescanned yet still lists it, so the disk is checked too, unless its drive is away.
fn moved_from(db: &Connection, f: &Found) -> Res<Option<i64>> {
    let mut st = db
        .prepare_cached(
            "SELECT a.id, a.missing, a.path, r.path FROM assets a INDEXED BY assets_moved JOIN roots r ON r.id = a.root_id
             WHERE a.name = ? AND a.ext = ? AND a.size = ? AND a.mtime = ? AND a.parent_id IS NULL AND a.kind <> 'material'",
        )
        .map_err(err)?;
    let mut rows = st.query(params![f.name, f.ext, f.size, f.mtime]).map_err(err)?;
    while let Some(r) = rows.next().map_err(err)? {
        let missing: bool = r.get(1).map_err(err)?;
        let (path, root): (String, String) = (r.get(2).map_err(err)?, r.get(3).map_err(err)?);
        if missing || (Path::new(&root).is_dir() && !Path::new(&path).exists()) {
            return r.get(0).map(Some).map_err(err);
        }
    }
    Ok(None)
}

/// Records a preview that couldn't be made. A file that isn't there, say on an unplugged drive, is hidden
/// and stays queued for when it returns.
pub fn preview_failed(db: &Connection, id: i64, path: &Path, message: &str) -> Res<()> {
    if path.exists() {
        db.execute("UPDATE assets SET status = 'error', error = ? WHERE id = ?", params![message, id])
    } else {
        db.execute("UPDATE assets SET missing = 1, attempts = 0 WHERE id = ?", [id])
    }
    .map(|_| ())
    .map_err(err)
}

/// Runs a statement that is used for many files, so it is only prepared once.
fn run(db: &Connection, sql: &str, params: impl Params) -> Res<usize> {
    db.prepare_cached(sql).and_then(|mut st| st.execute(params)).map_err(err)
}

/// Marks a folder as fully matched up. What counts as a material or a preview can differ between versions,
/// so each version goes through every folder once.
const SYNCED: &str = env!("CARGO_PKG_VERSION");

/// What the index holds about a file.
struct Known {
    id: i64,
    root: i64,
    size: i64,
    mtime: i64,
    missing: bool,
}
impl Known {
    fn read(r: &Row) -> rusqlite::Result<Known> {
        Ok(Known { id: r.get(0)?, root: r.get(1)?, size: r.get(2)?, mtime: r.get(3)?, missing: r.get(4)? })
    }
}

/// Brings the index in line with what is on disk. Vanished files are hidden, not deleted, so their
/// tags survive if they return or turn up in another folder. When the index already matches the disk,
/// that is all there is to it.
pub fn sync(db: &mut Connection, root_id: i64, found: &[Found]) -> Res<()> {
    let tx = db.transaction().map_err(err)?;
    let (managed, synced): (bool, Option<String>) =
        tx.query_row("SELECT managed, synced FROM roots WHERE id = ?", [root_id], |r| Ok((r.get(0)?, r.get(1)?))).map_err(err)?;
    let mut changed = synced.as_deref() != Some(SYNCED);
    // Keyed the way SQLite compares paths, which only ignores case for A to Z.
    let before: HashMap<String, (String, Known)> = {
        let mut st = tx
            .prepare("SELECT id, root_id, size, mtime, missing, path FROM assets WHERE root_id = ? AND parent_id IS NULL AND kind <> 'material'")
            .map_err(err)?;
        let rows = st
            .query_map([root_id], |r| {
                let path: String = r.get(5)?;
                Ok((path.to_ascii_lowercase(), (path, Known::read(r)?)))
            })
            .map_err(err)?;
        rows.collect::<Result<_, _>>().map_err(err)?
    };
    let on_disk: HashSet<String> = found.iter().map(|f| f.path.to_lowercase()).collect();
    for (path, k) in before.values() {
        if !k.missing && !on_disk.contains(&path.to_lowercase()) {
            run(&tx, "UPDATE assets SET missing = 1 WHERE id = ?", [k.id])?;
            changed = true;
        }
    }
    for f in found {
        let elsewhere;
        let known = match before.get(&f.path.to_ascii_lowercase()) {
            Some((_, k)) => Some(k),
            None => {
                elsewhere = tx
                    .prepare_cached("SELECT id, root_id, size, mtime, missing FROM assets WHERE path = ?")
                    .and_then(|mut st| st.query_row([&f.path], Known::read).optional())
                    .map_err(err)?;
                elsewhere.as_ref()
            }
        };
        if let Some(k) = known {
            if k.size != f.size || k.mtime != f.mtime {
                run(
                    &tx,
                    "UPDATE assets SET missing = 0, size = ?, mtime = ?, status = 'pending', error = NULL, attempts = 0, model_src = NULL WHERE id = ?",
                    params![f.size, f.mtime, k.id],
                )?;
                changed = true;
            } else if k.missing {
                run(&tx, "UPDATE assets SET missing = 0 WHERE id = ?", [k.id])?;
                changed = true;
            }
            // The managed library may sit inside an added folder. Its files are its own.
            if managed && k.root != root_id {
                run(&tx, "UPDATE assets SET root_id = ? WHERE id = ?", [root_id, k.id])?;
                changed = true;
            }
            continue;
        }
        changed = true;
        if let Some(id) = moved_from(&tx, f)? {
            run(&tx, "UPDATE assets SET missing = 0, path = ?, root_id = ? WHERE id = ?", params![f.path, root_id, id])?;
        } else {
            run(
                &tx,
                "INSERT INTO assets (root_id, path, name, ext, kind, size, mtime) VALUES (?, ?, ?, ?, ?, ?, ?)",
                params![root_id, f.path, f.name, f.ext, f.kind, f.size, f.mtime],
            )?;
        }
    }
    if !changed {
        return Ok(());
    }
    sync_materials(&tx, root_id)?;
    // Pieces go wherever their file goes.
    tx.execute(
        "UPDATE assets SET missing = p.missing, root_id = p.root_id, path = p.path || '#' || assets.name
         FROM assets p WHERE p.id = assets.parent_id AND p.root_id = ?",
        [root_id],
    )
    .map_err(err)?;
    tx.execute("UPDATE roots SET synced = ? WHERE id = ?", params![SYNCED, root_id]).map_err(err)?;
    tx.commit().map_err(err)
}

/// Splits a texture name such as "Brick_2K_NormalGL" into its material ("Brick") and map type ("normal").
pub fn map_of(stem: &str) -> Option<(String, &'static str)> {
    let mut parts: Vec<&str> = stem.split(['_', '-', ' ', '.']).collect();
    let is_size = |p: &str| {
        let p = p.to_lowercase();
        let digits = p.trim_end_matches('k');
        !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) && (p.ends_with('k') || ["512", "1024", "2048", "4096", "8192"].contains(&digits))
    };
    while parts.len() > 2 && is_size(parts[parts.len() - 1]) {
        parts.pop();
    }
    for take in [2, 1] {
        if parts.len() <= take {
            continue;
        }
        let end = parts[parts.len() - take..].concat().to_lowercase();
        let kind = match end.as_str() {
            "color" | "colour" | "col" | "basecolor" | "albedo" | "diffuse" | "diff" => "color",
            "normal" | "normals" | "nrm" | "nor" | "norm" | "normalgl" | "norgl" | "normalogl" => "normal",
            "normaldx" | "nordx" => "normaldx",
            "rough" | "roughness" => "rough",
            "metal" | "metallic" | "metalness" | "metals" => "metal",
            "ao" | "ambientocclusion" | "occlusion" => "ao",
            "arm" | "orm" => "arm",
            "height" | "displacement" | "disp" | "bump" => "height",
            "emissive" | "emission" | "emit" => "emissive",
            "opacity" | "alpha" => "opacity",
            _ => continue,
        };
        parts.truncate(parts.len() - take);
        while parts.len() > 1 && is_size(parts[parts.len() - 1]) {
            parts.pop();
        }
        return Some((parts.join("_"), kind));
    }
    None
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase().split(['_', '-', ' ', '.']).filter(|w| !w.is_empty()).map(String::from).collect()
}

/// The folders between the library folder and the file, in lower case.
fn folders(root: &Path, path: &Path) -> Vec<String> {
    let rel = path.strip_prefix(root).unwrap_or(path);
    rel.parent().map(|p| p.components().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).collect()).unwrap_or_default()
}

/// True for a sheet that shows many things at once. Sprite sheets are used as they are, so they don't count,
/// and neither does something like "sheet_metal".
fn is_sheet(words: &[String]) -> bool {
    let version = |w: &str| {
        let n = w.strip_prefix('v').unwrap_or(w);
        !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())
    };
    words.iter().enumerate().any(|(i, w)| {
        let before = if i > 0 { words[i - 1].as_str() } else { "" };
        (w == "sheet" || w == "sheets")
            && !["sprite", "sprites"].contains(&before)
            && (["contact", "ref", "reference"].contains(&before) || words.get(i + 1).is_none_or(|n| version(n)))
    })
}

/// True for files straight inside a folder called "out", where scripts leave their test renders.
/// Finished cutouts land there too, so only images without transparency count as renders.
pub fn in_out_folder(root: &Path, path: &Path) -> bool {
    folders(root, path).last().is_some_and(|f| f == "out")
}

/// The models in a library folder, stored so that a texture's model is looked up instead of searched for.
#[derive(Default)]
struct Models {
    names: HashSet<String>,
    /// For each folder, every run of two or more words in its models' names, joined by spaces.
    runs: HashMap<PathBuf, HashSet<String>>,
}
impl Models {
    fn add(&mut self, name: &str, dir: &Path) {
        self.names.insert(name.to_lowercase());
        let words = words(name);
        let runs = self.runs.entry(dir.to_path_buf()).or_default();
        for start in 0..words.len() {
            for end in start + 2..=words.len() {
                runs.insert(words[start..end].join(" "));
            }
        }
    }
}

/// True for textures painted for one particular model, which mean nothing without it.
fn is_model_texture(root: &Path, path: &Path, name: &str, models: &Models) -> bool {
    let folders = folders(root, path);
    let named = |n: &str| models.names.contains(&n.to_lowercase());
    // Maps for "axe_steel" also belong to a "retopo_axe_steel_3d" beside them or one folder up.
    let dir = path.parent().unwrap_or(root);
    let beside = |base: &str| {
        let base = words(base).join(" ");
        [Some(dir), dir.parent()].into_iter().flatten().any(|d| models.runs.get(d).is_some_and(|r| r.contains(&base)))
    };
    map_of(name).is_some_and(|m| beside(&m.0))
        || folders.iter().any(|f| f.ends_with(".fbm") || words(f).iter().any(|w| w == "mesh" || w == "meshes"))
        || (folders.iter().any(|f| f == "textures") && (named(name) || map_of(name).is_some_and(|m| named(&m.0))))
}

/// Finds the single frames of animations: a numbered run like frost_00 to frost_15 that is in a "frames"
/// folder or has its full sheet (frost) in the library too. Other numbered runs may be separate artwork.
fn frames(root: &Path, images: &[(i64, &str, &str)]) -> HashSet<i64> {
    let names: HashSet<String> = images.iter().map(|i| i.2.to_lowercase()).collect();
    let mut runs: BTreeMap<(PathBuf, String), Vec<(u64, i64)>> = BTreeMap::new();
    for (id, path, name) in images {
        let base = name.trim_end_matches(|c: char| c.is_ascii_digit());
        let digits = &name[base.len()..];
        let Ok(n) = digits.parse() else { continue };
        let base = base.trim_end_matches(['_', '-', ' ', '.']);
        if digits.len() < 2 || base.len() + digits.len() == name.len() {
            continue;
        }
        let dir = Path::new(path).parent().unwrap_or(Path::new("")).to_path_buf();
        runs.entry((dir, base.to_lowercase())).or_default().push((n, *id));
    }
    let mut out = HashSet::new();
    for ((dir, base), mut run) in runs {
        run.sort();
        let unbroken = run.windows(2).all(|w| w[1].0 <= w[0].0 + 1);
        let animation = folders(root, &dir.join("x")).iter().any(|f| f == "frames") || names.contains(&base);
        if run.len() >= 6 && unbroken && animation {
            out.extend(run.iter().map(|r| r.1));
        }
    }
    out
}

/// True for renders that only show what another asset looks like, judged by their name or folder.
/// "Thumbnail" doesn't count, because game thumbnails are artwork in their own right.
pub fn is_preview(root: &Path, path: &Path) -> bool {
    let folder = folders(root, path).iter().any(|f| {
        ["preview", "previews", "render", "renders"].contains(&f.as_str()) || (f.ends_with("sheets") && is_sheet(&words(f)))
    });
    let words = words(&path.file_stem().unwrap_or_default().to_string_lossy());
    folder
        || words.iter().any(|w| ["preview", "previews", "turntable", "lineup"].contains(&w.as_str()))
        || words.first().is_some_and(|w| w == "review")
        || is_sheet(&words)
}

/// Joins maps that belong together (color, normal, roughness and so on) into one material.
fn sync_materials(tx: &Connection, root_id: i64) -> Res<()> {
    struct Map {
        id: i64,
        size: i64,
        mtime: i64,
        kind: &'static str,
    }
    let images: Vec<(i64, String, String, i64, i64, Option<bool>)> = {
        let mut st = tx
            .prepare("SELECT id, path, name, size, mtime, alpha FROM assets WHERE root_id = ? AND kind = 'image' AND missing = 0 ORDER BY path")
            .map_err(err)?;
        let rows = st.query_map([root_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))).map_err(err)?;
        rows.collect::<Result<_, _>>().map_err(err)?
    };
    let root: String = tx.query_row("SELECT path FROM roots WHERE id = ?", [root_id], |r| r.get(0)).map_err(err)?;
    let root = Path::new(&root);
    let mut models = Models::default();
    {
        let mut st = tx
            .prepare("SELECT name, path FROM assets WHERE root_id = ? AND kind = 'model' AND missing = 0 AND parent_id IS NULL")
            .map_err(err)?;
        let mut rows = st.query([root_id]).map_err(err)?;
        while let Some(r) = rows.next().map_err(err)? {
            let (name, path): (String, String) = (r.get(0).map_err(err)?, r.get(1).map_err(err)?);
            models.add(&name, Path::new(&path).parent().unwrap_or(Path::new("")));
        }
    }
    let frames = frames(root, &images.iter().map(|i| (i.0, i.1.as_str(), i.2.as_str())).collect::<Vec<_>>());
    let mut sets: BTreeMap<String, (String, Vec<Map>, bool)> = BTreeMap::new();
    for (id, path, name, size, mtime, alpha) in images {
        let file = Path::new(&path);
        let preview = is_preview(root, file) || (alpha == Some(false) && in_out_folder(root, file));
        // Model textures still form a set below, which is then hidden as well.
        let of_model = is_model_texture(root, file, &name, &models);
        let hide = preview || of_model || frames.contains(&id);
        run(tx, "UPDATE assets SET preview = ?1 WHERE id = ?2 AND preview <> ?1", params![hide, id])?;
        if preview {
            continue;
        }
        let Some((base, kind)) = map_of(&name) else { continue };
        run(tx, "UPDATE assets SET map_base = ?1, map_type = ?2 WHERE id = ?3 AND (map_base IS NOT ?1 OR map_type IS NOT ?2)", params![base, kind, id])?;
        let dir = Path::new(&path).parent().unwrap_or(Path::new(""));
        let key = format!("{}#material", dir.join(&base).to_string_lossy());
        let set = sets.entry(key.to_lowercase()).or_insert_with(|| (key, vec![], false));
        set.2 |= of_model;
        if !set.1.iter().any(|m| m.kind == kind) {
            set.1.push(Map { id, size, mtime, kind });
        }
    }
    tx.execute("UPDATE assets SET missing = 1 WHERE root_id = ? AND kind = 'material'", [root_id]).map_err(err)?;
    let mut members: Vec<(i64, i64)> = vec![];
    for (path, maps, of_model) in sets.into_values().filter(|s| s.1.len() > 1) {
        let name = path.rsplit('\\').next().unwrap_or(&path).trim_end_matches("#material").to_string();
        let size: i64 = maps.iter().map(|m| m.size).sum();
        let mtime = maps.iter().map(|m| m.mtime).max().unwrap_or(0);
        // The same maps under a new folder name are the same material, with its tags.
        run(
            tx,
            "UPDATE OR IGNORE assets SET path = ?1, root_id = ?2 WHERE kind = 'material' AND name = ?3 AND id IN (SELECT set_id FROM assets WHERE id = ?4)",
            params![path, root_id, name, maps[0].id],
        )?;
        run(
            tx,
            "INSERT INTO assets (root_id, path, name, ext, kind, size, mtime) VALUES (?1, ?2, ?3, 'maps', 'material', ?4, ?5)
             ON CONFLICT(path) DO UPDATE SET missing = 0, root_id = ?1, size = ?4, mtime = ?5,
             status = CASE WHEN size = ?4 AND mtime = ?5 THEN status ELSE 'pending' END, attempts = CASE WHEN size = ?4 AND mtime = ?5 THEN attempts ELSE 0 END",
            params![root_id, path, name, size, mtime],
        )?;
        let id: i64 = tx
            .prepare_cached("SELECT id FROM assets WHERE path = ?")
            .and_then(|mut st| st.query_row([&path], |r| r.get(0)))
            .map_err(err)?;
        run(tx, "UPDATE assets SET preview = ?1 WHERE id = ?2 AND preview <> ?1", params![of_model, id])?;
        members.extend(maps.iter().map(|m| (m.id, id)));
    }
    tx.execute("UPDATE assets SET set_id = NULL WHERE root_id = ? AND set_id IS NOT NULL", [root_id]).map_err(err)?;
    for (map, set) in members {
        run(tx, "UPDATE assets SET set_id = ? WHERE id = ?", [set, map])?;
    }
    Ok(())
}

pub fn contains(outer: &Path, inner: &Path) -> bool {
    let low = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
    low(inner).starts_with(low(outer))
}

/// Registers a folder and returns its id. Folders already covered by another one are refused, and
/// a parent folder takes over the ones inside it.
pub fn add_root(db: &mut Connection, path: &Path, managed: bool) -> Res<i64> {
    let text = path.to_str().ok_or("That folder name can't be read")?;
    let roots: Vec<(i64, String, bool)> = {
        let mut st = db.prepare("SELECT id, path, managed FROM roots").map_err(err)?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(err)?;
        rows.collect::<Result<_, _>>().map_err(err)?
    };
    if !managed {
        if let Some(r) = roots.iter().find(|r| contains(Path::new(&r.1), path)) {
            return Err(format!("{} is already in your library", r.1));
        }
    }
    let tx = db.transaction().map_err(err)?;
    tx.execute("INSERT INTO roots (path, managed) VALUES (?1, ?2) ON CONFLICT(path) DO UPDATE SET managed = ?2", params![text, managed])
        .map_err(err)?;
    let id: i64 = tx.query_row("SELECT id FROM roots WHERE path = ?", [text], |r| r.get(0)).map_err(err)?;
    if !managed {
        for r in roots.iter().filter(|r| !r.2 && contains(path, Path::new(&r.1))) {
            tx.execute("UPDATE assets SET root_id = ? WHERE root_id = ?", [id, r.0]).map_err(err)?;
            // A folder kept from Gemini stays kept from it inside its new parent.
            tx.execute("UPDATE roots SET ai_skip = max(ai_skip, (SELECT ai_skip FROM roots WHERE id = ?2)) WHERE id = ?1", [id, r.0]).map_err(err)?;
            tx.execute("DELETE FROM roots WHERE id = ?", [r.0]).map_err(err)?;
        }
    }
    tx.commit().map_err(err)?;
    Ok(id)
}

fn free_name(dir: &Path, src: &Path) -> PathBuf {
    let stem = src.file_stem().unwrap_or_default().to_string_lossy().to_string();
    let ext = src.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let mut dest = dir.join(format!("{stem}{ext}"));
    let mut n = 2;
    while dest.exists() {
        dest = dir.join(format!("{stem} ({n}){ext}"));
        n += 1;
    }
    dest
}

/// Copies a file or a whole folder into the managed library. Never overwrites anything.
pub fn copy_in(src: &Path, library: &Path) -> Res<()> {
    if contains(library, src) {
        return Err("That's already in the managed library".into());
    }
    if src.is_file() {
        let ext = src.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        if ext == "obj" || ext == "gltf" {
            return Err(format!("Add the whole folder for .{ext} files, so their materials and textures come along"));
        }
        if kind_of(&ext).is_none() {
            return Err(format!(".{ext} files aren't supported"));
        }
        fs::create_dir_all(library).map_err(err)?;
        let dest = free_name(library, src);
        return fs::copy(src, &dest).map(|_| ()).map_err(|e| {
            let _ = fs::remove_file(&dest);
            format!("Couldn't copy {}: {e}", src.display())
        });
    }
    if contains(src, library) {
        return Err("That folder contains the managed library, so it can't be copied into it".into());
    }
    if src.file_name().is_none() {
        return Err("Choose a folder rather than a whole drive".into());
    }
    fs::create_dir_all(library).map_err(err)?;
    let dest = free_name(library, src);
    let copy = || -> Res<()> {
        // Linked folders are copied too, except ones leading back to the library itself.
        let real = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
        let home = real(library);
        let loops_back = |e: &DirEntry| e.path_is_symlink() && e.file_type().is_dir() && (contains(&real(e.path()), &home) || contains(&home, &real(e.path())));
        for e in WalkDir::new(src).follow_links(true).into_iter().filter_entry(|e| wanted(e) && !loops_back(e)) {
            let e = match e {
                Ok(e) => e,
                // A link to one of its own parents, or to something that's gone.
                Err(x) if x.loop_ancestor().is_some() || x.io_error().is_some_and(|x| x.kind() == std::io::ErrorKind::NotFound) => continue,
                Err(x) => return Err(err(x)),
            };
            let to = dest.join(e.path().strip_prefix(src).map_err(err)?);
            if e.file_type().is_dir() {
                fs::create_dir_all(&to).map_err(err)?;
            } else if e.file_type().is_file() {
                fs::copy(e.path(), &to).map_err(|x| format!("Couldn't copy {}: {x}", e.path().display()))?;
            }
        }
        Ok(())
    };
    copy().inspect_err(|_| {
        // dest is a folder this call created, so a half-finished copy is safe to remove.
        let _ = fs::remove_dir_all(&dest);
    })
}
