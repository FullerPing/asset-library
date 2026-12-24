mod blender;
mod companions;
mod db;
mod gemini;
mod media;
mod pieces;
mod scan;
#[cfg(test)]
mod tests;

use db::{err, Asset, Page, Query, Res, PREVIEWS, VISIBLE};
use notify::Watcher;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    panic::{catch_unwind, AssertUnwindSafe},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc, Arc, Mutex, MutexGuard,
    },
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager, State};

pub struct Core {
    app: AppHandle,
    db: Mutex<Connection>,
    data: PathBuf,
    busy: Mutex<HashSet<i64>>,
    scanning: AtomicUsize,
    scan_lock: Mutex<()>,
    blender: Option<PathBuf>,
    watcher: Mutex<Option<notify::RecommendedWatcher>>,
    touched: mpsc::Sender<PathBuf>,
    /// What the Gemini worker has to say, such as a refused key.
    ai_note: Mutex<String>,
}
type Shared<'a> = State<'a, Arc<Core>>;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

struct Job {
    id: i64,
    path: PathBuf,
    ext: String,
    kind: String,
    mtime: i64,
}

impl Core {
    fn changed(&self) {
        let _ = self.app.emit("library-changed", ());
    }

    fn allow(&self, dir: &Path) {
        let _ = self.app.asset_protocol_scope().allow_directory(dir, true);
    }

    /// Gives files that couldn't be opened another chance. That is usually passing trouble, like a drive that
    /// wasn't ready, and without this they would stay without a preview for good.
    fn reopen(&self) -> Res<()> {
        scan::reopen(&lock(&self.db))
    }

    fn scan(&self, only: Option<i64>) -> Res<()> {
        let _one_at_a_time = lock(&self.scan_lock);
        self.scanning.fetch_add(1, Ordering::SeqCst);
        self.changed();
        let result = (|| {
            let roots: Vec<(i64, String)> = {
                let db = lock(&self.db);
                let mut st = db.prepare("SELECT id, path FROM roots").map_err(err)?;
                let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map_err(err)?;
                rows.collect::<Result<_, _>>().map_err(err)?
            };
            for (id, path) in roots.into_iter().filter(|r| only.is_none_or(|o| o == r.0)) {
                if let Some(found) = scan::walk(Path::new(&path)) {
                    scan::sync(&mut lock(&self.db), id, &found)?;
                    self.changed();
                }
            }
            Ok(())
        })();
        self.scanning.fetch_sub(1, Ordering::SeqCst);
        self.changed();
        result
    }

