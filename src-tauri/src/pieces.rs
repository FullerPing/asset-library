//! Splitting one file into several library entries, and finding the texture maps for a model.
use crate::{
    db::{self, err, Res},
    media, scan,
};
use base64::Engine;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, path::Path};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub triangles: i64,
    pub vertices: i64,
    pub dims: [f64; 3],
    pub unit: String,
    pub materials: i64,
    pub textures: i64,
    pub max_texture: i64,
    pub rigged: bool,
    pub animated: bool,
}

#[derive(Deserialize)]
pub struct Piece {
    pub name: String,
    pub keys: Vec<String>,
    pub tags: Vec<String>,
    pub png: String,
    pub stats: Stats,
}

/// state: "auto" or "user" when split, "offer" when it could be, "whole" when the user said no.
#[derive(Deserialize)]
pub struct Split {
    pub state: Option<String>,
    pub units: String,
    pub plan: String,
    /// The saved arrangement this drawing started from.
    #[serde(default)]
    pub from: Option<String>,
    pub pieces: Vec<Piece>,
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(1)
}

fn save_preview(tx: &Connection, data: &Path, id: i64, png: &str, s: &Stats) -> Res<()> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(png).map_err(err)?;
    let img = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png).map_err(err)?;
    media::save_thumb(&img, data, id)?;
    tx.execute(
        "UPDATE assets SET status = 'ready', error = NULL, thumb = ?, triangles = ?, vertices = ?, dim_x = ?, dim_y = ?, dim_z = ?,
         unit = ?, materials = ?, textures = ?, max_texture = ?, rigged = ?, animated = ? WHERE id = ?",
        params![now(), s.triangles, s.vertices, s.dims[0], s.dims[1], s.dims[2], s.unit, s.materials, s.textures, s.max_texture, s.rigged, s.animated, id],
    )
    .map_err(err)?;
    Ok(())
}

pub fn finish(db: &mut Connection, data: &Path, id: i64, mtime: i64, png: &str, stats: &Stats, split: Option<Split>) -> Res<()> {
    let tx = db.transaction().map_err(err)?;
    type Head = (String, String, i64, i64, Option<String>, Option<String>);
    let head: Option<Head> = tx
        .query_row("SELECT path, ext, root_id, size, split, plan FROM assets WHERE id = ? AND mtime = ?", params![id, mtime], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))
        })
        .optional()
        .map_err(err)?;
    // The file changed while it was being drawn, so it is already waiting for another turn.
    let Some((path, ext, root, size, before, saved)) = head else { return Ok(()) };
    save_preview(&tx, data, id, png, stats)?;
    if let Some(split) = split {
        let chosen = |s: &Option<String>| matches!(s.as_deref(), Some("user" | "whole"));
        let outdated = split.from.is_some() && split.from != saved;
        if chosen(&before) && (before != split.state || outdated) {
            // The user changed the split while this preview was being made.
            tx.execute("UPDATE assets SET status = 'pending', attempts = 0 WHERE id = ?", [id]).map_err(err)?;
            return tx.commit().map_err(err);
        }
        tx.execute("UPDATE assets SET split = ?, units = ?, plan = ? WHERE id = ?", params![split.state, split.units, split.plan, id]).map_err(err)?;
        let mut old: Vec<(i64, String, String)> = {
            let mut st = tx.prepare("SELECT id, name, piece_keys FROM assets WHERE parent_id = ?").map_err(err)?;
            let rows = st.query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(err)?;
            rows.collect::<Result<_, _>>().map_err(err)?
        };
        // Free every name first, so pieces can swap names.
        tx.execute("UPDATE assets SET path = path || '#' || id WHERE parent_id = ?", [id]).map_err(err)?;
        let mut used = HashSet::new();
        for p in &split.pieces {
            let mut name = p.name.trim().to_string();
            let mut n = 2;
            while !used.insert(name.to_lowercase()) {
                name = format!("{} {n}", p.name.trim());
                n += 1;
            }
            let keys = serde_json::to_string(&p.keys).map_err(err)?;
            let full = format!("{path}#{name}");
            // The same objects or the same name means the same piece, so its tags and style stay.
            let found = old.iter().position(|o| o.2 == keys).or_else(|| old.iter().position(|o| o.1.eq_ignore_ascii_case(&name)));
            let pid = if let Some(i) = found {
                let pid = old.swap_remove(i).0;
                tx.execute(
                    "UPDATE assets SET path = ?, name = ?, piece_keys = ?, size = ?, mtime = ? WHERE id = ?",
                    params![full, name, keys, size, mtime, pid],
                )
                .map_err(err)?;
                pid
            } else {
                tx.execute(
                    "INSERT INTO assets (root_id, path, name, ext, kind, size, mtime, parent_id, piece_keys, status) VALUES (?, ?, ?, ?, 'model', ?, ?, ?, ?, 'ready')",
                    params![root, full, name, ext, size, mtime, id, keys],
                )
                .map_err(err)?;
                let pid = tx.last_insert_rowid();
                for t in &p.tags {
                    tx.execute("INSERT OR IGNORE INTO tags (asset_id, tag) VALUES (?, ?)", params![pid, t]).map_err(err)?;
                }
                pid
            };
            save_preview(&tx, data, pid, &p.png, &p.stats)?;
        }
        for o in old {
            tx.execute("DELETE FROM assets WHERE id = ?", [o.0]).map_err(err)?;
        }
    } else {
        // A material: its resolution is that of its largest map.
        tx.execute("UPDATE assets SET width = max_texture, height = max_texture WHERE id = ?", [id]).map_err(err)?;
    }
    tx.commit().map_err(err)
}

