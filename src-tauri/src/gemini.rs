//! Optional style and tag suggestions from Gemini Decision 2. It answers fixed questions about a
//! preview picture, so it can only ever pick from the lists below.
use crate::db::{self, err, Res, KIND_ORDER, VISIBLE};
use base64::{engine::general_purpose::STANDARD, Engine};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Map, Value};
use std::{io::Cursor, path::Path, time::Duration};

pub const DAILY: i64 = 5000;
/// Below this the style is only suggested, and shown under Needs review.
const SURE: f64 = 0.6;
const TAG_SURE: f64 = 0.8;

const STYLES: [(&str, &str); 8] = [
    ("Low-poly", "Visible flat facets and few polygons, with plain colors."),
    ("Stylized", "Smooth, simplified or exaggerated shapes, without being realistic."),
    ("Realistic", "Looks like a photo or a real object, with natural proportions and detail."),
    ("Cartoon", "Drawn or toy-like, with bold colors, outlines or faces."),
    ("Voxel", "Built from small cubes."),
    ("Pixel art", "Low-resolution art with visible square pixels."),
    ("Hand-painted", "Visible brush strokes or painted light and shadow."),
    ("Flat", "Simple flat shapes, such as icons, logos and interface parts."),
];
const OBJECTS: [&str; 34] = [
    "animal", "character", "creature", "vehicle", "boat", "building", "furniture", "food", "plant", "tree", "flower", "rock", "crystal", "weapon", "tool",
    "machine", "container", "decoration", "sign", "light", "toy", "clothing", "instrument", "fence", "stairs", "treasure", "nautical", "sci-fi", "fantasy",
    "medieval", "party", "winter", "spooky", "outdoor",
];
const SURFACES: [&str; 25] = [
    "wood", "metal", "stone", "brick", "concrete", "fabric", "leather", "plastic", "glass", "tiles", "plaster", "grass", "ground", "sand", "snow", "water",
    "rust", "pattern", "icon", "button", "logo", "text", "background", "character", "effect",
];

fn questions(kind: &str) -> Value {
    let mut q = Map::new();
    let styles: Map<String, Value> = STYLES.iter().map(|s| (s.0.to_string(), s.1.into())).collect();
    q.insert("style".into(), json!({ "type": "choice", "instructions": "Which art style fits this game asset best?", "criteria": styles }));
    let model = kind == "model";
    for tag in if model { &OBJECTS[..] } else { &SURFACES[..] } {
        let ask = if model {
            format!("Would someone looking for \"{tag}\" game assets expect to find this object?")
        } else {
            format!("Would someone looking for \"{tag}\" textures or game art expect to find this picture?")
        };
        q.insert(tag.to_string(), json!({ "type": "noul", "instructions": ask }));
    }
    q.into()
}

pub enum Problem {
    /// The key was refused, so asking again won't help until it changes.
    Key,
    /// Too many requests for now.
    Busy,
    /// Google can't be reached or is having trouble.
    Down,
    /// This asset can't be answered.
    Asset,
}

/// The preview on plain grey, because see-through parts could be read as black.
fn picture(path: &Path) -> Res<String> {
    let top = image::open(path).map_err(err)?.to_rgba8();
    let mut img = image::RgbaImage::from_pixel(top.width(), top.height(), image::Rgba([205, 208, 212, 255]));
    image::imageops::overlay(&mut img, &top, 0, 0);
    let mut out = Cursor::new(vec![]);
    img.write_to(&mut out, image::ImageFormat::Png).map_err(err)?;
    Ok(STANDARD.encode(out.into_inner()))
}

pub fn ask(base: &str, key: &str, name: &str, kind: &str, thumb: &Path) -> Result<Value, Problem> {
    let image = picture(thumb).map_err(|_| Problem::Asset)?;
    let body = json!({
        "model": "gemini-decision-2",
        "input": [
            { "type": "text", "text": format!("Preview of a game asset ({kind}) with the file name \"{name}\".") },
            { "type": "image", "data": image, "mime_type": "image/png", "resolution": "low" }
        ],
        "questions": questions(kind)
    });
    let sent = ureq::post(&format!("{base}/v1beta/decisions")).set("x-goog-api-key", key).timeout(Duration::from_secs(40)).send_json(body);
    match sent {
        Ok(r) => r.into_json().map_err(|_| Problem::Down),
        Err(ureq::Error::Status(429, _)) => Err(Problem::Busy),
        Err(ureq::Error::Status(401 | 403, _)) => Err(Problem::Key),
        // A wrong key also comes back as 400, with a reason in the text.
        Err(ureq::Error::Status(400, r)) => Err(if r.into_string().unwrap_or_default().contains("API_KEY") { Problem::Key } else { Problem::Asset }),
        Err(ureq::Error::Status(c, _)) if c < 500 && c != 404 => Err(Problem::Asset),
        Err(_) => Err(Problem::Down),
    }
}

/// Saves the answers. A style the user picked is never replaced.
pub fn apply(db: &mut Connection, id: i64, reply: &Value) -> Res<()> {
    let answers = reply["answers"].as_object().ok_or("Gemini sent an unexpected answer")?;
    if let Some(style) = answers.get("style").and_then(|s| s["choice"].as_str()).filter(|s| STYLES.iter().any(|k| k.0 == *s)) {
        let sure = answers["style"]["confidence"].as_f64().unwrap_or(0.0) >= SURE;
        let column = if sure { "style" } else { "style_hint" };
        db.execute(&format!("UPDATE assets SET {column} = ? WHERE id = ? AND style IS NULL"), params![style, id]).map_err(err)?;
    }
    let tags: Vec<String> = answers.iter().filter(|(_, v)| v["noul"].as_f64().unwrap_or(0.0) >= TAG_SURE).map(|(k, _)| k.clone()).collect();
    db::add_tags(db, &[id], &tags)?;
    finish(db, id, 1)
}
pub fn finish(db: &Connection, id: i64, state: i64) -> Res<()> {
    db.execute("UPDATE assets SET ai = ? WHERE id = ?", params![state, id]).map(|_| ()).map_err(err)
}

fn waiting() -> String {
    format!("{VISIBLE} AND ai = 0 AND thumb <> 0 AND status = 'ready' AND kind <> 'audio' AND root_id NOT IN (SELECT id FROM roots WHERE ai_skip = 1)")
}
pub fn left(db: &Connection) -> Res<i64> {
    db.query_row(&format!("SELECT count(*) FROM assets WHERE {}", waiting()), [], |r| r.get(0)).map_err(err)
}
pub fn next(db: &Connection) -> Res<Option<(i64, String, String)>> {
    let sql = format!("SELECT a.id, a.name, a.kind FROM assets a WHERE {} ORDER BY {KIND_ORDER}, a.id LIMIT 1", waiting());
    db.query_row(&sql, [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional().map_err(err)
}

/// Counts today's requests. Google's day starts at midnight Pacific time.
pub fn used_today(db: &Connection, add: i64) -> Res<i64> {
    let day: String = db.query_row("SELECT date('now', '-8 hours')", [], |r| r.get(0)).map_err(err)?;
    let before = db::setting(db, "ai_used").and_then(|v| v.strip_prefix(&format!("{day} "))?.parse::<i64>().ok()).unwrap_or(0);
    if add > 0 {
        db::set_setting(db, "ai_used", &format!("{day} {}", before + add))?;
    }
    Ok(before + add)
}