    /// Takes the next waiting file. A file that keeps crashing its preview is given up on.
    fn claim(&self, filter: &str) -> Option<Job> {
        let db = lock(&self.db);
        let mut busy = lock(&self.busy);
        db.execute(
            "UPDATE assets SET status = 'error', error = 'The preview kept failing' WHERE status = 'pending' AND attempts >= 3",
            [],
        )
        .ok()?;
        let skip = busy.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",");
        let sql = format!(
            "SELECT id, path, ext, kind, mtime FROM assets WHERE status = 'pending' AND missing = 0 AND {filter} AND id NOT IN ({skip}) ORDER BY id LIMIT 1"
        );
        let job = db
            .query_row(&sql, [], |r| {
                Ok(Job {
                    id: r.get(0)?,
                    path: PathBuf::from(r.get::<_, String>(1)?),
                    ext: r.get(2)?,
                    kind: r.get(3)?,
                    mtime: r.get(4)?,
                })
            })
            .optional()
            .ok()??;
        db.execute("UPDATE assets SET attempts = attempts + 1 WHERE id = ?", [job.id]).ok()?;
        busy.insert(job.id);
        Some(job)
    }

    fn work(&self, filter: &str) {
        loop {
            let Some(job) = self.claim(filter) else {
                std::thread::sleep(Duration::from_millis(700));
                continue;
            };
            let result = catch_unwind(AssertUnwindSafe(|| self.process(&job))).unwrap_or_else(|_| Err("This file couldn't be read".into()));
            if let Err(e) = result {
                let _ = scan::preview_failed(&lock(&self.db), job.id, &job.path, &e);
            }
            lock(&self.busy).remove(&job.id);
            self.changed();
        }
    }

    fn fail(&self, id: i64, message: &str) {
        let _ = lock(&self.db).execute("UPDATE assets SET status = 'error', error = ? WHERE id = ?", params![message, id]);
    }

    // Every result is saved only if the file hasn't changed since the job started.
    fn process(&self, job: &Job) -> Res<()> {
        match job.kind.as_str() {
            "image" => {
                let i = media::image(&job.path, &job.ext, &self.data, job.id)?;
                let db = lock(&self.db);
                let root: String = db
                    .query_row("SELECT r.path FROM assets a JOIN roots r ON r.id = a.root_id WHERE a.id = ?", [job.id], |r| r.get(0))
                    .map_err(err)?;
                // Transparency is only known now, and it decides whether a file in an "out" folder is a render.
                let render = !i.alpha && scan::in_out_folder(Path::new(&root), &job.path);
                db.execute(
                    "UPDATE assets SET status = 'ready', error = NULL, thumb = mtime, width = ?, height = ?, alpha = ?, preview = max(preview, ?) WHERE id = ? AND mtime = ?",
                    params![i.width, i.height, i.alpha, render, job.id, job.mtime],
                )
            }
            "audio" => {
                let a = media::audio(&job.path, &job.ext)?;
                let peaks = serde_json::to_string(&a.peaks).map_err(err)?;
                lock(&self.db).execute(
                    "UPDATE assets SET status = 'ready', error = NULL, duration = ?, sample_rate = ?, channels = ?, peaks = ? WHERE id = ? AND mtime = ?",
                    params![a.duration, a.sample_rate, a.channels as i64, peaks, job.id, job.mtime],
                )
            }
            _ => {
                let blender = self.blender.as_ref().ok_or("Install Blender to preview .blend files")?;
                let glb = media::convert_blend(blender, &job.path, &self.data, job.id)?;
                lock(&self.db).execute(
                    "UPDATE assets SET model_src = ?, attempts = 0 WHERE id = ? AND mtime = ?",
                    params![glb.to_string_lossy(), job.id, job.mtime],
                )
            }
        }
        .map(|_| ())
        .map_err(err)
    }

    /// Watches every folder in the library, so new and changed files show up by themselves.
    fn watch(&self) {
        let roots: Vec<String> = {
            let db = lock(&self.db);
            let Ok(mut st) = db.prepare("SELECT path FROM roots") else { return };
            let Ok(rows) = st.query_map([], |r| r.get(0)) else { return };
            rows.flatten().collect()
        };
        let tx = self.touched.clone();
        let watcher = notify::recommended_watcher(move |e: notify::Result<notify::Event>| {
            let Ok(e) = e else { return };
            if e.kind.is_access() {
                return;
            }
            // Something without an extension may be a folder that moved.
            for p in e.paths.into_iter().filter(|p| p.extension().is_none_or(|x| scan::kind_of(&x.to_string_lossy().to_lowercase()).is_some())) {
                let _ = tx.send(p);
            }
        });
        let Ok(mut watcher) = watcher else { return };
        for r in roots {
            let _ = watcher.watch(Path::new(&r), notify::RecursiveMode::Recursive);
        }
        *lock(&self.watcher) = Some(watcher);
    }

    /// Waits for a pause in the changes, then rescans the folders they were in.
    fn follow(&self, rx: mpsc::Receiver<PathBuf>) {
        while let Ok(first) = rx.recv() {
            let mut paths = vec![first];
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(15) {
                match rx.recv_timeout(Duration::from_millis(1500)) {
                    Ok(p) => paths.push(p),
                    Err(_) => break,
                }
            }
            let roots: Vec<(i64, String)> = {
                let db = lock(&self.db);
                let Ok(mut st) = db.prepare("SELECT id, path FROM roots") else { continue };
                let Ok(rows) = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?))) else { continue };
                rows.flatten().collect()
            };
            for (id, root) in roots {
                if paths.iter().any(|p| scan::contains(Path::new(&root), p)) {
                    let _ = self.scan(Some(id));
                }
            }
        }
    }

    /// Reads the tile colour from each new thumbnail.
    fn tint(&self) {
        loop {
            let rows: Vec<(i64, i64)> = {
                let db = lock(&self.db);
                let st = db.prepare("SELECT id, thumb FROM assets WHERE thumb <> 0 AND tint_of IS NOT thumb LIMIT 40");
                st.and_then(|mut st| st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()).unwrap_or_default()
            };
            if rows.is_empty() {
                std::thread::sleep(Duration::from_millis(900));
                continue;
            }
            for (id, thumb) in rows {
                let (hue, sat) = media::tint(&media::thumb_path(&self.data, id)).unwrap_or((220.0, 0.0));
                let _ = lock(&self.db).execute("UPDATE assets SET hue = ?, sat = ?, tint_of = ? WHERE id = ?", params![hue, sat, thumb, id]);
            }
            self.changed();
        }
    }

    fn note(&self, text: &str) {
        let mut note = lock(&self.ai_note);
        if *note != text {
            *note = text.into();
            drop(note);
            self.changed();
        }
    }

    /// Asks Gemini about one asset at a time, and only while the user has it switched on.
    fn suggest(&self) {
        let base = std::env::var("ASSET_LIBRARY_GEMINI").ok().filter(|_| testing()).unwrap_or("https://generativelanguage.googleapis.com".into());
        loop {
            let job = {
                let db = lock(&self.db);
                if db::setting(&db, "ai").as_deref() != Some("on") {
                    None
                } else if gemini::used_today(&db, 0).unwrap_or(0) >= gemini::DAILY {
                    drop(db);
                    self.note("Today's free requests are used up. It continues tomorrow.");
                    None
                } else {
                    gemini::next(&db).ok().flatten()
                }
            };
            let Some((id, name, kind)) = job else {
                std::thread::sleep(Duration::from_secs(3));
                continue;
            };
            let Some(key) = ai_key() else {
                self.note("Add your Gemini key in Settings");
                std::thread::sleep(Duration::from_secs(5));
                continue;
            };
            let reply = gemini::ask(&base, &key, &name, &kind, &media::thumb_path(&self.data, id));
            let wait = {
                let mut db = lock(&self.db);
                let _ = gemini::used_today(&db, 1);
                match &reply {
                    Ok(r) => {
                        if gemini::apply(&mut db, id, r).is_err() {
                            let _ = gemini::finish(&db, id, 2);
                        }
                        1
                    }
                    Err(gemini::Problem::Asset) => {
                        let _ = gemini::finish(&db, id, 2);
                        1
                    }
                    Err(gemini::Problem::Key) => {
                        // Stop here rather than keep sending a key that doesn't work.
                        let _ = db::set_setting(&db, "ai", "off");
                        1
                    }
                    Err(_) => 60,
                }
            };
            self.note(match reply {
                Err(gemini::Problem::Key) => "Google refused the key, so this was switched off. Check the key in Settings.",
                Err(gemini::Problem::Busy) => "Google asked to slow down. Trying again in a minute.",
                Err(gemini::Problem::Down) => "Can't reach Gemini. Trying again in a minute.",
                _ => "",
            });
            self.changed();
            std::thread::sleep(Duration::from_secs(wait));
        }
    }

    fn managed_dir(&self, db: &Connection) -> PathBuf {
        db::setting(db, "managed_dir").map(PathBuf::from).unwrap_or_else(|| {
            self.app.path().document_dir().unwrap_or_else(|_| self.data.clone()).join("Asset Library")
        })
    }
}

