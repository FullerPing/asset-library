//! Sends assets to Blender. A small script inside Blender watches a folder for them.
use crate::db::{err, Res};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Mutex,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// When Blender was last started. It takes a while before it can say that it's open.
static STARTED: Mutex<Option<Instant>> = Mutex::new(None);
const SCRIPT: &str = include_str!("link.py");

#[derive(Serialize, Deserialize)]
pub struct SentFile {
    path: String,
    /// Which texture map this is, or "model".
    kind: String,
    #[serde(default)]
    alpha: bool,
}
#[derive(Serialize, Deserialize)]
pub struct Item {
    name: String,
    kind: String,
    files: Vec<SentFile>,
}

fn inbox(data: &Path) -> PathBuf {
    data.join("blender")
}

pub fn script(data: &Path) -> Res<String> {
    // A JSON string is also a valid Python string.
    Ok(SCRIPT.replace("__INBOX__", &serde_json::to_string(&inbox(data).to_string_lossy()).map_err(err)?))
}

/// True when a Blender with the link is open. Each one keeps its own file open, so it can't be deleted.
fn is_open(dir: &Path) -> bool {
    let Ok(files) = fs::read_dir(dir) else { return false };
    let mut open = false;
    for f in files.flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "open")) {
        open |= fs::remove_file(f).is_err();
    }
    open
}

/// Returns true when it had to start Blender.
pub fn send(blender: &Path, data: &Path, items: &[Item]) -> Res<bool> {
    for f in items.iter().flat_map(|i| &i.files) {
        if !Path::new(&f.path).is_file() {
            return Err(format!("{} isn't there anymore", f.path));
        }
    }
    let dir = inbox(data);
    fs::create_dir_all(&dir).map_err(err)?;
    let mut started = STARTED.lock().unwrap_or_else(|e| e.into_inner());
    let open = is_open(&dir);
    if open {
        *started = None;
    }
    let start = !open && started.is_none_or(|t| t.elapsed() > Duration::from_secs(30));
    if start {
        // Leftovers from a Blender that closed early shouldn't turn up in this one.
        for f in fs::read_dir(&dir).map_err(err)?.flatten().filter(|f| f.path().extension().is_some_and(|e| e == "json" || e == "taken")) {
            let _ = fs::remove_file(f.path());
        }
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_err(err)?.as_nanos();
    let tmp = dir.join(format!("{now}.tmp"));
    fs::write(&tmp, serde_json::json!({ "items": items }).to_string()).map_err(err)?;
    fs::rename(&tmp, dir.join(format!("{now}.json"))).map_err(err)?;
    if start {
        let py = dir.join("link.py");
        fs::write(&py, script(data)?).map_err(err)?;
        Command::new(blender)
            .arg("--python")
            .arg(py)
            .args(["--", "asset-library-fresh"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Couldn't start Blender: {e}"))?;
        *started = Some(Instant::now());
    }
    Ok(start)
}

/// Where the link goes so that every Blender the user opens has it.
fn startup_file(blender: &Path) -> Option<PathBuf> {
    let folder = blender.parent()?.file_name()?.to_string_lossy().to_string();
    let version = folder.strip_prefix("Blender ")?;
    let base = PathBuf::from(std::env::var_os("APPDATA")?).join("Blender Foundation").join("Blender");
    Some(base.join(version).join("scripts").join("startup").join("asset_library_link.py"))
}
pub fn linked(blender: &Path) -> bool {
    startup_file(blender).is_some_and(|f| f.is_file())
}
pub fn set_linked(blender: &Path, data: &Path, on: bool) -> Res<()> {
    let file = startup_file(blender).ok_or("Blender's settings folder wasn't found")?;
    if on {
        fs::create_dir_all(file.parent().ok_or("Bad path")?).map_err(err)?;
        fs::write(&file, script(data)?).map_err(err)
    } else if file.is_file() {
        fs::remove_file(&file).map_err(err)
    } else {
        Ok(())
    }
}
