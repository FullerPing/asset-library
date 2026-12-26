//! SQLite index: schema, search and small lookups.
use rusqlite::{functions::FunctionFlags, params, params_from_iter, types::Value, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub type Res<T> = Result<T, String>;
pub fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

pub fn open(path: &Path) -> Res<Connection> {
    let db = Connection::open(path).map_err(err)?;
    init(&db)?;
    Ok(db)
}

pub fn init(db: &Connection) -> Res<()> {
    // SQLite's own LIKE only ignores case for A to Z.
    db.create_scalar_function("fold", 1, FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC, |c| {
        Ok(c.get::<Option<String>>(0)?.map(|s| s.to_lowercase()))
    })
    .map_err(err)?;
    db.execute_batch(
        "PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON;
        CREATE TABLE IF NOT EXISTS roots (
            id INTEGER PRIMARY KEY, path TEXT NOT NULL UNIQUE COLLATE NOCASE, managed INTEGER NOT NULL DEFAULT 0);
        CREATE TABLE IF NOT EXISTS assets (
            id INTEGER PRIMARY KEY,
            root_id INTEGER NOT NULL REFERENCES roots(id) ON DELETE CASCADE,
            path TEXT NOT NULL UNIQUE COLLATE NOCASE,
            name TEXT NOT NULL, ext TEXT NOT NULL, kind TEXT NOT NULL,
            size INTEGER NOT NULL, mtime INTEGER NOT NULL,
            added INTEGER NOT NULL DEFAULT (unixepoch()),
            missing INTEGER NOT NULL DEFAULT 0,
            status TEXT NOT NULL DEFAULT 'pending', error TEXT, attempts INTEGER NOT NULL DEFAULT 0,
            style TEXT, model_src TEXT, thumb INTEGER NOT NULL DEFAULT 0,
            width INTEGER, height INTEGER, alpha INTEGER,
            triangles INTEGER, vertices INTEGER, dim_x REAL, dim_y REAL, dim_z REAL, unit TEXT,
            materials INTEGER, textures INTEGER, max_texture INTEGER, rigged INTEGER, animated INTEGER,
            duration REAL, sample_rate INTEGER, channels INTEGER, peaks TEXT);
        CREATE INDEX IF NOT EXISTS assets_kind ON assets(kind, missing);
        CREATE INDEX IF NOT EXISTS assets_status ON assets(status);
        CREATE INDEX IF NOT EXISTS assets_root ON assets(root_id);
        CREATE INDEX IF NOT EXISTS assets_moved ON assets(name, ext, size, mtime);
        CREATE TABLE IF NOT EXISTS tags (
            asset_id INTEGER NOT NULL REFERENCES assets(id) ON DELETE CASCADE,
            tag TEXT NOT NULL COLLATE NOCASE, PRIMARY KEY (asset_id, tag)) WITHOUT ROWID;
        CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);",
    )
    .map_err(err)?;
    let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0)).map_err(err)?;
    if version < 1 {
        // Pieces of a split file point at it with parent_id. Texture maps point at their material with set_id.
        db.execute_batch(
            "BEGIN;
            ALTER TABLE assets ADD COLUMN parent_id INTEGER REFERENCES assets(id) ON DELETE CASCADE;
            ALTER TABLE assets ADD COLUMN piece_keys TEXT;
            ALTER TABLE assets ADD COLUMN split TEXT;
            ALTER TABLE assets ADD COLUMN units TEXT;
            ALTER TABLE assets ADD COLUMN plan TEXT;
            ALTER TABLE assets ADD COLUMN set_id INTEGER REFERENCES assets(id) ON DELETE SET NULL;
            ALTER TABLE assets ADD COLUMN map_base TEXT;
            ALTER TABLE assets ADD COLUMN map_type TEXT;
            CREATE INDEX assets_parent ON assets(parent_id);
            CREATE INDEX assets_set ON assets(set_id);
            UPDATE assets SET status = 'pending', attempts = 0 WHERE kind = 'model' AND status = 'ready';
            PRAGMA user_version = 1;
            COMMIT;",
        )
        .map_err(err)?;
    }
    if version < 2 {
        // preview is worked out from the file's name and folder. preview_user is the user's own choice and wins.
        db.execute_batch(
            "BEGIN;
            ALTER TABLE assets ADD COLUMN preview INTEGER NOT NULL DEFAULT 0;
            ALTER TABLE assets ADD COLUMN preview_user INTEGER;
            PRAGMA user_version = 2;
            COMMIT;",
        )
        .map_err(err)?;
    }
    if version < 3 {
        // hue and sat colour the tile behind an asset. tint_of is the thumb they were read from.
        // ai: 0 waiting for Gemini, 1 done, 2 refused. style_hint is a guess it wasn't sure about.
        db.execute_batch(
            "BEGIN;
            ALTER TABLE assets ADD COLUMN hue REAL;
            ALTER TABLE assets ADD COLUMN sat REAL;
            ALTER TABLE assets ADD COLUMN tint_of INTEGER;
            ALTER TABLE assets ADD COLUMN favorite INTEGER NOT NULL DEFAULT 0;
            ALTER TABLE assets ADD COLUMN ai INTEGER NOT NULL DEFAULT 0;
            ALTER TABLE assets ADD COLUMN style_hint TEXT;
            ALTER TABLE roots ADD COLUMN ai_skip INTEGER NOT NULL DEFAULT 0;
            PRAGMA user_version = 3;
            COMMIT;",
        )
        .map_err(err)?;
    }
    if version < 4 {
        // Material thumbnails are flat now instead of a ball, so they're drawn again.
        db.execute_batch(
            "BEGIN;
            UPDATE assets SET status = 'pending', attempts = 0 WHERE kind = 'material' AND status = 'ready';
            PRAGMA user_version = 4;
            COMMIT;",
        )
        .map_err(err)?;
    }
    if version < 5 {
        // The user's own name for a project. The folder on disk keeps its name.
        db.execute_batch("BEGIN; ALTER TABLE roots ADD COLUMN label TEXT; PRAGMA user_version = 5; COMMIT;").map_err(err)?;
    }
    if version < 6 {
        // synced says that a folder's files are matched up, so a scan that finds nothing new can stop there.
        // It is cleared as soon as a file is hidden or moves, or turns out to be a render in an "out" folder.
        db.execute_batch(
            "BEGIN;
            ALTER TABLE roots ADD COLUMN synced TEXT;
            CREATE TRIGGER assets_unsynced AFTER UPDATE OF root_id, path, missing, alpha ON assets
            WHEN old.parent_id IS NULL AND old.kind <> 'material' AND (old.root_id <> new.root_id OR old.path <> new.path
                OR old.missing <> new.missing OR (old.alpha IS NOT new.alpha AND new.path LIKE '%\\out\\%'))
            BEGIN
                UPDATE roots SET synced = NULL WHERE id IN (old.root_id, new.root_id) AND synced IS NOT NULL;
            END;
            PRAGMA user_version = 6;
            COMMIT;",
        )
        .map_err(err)?;
    }
    Ok(())
}