/// A copy with its own data folder, used for testing.
fn testing() -> bool {
    std::env::var_os("ASSET_LIBRARY_DATA").is_some()
}
/// The Gemini key lives in Windows Credential Manager, not in the library file.
fn key_entry() -> Res<keyring::Entry> {
    keyring::Entry::new(if testing() { "asset-library-test" } else { "app.assetlibrary.desktop" }, "gemini").map_err(err)
}
fn ai_key() -> Option<String> {
    key_entry().ok()?.get_password().ok()
}

#[derive(Serialize)]
struct Count {
    name: String,
    count: i64,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Root {
    id: i64,
    path: String,
    managed: bool,
    count: i64,
    available: bool,
    ai_skip: bool,
    name: Option<String>,
    kinds: BTreeMap<String, i64>,
    cover: Option<Cover>,
}
/// The asset that stands for a project. Favorites come first, then models that aren't tiny or huge.
#[derive(Serialize)]
struct Cover {
    id: i64,
    thumb: i64,
    hue: Option<f64>,
    sat: Option<f64>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Ai {
    on: bool,
    has_key: bool,
    left: i64,
    note: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Overview {
    kinds: Vec<Count>,
    styles: Vec<Count>,
    tags: Vec<Count>,
    roots: Vec<Root>,
    previews: i64,
    favorites: i64,
    review: i64,
    ai: Ai,
    blender_linked: bool,
    pending: i64,
    scanning: bool,
    managed_dir: String,
    blender: Option<String>,
    cache_dir: String,
}

fn counts(db: &Connection, sql: &str) -> Res<Vec<Count>> {
    let mut st = db.prepare(sql).map_err(err)?;
    let rows = st.query_map([], |r| Ok(Count { name: r.get(0)?, count: r.get(1)? })).map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

#[tauri::command(async)]
fn overview(core: Shared) -> Res<Overview> {
    let db = lock(&core.db);
    let mut roots: Vec<Root> = {
        let mut st = db
            .prepare(&format!("SELECT id, path, managed, ai_skip, (SELECT count(*) FROM assets WHERE root_id = roots.id AND {VISIBLE}), label FROM roots ORDER BY managed DESC, path"))
            .map_err(err)?;
        let rows = st
            .query_map([], |r| {
                let path: String = r.get(1)?;
                Ok(Root { id: r.get(0)?, available: Path::new(&path).is_dir(), path, managed: r.get(2)?, ai_skip: r.get(3)?, count: r.get(4)?, name: r.get(5)?, kinds: BTreeMap::new(), cover: None })
            })
            .map_err(err)?;
        rows.collect::<Result<_, _>>().map_err(err)?
    };
    {
        let mut st = db.prepare(&format!("SELECT root_id, kind, count(*) FROM assets WHERE {VISIBLE} GROUP BY 1, 2")).map_err(err)?;
        let rows = st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?))).map_err(err)?;
        for (id, kind, n) in rows.flatten() {
            if let Some(r) = roots.iter_mut().find(|r: &&mut Root| r.id == id) {
                r.kinds.insert(kind, n);
            }
        }
        let mut st = db
            .prepare(&format!(
                "SELECT id, thumb, hue, sat FROM assets a WHERE root_id = ? AND {VISIBLE} AND thumb <> 0
                 ORDER BY favorite DESC, {}, coalesce(sat, 0) < 0.35, abs(coalesce(triangles, 0) - 2500), id LIMIT 1",
                db::KIND_ORDER
            ))
            .map_err(err)?;
        for r in &mut roots {
            r.cover = st.query_row([r.id], |c| Ok(Cover { id: c.get(0)?, thumb: c.get(1)?, hue: c.get(2)?, sat: c.get(3)? })).optional().map_err(err)?;
        }
    }
    let count = |cond: &str| db.query_row(&format!("SELECT count(*) FROM assets WHERE {VISIBLE} AND {cond}"), [], |r| r.get(0)).map_err(err);
    Ok(Overview {
        favorites: count("favorite = 1")?,
        review: count("style_hint IS NOT NULL")?,
        ai: Ai { on: db::setting(&db, "ai").as_deref() == Some("on"), has_key: ai_key().is_some(), left: gemini::left(&db)?, note: lock(&core.ai_note).clone() },
        blender_linked: core.blender.as_ref().is_some_and(|b| blender::linked(b)),
        kinds: counts(&db, &format!("SELECT kind, count(*) FROM assets WHERE {VISIBLE} GROUP BY kind"))?,
        styles: counts(&db, &format!("SELECT style, count(*) FROM assets WHERE {VISIBLE} AND style IS NOT NULL GROUP BY style COLLATE NOCASE ORDER BY 1"))?,
        tags: counts(&db, &format!("SELECT tag, count(*) FROM tags JOIN assets ON id = asset_id WHERE {VISIBLE} GROUP BY tag ORDER BY 2 DESC, 1 LIMIT 60"))?,
        roots,
        previews: db.query_row(&format!("SELECT count(*) FROM assets WHERE {PREVIEWS}"), [], |r| r.get(0)).map_err(err)?,
        pending: db.query_row("SELECT count(*) FROM assets WHERE status = 'pending' AND missing = 0", [], |r| r.get(0)).map_err(err)?,
        scanning: core.scanning.load(Ordering::SeqCst) > 0,
        managed_dir: core.managed_dir(&db).to_string_lossy().into(),
        blender: core.blender.as_ref().map(|b| b.to_string_lossy().into()),
        cache_dir: core.data.join("cache").to_string_lossy().into(),
    })
}

#[tauri::command(async)]
fn query_assets(core: Shared, q: Query) -> Res<Page> {
    db::query(&lock(&core.db), &q)
}

#[tauri::command(async)]
fn get_asset(core: Shared, id: i64) -> Res<Asset> {
    db::asset(&lock(&core.db), id)
}

/// Adds folders or files. Depending on the storage setting they are indexed where they are, or copied.
#[tauri::command(async)]
fn add_paths(core: Shared, paths: Vec<PathBuf>, copy: bool) -> Res<()> {
    let dir = core.managed_dir(&lock(&core.db));
    let mut problems = vec![];
    // Dropped files are copied into the managed library. "Add folder" tracks a folder where it is.
    if copy {
        for p in &paths {
            if let Err(e) = scan::copy_in(p, &dir) {
                problems.push(e);
            }
        }
        if dir.is_dir() {
            let id = scan::add_root(&mut lock(&core.db), &dir, true)?;
            core.allow(&dir);
            core.watch();
            core.scan(Some(id))?;
        }
    } else {
        for p in &paths {
            if !p.is_dir() {
                problems.push("Add the folder that holds this file, or drag the file in to copy it".into());
                continue;
            }
            let added = scan::add_root(&mut lock(&core.db), p, false);
            match added {
                Ok(id) => {
                    core.allow(p);
                    core.watch();
                    core.scan(Some(id))?;
                }
                Err(e) => problems.push(e),
            }
        }
    }
    problems.dedup();
    if problems.is_empty() { Ok(()) } else { Err(problems.join("\n")) }
}

#[tauri::command(async)]
fn rename_root(core: Shared, id: i64, name: String) -> Res<()> {
    db::rename_root(&lock(&core.db), id, &name)?;
    core.changed();
    Ok(())
}

/// Forgets a folder. The files themselves are never touched.
#[tauri::command(async)]
fn remove_root(core: Shared, id: i64) -> Res<()> {
    lock(&core.db).execute("DELETE FROM roots WHERE id = ? AND managed = 0", [id]).map_err(err)?;
    core.watch();
    core.changed();
    Ok(())
}

#[tauri::command(async)]
fn rescan(core: Shared) -> Res<()> {
    core.reopen()?;
    core.scan(None)
}

#[tauri::command(async)]
fn save_library(core: Shared, managed_dir: PathBuf) -> Res<()> {
    if !managed_dir.is_absolute() {
        return Err("Choose a folder for the managed library".into());
    }
    {
        let db = lock(&core.db);
        if core.managed_dir(&db) != managed_dir {
            // The previous library folder stays indexed as an ordinary folder.
            db.execute("UPDATE roots SET managed = 0", []).map_err(err)?;
        }
        db::set_setting(&db, "managed_dir", &managed_dir.to_string_lossy())?;
    }
    core.changed();
    Ok(())
}

#[tauri::command(async)]
fn set_tags(core: Shared, id: i64, tags: Vec<String>) -> Res<()> {
    db::set_tags(&mut lock(&core.db), id, &tags)?;
    core.changed();
    Ok(())
}

#[tauri::command(async)]
fn set_style(core: Shared, id: i64, style: String) -> Res<()> {
    let style = Some(style.trim()).filter(|s| !s.is_empty());
    lock(&core.db).execute("UPDATE assets SET style = ?, style_hint = NULL WHERE id = ?", params![style, id]).map_err(err)?;
    core.changed();
    Ok(())
}

#[tauri::command(async)]
fn add_tags(core: Shared, ids: Vec<i64>, tags: Vec<String>) -> Res<()> {
    db::add_tags(&mut lock(&core.db), &ids, &tags)?;
    core.changed();
    Ok(())
}

#[tauri::command(async)]
fn set_favorite(core: Shared, ids: Vec<i64>, on: bool) -> Res<()> {
    {
        let db = lock(&core.db);
        for id in ids {
            db.execute("UPDATE assets SET favorite = ? WHERE id = ?", params![on, id]).map_err(err)?;
        }
    }
    core.changed();
    Ok(())
}

/// Returns true when Blender had to be started.
#[tauri::command(async)]
fn send_to_blender(core: Shared, items: Vec<blender::Item>, target: Option<u32>) -> Res<bool> {
    let exe = core.blender.as_ref().ok_or("Blender wasn't found. Install it, then restart Asset Library")?;
    blender::send(exe, &core.data, &items, target)
}

#[tauri::command(async)]
fn blender_windows(core: Shared) -> Blenders {
    Blenders {
        open: blender::open_blenders(&core.data),
        unlinked: blender::unlinked(&core.data),
        linking: core.blender.as_ref().is_some_and(|b| blender::linked(b)),
    }
}

#[derive(Serialize)]
struct Blenders {
    open: Vec<blender::Open>,
    unlinked: usize,
    linking: bool,
}

#[tauri::command(async)]
fn link_blender(core: Shared, on: bool) -> Res<()> {
    let exe = core.blender.as_ref().ok_or("Blender wasn't found")?;
    blender::set_linked(exe, &core.data, on)?;
    core.changed();
    Ok(())
}

/// key is only given when it changes. An empty one removes it.
#[tauri::command(async)]
fn save_ai(core: Shared, on: bool, key: Option<String>, skip: Vec<i64>) -> Res<()> {
    if let Some(k) = key {
        let entry = key_entry()?;
        if k.trim().is_empty() {
            let _ = entry.delete_credential();
        } else {
            entry.set_password(k.trim()).map_err(|e| format!("Windows couldn't save the key: {e}"))?;
        }
    }
    if on && ai_key().is_none() {
        return Err("Paste your Gemini key first".into());
    }
    {
        let db = lock(&core.db);
        db.execute("UPDATE roots SET ai_skip = 0", []).map_err(err)?;
        for id in skip {
            db.execute("UPDATE roots SET ai_skip = 1 WHERE id = ?", [id]).map_err(err)?;
        }
        db::set_setting(&db, "ai", if on { "on" } else { "off" })?;
    }
    core.note("");
    core.changed();
    Ok(())
}

#[tauri::command(async)]
fn set_preview(core: Shared, id: i64, preview: bool) -> Res<()> {
    lock(&core.db).execute("UPDATE assets SET preview_user = ? WHERE id = ?", params![preview, id]).map_err(err)?;
    core.changed();
    Ok(())
}

#[tauri::command(async)]
fn retry(core: Shared, id: i64) -> Res<()> {
    lock(&core.db)
        .execute("UPDATE assets SET status = 'pending', error = NULL, attempts = 0, model_src = NULL WHERE id = ?", [id])
        .map_err(err)?;
    core.changed();
    Ok(())
}

#[tauri::command(async)]
fn reveal(core: Shared, id: i64) -> Res<()> {
    let asset = db::asset(&lock(&core.db), id)?;
    let path = asset.source.unwrap_or(asset.path);
    if !Path::new(&path).exists() {
        return Err("That file isn't there anymore. Rescan to update the library".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{path}\"")).spawn().map_err(err)?;
    }
    Ok(())
}