#[derive(Serialize)]
pub struct SplitInfo {
    pub id: i64,
    pub name: String,
    pub state: Option<String>,
    pub units: String,
    pub plan: String,
}

pub fn info(db: &Connection, id: i64) -> Res<SplitInfo> {
    db.query_row("SELECT id, name, split, coalesce(units, '[]'), coalesce(plan, '[]') FROM assets WHERE id = ?", [id], |r| {
        Ok(SplitInfo { id: r.get(0)?, name: r.get(1)?, state: r.get(2)?, units: r.get(3)?, plan: r.get(4)? })
    })
    .map_err(err)
}

/// Saves the user's own arrangement (Some), or puts the file back together (None).
pub fn arrange(db: &mut Connection, id: i64, plan: Option<String>) -> Res<()> {
    let tx = db.transaction().map_err(err)?;
    if let Some(plan) = plan {
        tx.execute("UPDATE assets SET split = 'user', plan = ?, status = 'pending', error = NULL, attempts = 0 WHERE id = ?", params![plan, id])
            .map_err(err)?;
    } else {
        tx.execute("DELETE FROM assets WHERE parent_id = ?", [id]).map_err(err)?;
        tx.execute("UPDATE assets SET split = 'whole' WHERE id = ?", [id]).map_err(err)?;
    }
    tx.commit().map_err(err)
}

#[derive(Serialize)]
pub struct MapFile {
    pub id: i64,
    pub path: String,
    pub kind: String,
    pub width: Option<i64>,
    pub height: Option<i64>,
}

/// The maps of a material, or loose textures near a model that carry its name (or the given piece's name).
pub fn maps(db: &Connection, id: i64, name: Option<&str>) -> Res<Vec<MapFile>> {
    let a = db::asset(db, id)?;
    let list = |cond: &str, arg: &dyn rusqlite::ToSql| -> Res<Vec<MapFile>> {
        let mut st = db
            .prepare(&format!("SELECT id, path, map_type, width, height FROM assets WHERE kind = 'image' AND missing = 0 AND {cond} ORDER BY path"))
            .map_err(err)?;
        let rows = st
            .query_map([arg], |r| Ok(MapFile { id: r.get(0)?, path: r.get(1)?, kind: r.get(2)?, width: r.get(3)?, height: r.get(4)? }))
            .map_err(err)?;
        rows.collect::<Result<_, _>>().map_err(err)
    };
    if a.kind == "material" {
        return list("set_id = ?", &id);
    }
    let file = a.source.unwrap_or(a.path);
    let dir = Path::new(&file).parent().unwrap_or(Path::new(""));
    let near = dir.parent().unwrap_or(dir);
    let mut seen = HashSet::new();
    let mut found = list("map_type IS NOT NULL AND map_base = ? COLLATE NOCASE", &name.unwrap_or(&a.name))?;
    // Textures beside the model win over ones in neighbouring folders.
    found.sort_by_key(|m| !scan::contains(dir, Path::new(&m.path)));
    found.retain(|m| scan::contains(near, Path::new(&m.path)) && seen.insert(m.kind.clone()));
    Ok(found)
}