/// What the library lists: files that were split are replaced by their pieces, and maps by their material.
/// Preview renders of other assets are kept out of the way too.
pub const VISIBLE: &str = "missing = 0 AND set_id IS NULL AND coalesce(split, '') NOT IN ('auto', 'user') AND coalesce(preview_user, preview) = 0";
pub const PREVIEWS: &str = "missing = 0 AND set_id IS NULL AND coalesce(preview_user, preview) = 1";

/// Models first, then materials, images and sounds.
pub const KIND_ORDER: &str = "CASE a.kind WHEN 'model' THEN 0 WHEN 'material' THEN 1 WHEN 'image' THEN 2 ELSE 3 END";

pub fn setting(db: &Connection, key: &str) -> Option<String> {
    db.query_row("SELECT value FROM settings WHERE key = ?", [key], |r| r.get(0)).optional().ok().flatten()
}
pub fn set_setting(db: &Connection, key: &str, value: &str) -> Res<()> {
    db.execute("INSERT INTO settings VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = ?2", params![key, value])
        .map_err(err)?;
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Asset {
    pub id: i64,
    pub path: String,
    pub name: String,
    pub ext: String,
    pub kind: String,
    pub size: i64,
    pub mtime: i64,
    pub status: String,
    pub error: Option<String>,
    pub style: Option<String>,
    pub model_src: Option<String>,
    /// Changes whenever the thumbnail does. 0 means there is none.
    pub thumb: i64,
    pub parent_id: Option<i64>,
    pub piece_keys: Option<String>,
    pub split: Option<String>,
    pub preview: bool,
    /// The real file behind a piece or material.
    pub source: Option<String>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub alpha: Option<bool>,
    pub triangles: Option<i64>,
    pub vertices: Option<i64>,
    pub dims: Option<[f64; 3]>,
    pub unit: Option<String>,
    pub materials: Option<i64>,
    pub textures: Option<i64>,
    pub max_texture: Option<i64>,
    pub rigged: Option<bool>,
    pub animated: Option<bool>,
    pub duration: Option<f64>,
    pub sample_rate: Option<i64>,
    pub channels: Option<i64>,
    pub peaks: Option<String>,
    pub hue: Option<f64>,
    pub sat: Option<f64>,
    pub favorite: bool,
    pub style_hint: Option<String>,
    pub tags: Vec<String>,
}

const COLS: &str = "a.*, (SELECT group_concat(tag, char(31)) FROM tags WHERE asset_id = a.id) AS tag_list,
    coalesce((SELECT p.path FROM assets p WHERE p.id = a.parent_id), (SELECT m.path FROM assets m WHERE m.set_id = a.id ORDER BY m.map_type LIMIT 1)) AS source,
    coalesce(a.model_src, (SELECT p.model_src FROM assets p WHERE p.id = a.parent_id)) AS model_file";

fn row(r: &Row) -> rusqlite::Result<Asset> {
    let dims = match (r.get::<_, Option<f64>>("dim_x")?, r.get::<_, Option<f64>>("dim_y")?, r.get::<_, Option<f64>>("dim_z")?) {
        (Some(x), Some(y), Some(z)) => Some([x, y, z]),
        _ => None,
    };
    Ok(Asset {
        id: r.get("id")?,
        path: r.get("path")?,
        name: r.get("name")?,
        ext: r.get("ext")?,
        kind: r.get("kind")?,
        size: r.get("size")?,
        mtime: r.get("mtime")?,
        status: r.get("status")?,
        error: r.get("error")?,
        style: r.get("style")?,
        model_src: r.get("model_file")?,
        parent_id: r.get("parent_id")?,
        piece_keys: r.get("piece_keys")?,
        split: r.get("split")?,
        preview: r.get::<_, Option<bool>>("preview_user")?.unwrap_or(r.get("preview")?),
        source: r.get("source")?,
        thumb: r.get("thumb")?,
        width: r.get("width")?,
        height: r.get("height")?,
        alpha: r.get("alpha")?,
        triangles: r.get("triangles")?,
        vertices: r.get("vertices")?,
        dims,
        unit: r.get("unit")?,
        materials: r.get("materials")?,
        textures: r.get("textures")?,
        max_texture: r.get("max_texture")?,
        rigged: r.get("rigged")?,
        animated: r.get("animated")?,
        duration: r.get("duration")?,
        sample_rate: r.get("sample_rate")?,
        channels: r.get("channels")?,
        peaks: r.get("peaks")?,
        hue: r.get("hue")?,
        sat: r.get("sat")?,
        favorite: r.get("favorite")?,
        style_hint: r.get("style_hint")?,
        tags: r.get::<_, Option<String>>("tag_list")?.map(|t| t.split('\u{1f}').map(String::from).collect()).unwrap_or_default(),
    })
}

pub fn asset(db: &Connection, id: i64) -> Res<Asset> {
    db.query_row(&format!("SELECT {COLS} FROM assets a WHERE a.id = ?"), [id], row).map_err(err)
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Query {
    pub text: String,
    pub kind: Option<String>,
    pub root_id: Option<i64>,
    pub style: Option<String>,
    pub tag: Option<String>,
    /// Lists only the hidden preview renders.
    pub previews: bool,
    pub favorites: bool,
    /// Lists only assets whose style Gemini wasn't sure about.
    pub review: bool,
    /// Range over the kind's main number: triangles, longest image side or seconds.
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub sort: String,
    pub desc: bool,
    pub offset: i64,
    pub limit: i64,
}

#[derive(Serialize)]
pub struct Page {
    pub total: i64,
    pub items: Vec<Asset>,
}

pub fn query(db: &Connection, q: &Query) -> Res<Page> {
    let mut cond = vec![if q.previews { PREVIEWS } else { VISIBLE }.to_string()];
    let mut args: Vec<Value> = vec![];
    if q.favorites {
        cond.push("a.favorite = 1".into());
    }
    if q.review {
        cond.push("a.style_hint IS NOT NULL".into());
    }
    for word in q.text.split_whitespace() {
        let word = word.to_lowercase().replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
        args.push(format!("%{word}%").into());
        let n = args.len();
        cond.push(format!(
            "(fold(a.path) LIKE ?{n} ESCAPE '\\' OR fold(a.style) LIKE ?{n} ESCAPE '\\' OR EXISTS (SELECT 1 FROM tags t WHERE t.asset_id = a.id AND fold(t.tag) LIKE ?{n} ESCAPE '\\'))"
        ));
    }
    if let Some(k) = &q.kind {
        args.push(k.clone().into());
        cond.push(format!("a.kind = ?{}", args.len()));
        let measure = match k.as_str() {
            "model" => "a.triangles",
            "image" | "material" => "max(a.width, a.height)",
            _ => "a.duration",
        };
        if let Some(v) = q.min {
            args.push(v.into());
            cond.push(format!("{measure} >= ?{}", args.len()));
        }
        if let Some(v) = q.max {
            args.push(v.into());
            cond.push(format!("{measure} < ?{}", args.len()));
        }
    }
    if let Some(r) = q.root_id {
        args.push(r.into());
        cond.push(format!("a.root_id = ?{}", args.len()));
    }
    if let Some(s) = &q.style {
        args.push(s.clone().into());
        cond.push(format!("a.style = ?{} COLLATE NOCASE", args.len()));
    }
    if let Some(t) = &q.tag {
        args.push(t.clone().into());
        cond.push(format!("EXISTS (SELECT 1 FROM tags t WHERE t.asset_id = a.id AND t.tag = ?{})", args.len()));
    }
    let col = match q.sort.as_str() {
        "size" => "a.size",
        "modified" => "a.mtime",
        "added" => "a.added",
        "triangles" => "a.triangles",
        "resolution" => "a.width * a.height",
        "duration" => "a.duration",
        "style" => "a.style COLLATE NOCASE",
        "kind" => KIND_ORDER,
        _ => "a.name COLLATE NOCASE",
    };
    let dir = if q.desc { "DESC" } else { "ASC" };
    let cond = cond.join(" AND ");
    let total = db
        .query_row(&format!("SELECT count(*) FROM assets a WHERE {cond}"), params_from_iter(args.iter()), |r| r.get(0))
        .map_err(err)?;
    // Assets without the sorted value always go last.
    let sql = format!(
        "SELECT {COLS} FROM assets a WHERE {cond} ORDER BY ({col}) IS NULL, {col} {dir}, a.name COLLATE NOCASE, a.id LIMIT {} OFFSET {}",
        q.limit.max(1),
        q.offset.max(0)
    );
    let mut st = db.prepare(&sql).map_err(err)?;
    let items = st.query_map(params_from_iter(args.iter()), row).map_err(err)?.collect::<Result<_, _>>().map_err(err)?;
    Ok(Page { total, items })
}

/// Gives a project the user's own name, or its folder's name back when empty.
pub fn rename_root(db: &Connection, id: i64, name: &str) -> Res<()> {
    let name = name.trim();
    db.execute("UPDATE roots SET label = ?1 WHERE id = ?2", params![(!name.is_empty()).then_some(name), id]).map(|_| ()).map_err(err)
}

pub fn set_tags(db: &mut Connection, id: i64, tags: &[String]) -> Res<()> {
    let tx = db.transaction().map_err(err)?;
    tx.execute("DELETE FROM tags WHERE asset_id = ?", [id]).map_err(err)?;
    for t in tags.iter().map(|t| t.trim()).filter(|t| !t.is_empty()) {
        tx.execute("INSERT OR IGNORE INTO tags (asset_id, tag) VALUES (?, ?)", params![id, t]).map_err(err)?;
    }
    tx.commit().map_err(err)
}

/// Adds tags to several assets and keeps the ones they have.
pub fn add_tags(db: &mut Connection, ids: &[i64], tags: &[String]) -> Res<()> {
    let tx = db.transaction().map_err(err)?;
    for id in ids {
        for t in tags.iter().map(|t| t.trim()).filter(|t| !t.is_empty()) {
            tx.execute("INSERT OR IGNORE INTO tags (asset_id, tag) VALUES (?, ?)", params![id, t]).map_err(err)?;
        }
    }
    tx.commit().map_err(err)
}