/// 3D models are drawn by the app window, which asks for them one at a time.
/// What to hand over when an asset is dragged out of the window.
#[tauri::command(async)]
fn drag_files(core: Shared, id: i64) -> Res<Vec<PathBuf>> {
    let asset = db::asset(&lock(&core.db), id)?;
    Ok(companions::with_model(Path::new(&asset.path)))
}

#[tauri::command(async)]
fn next_model(core: Shared) -> Option<Asset> {
    let job = core.claim("kind IN ('model', 'material') AND (ext <> 'blend' OR model_src IS NOT NULL)")?;
    lock(&core.busy).remove(&job.id);
    let asset = db::asset(&lock(&core.db), job.id).ok();
    asset
}

#[tauri::command(async)]
fn finish_model(core: Shared, id: i64, mtime: i64, png: String, stats: pieces::Stats, split: Option<pieces::Split>) -> Res<()> {
    pieces::finish(&mut lock(&core.db), &core.data, id, mtime, &png, &stats, split)?;
    core.changed();
    Ok(())
}

#[tauri::command(async)]
fn split_info(core: Shared, id: i64) -> Res<pieces::SplitInfo> {
    pieces::info(&lock(&core.db), id)
}

#[tauri::command(async)]
fn arrange_pieces(core: Shared, id: i64, plan: Option<String>) -> Res<()> {
    pieces::arrange(&mut lock(&core.db), id, plan)?;
    core.changed();
    Ok(())
}

#[tauri::command(async)]
fn get_maps(core: Shared, id: i64, name: Option<String>) -> Res<Vec<pieces::MapFile>> {
    pieces::maps(&lock(&core.db), id, name.as_deref())
}

/// Where a piece's own .glb is kept once it has been made. It gets a new folder when the piece changes.
fn piece_path(core: &Core, id: i64) -> Res<PathBuf> {
    let a = db::asset(&lock(&core.db), id)?;
    let name: String = a.name.chars().map(|c| if c.is_control() || "\\/:*?\"<>|".contains(c) { '_' } else { c }).collect();
    Ok(core.data.join("cache").join("pieces").join(format!("{id}-{}", a.thumb)).join(format!("{name}.glb")))
}

#[tauri::command(async)]
fn piece_file(core: Shared, id: i64) -> Res<Option<PathBuf>> {
    Ok(Some(piece_path(&core, id)?).filter(|p| p.is_file()))
}

#[tauri::command(async)]
fn save_piece_file(core: Shared, request: tauri::ipc::Request<'_>) -> Res<PathBuf> {
    let id = request.headers().get("id").and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok()).ok_or("Missing piece id")?;
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else { return Err("Missing piece data".into()) };
    let path = piece_path(&core, id)?;
    fs::create_dir_all(path.parent().ok_or("Bad path")?).map_err(err)?;
    fs::write(&path, bytes).map_err(err)?;
    Ok(path)
}

/// Copies a finished piece to the place picked in the Save dialog.
#[tauri::command(async)]
fn export_piece(core: Shared, id: i64, dest: PathBuf) -> Res<()> {
    if !dest.extension().is_some_and(|e| e.eq_ignore_ascii_case("glb")) {
        return Err("Save the piece as a .glb file".into());
    }
    fs::copy(piece_path(&core, id)?, &dest).map_err(|e| format!("Couldn't save the piece: {e}"))?;
    Ok(())
}

#[tauri::command(async)]
fn fail_model(core: Shared, id: i64, message: String) {
    core.fail(id, &message);
    core.changed();
}

pub fn run() {
    let mut app = tauri::Builder::default();
    // A copy with its own data folder (used for testing) may run beside the normal one.
    if !testing() {
        app = app.plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
        }));
    }
    app.plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_drag::init())
        .setup(|app| {
            let data = match std::env::var_os("ASSET_LIBRARY_DATA") {
                Some(d) => PathBuf::from(d),
                None => app.path().app_local_data_dir()?,
            };
            fs::create_dir_all(data.join("cache"))?;
            fs::write(data.join("cache").join("drag.png"), include_bytes!("../icons/128x128.png"))?;
            let (touched, rx) = mpsc::channel();
            let core = Arc::new(Core {
                app: app.handle().clone(),
                db: Mutex::new(db::open(&data.join("library.db"))?),
                data,
                busy: Default::default(),
                scanning: Default::default(),
                scan_lock: Default::default(),
                blender: media::find_blender(),
                watcher: Default::default(),
                touched,
                ai_note: Default::default(),
            });
            core.allow(&core.data.join("cache"));
            {
                let db = lock(&core.db);
                let mut st = db.prepare("SELECT path FROM roots")?;
                for p in st.query_map([], |r| r.get::<_, String>(0))?.flatten() {
                    core.allow(Path::new(&p));
                }
            }
            core.reopen()?;
            app.manage(core.clone());
            for filter in ["kind = 'image'", "kind IN ('image', 'audio')", "ext = 'blend' AND model_src IS NULL"] {
                let core = core.clone();
                std::thread::spawn(move || core.work(filter));
            }
            // The script inside Blender is from whichever version turned the link on, so bring it up to date.
            if let Some(b) = core.blender.as_ref().filter(|b| !testing() && blender::linked(b)) {
                let _ = blender::set_linked(b, &core.data, true);
            }
            core.watch();
            let (a, b, c) = (core.clone(), core.clone(), core.clone());
            std::thread::spawn(move || a.follow(rx));
            std::thread::spawn(move || b.tint());
            std::thread::spawn(move || c.suggest());
            std::thread::spawn(move || core.scan(None));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            overview, query_assets, get_asset, split_info, arrange_pieces, get_maps, piece_file, save_piece_file, export_piece, add_paths, remove_root, rename_root, rescan, save_library, set_tags, set_style, add_tags, set_favorite, send_to_blender, blender_windows, link_blender, save_ai, set_preview, retry, reveal,
            next_model, finish_model, fail_model, drag_files
        ])
        .run(tauri::generate_context!())
        .expect("Asset Library couldn't start");
}
