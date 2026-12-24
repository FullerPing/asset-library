//! Sends assets to Blender. A small script inside Blender watches a folder for them.
use crate::db::{err, Res};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

/// Keeps a command-line tool from flashing a console window.
const NO_WINDOW: u32 = 0x0800_0000;
/// The Blender this app started. It takes a while before it can say that it's open.
static STARTED: Mutex<Option<Child>> = Mutex::new(None);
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

/// An open Blender with the link, as shown when choosing where to send.
#[derive(Serialize)]
pub struct Open {
    id: u32,
    name: String,
    detail: String,
}

/// Each Blender keeps its own file open, so it can't be deleted. The one used last comes first.
pub fn open_blenders(data: &Path) -> Vec<Open> {
    let Ok(files) = fs::read_dir(inbox(data)) else { return vec![] };
    let found: Vec<(u32, PathBuf)> = files
        .flatten()
        .map(|f| f.path())
        .filter(|p| p.extension().is_some_and(|e| e == "open") && fs::remove_file(p).is_err())
        .filter_map(|p| Some((p.file_stem()?.to_str()?.parse().ok()?, p)))
        .collect();
    let ids: Vec<u32> = found.iter().map(|f| f.0).collect();
    front_to_back(&ids)
        .into_iter()
        .filter_map(|id| {
            // The Blender writes its file's name, then a few details.
            let text = fs::read_to_string(&found.iter().find(|f| f.0 == id)?.1).unwrap_or_default();
            let mut lines = text.lines();
            let name = lines.next().unwrap_or("Blender").to_string();
            Some(Open { id, name, detail: lines.next().unwrap_or_default().to_string() })
        })
        .collect()
}

#[link(name = "user32")]
extern "system" {
    fn EnumWindows(each: unsafe extern "system" fn(isize, isize) -> i32, state: isize) -> i32;
    fn GetWindowThreadProcessId(window: isize, process: *mut u32) -> u32;
    fn IsWindowVisible(window: isize) -> i32;
}

/// Orders processes by how near the front their windows are, which is the order they were last used in.
fn front_to_back(processes: &[u32]) -> Vec<u32> {
    let mut found = with_windows(processes);
    let hidden: Vec<u32> = processes.iter().copied().filter(|p| !found.contains(p)).collect();
    found.extend(hidden);
    found
}

/// Open Blender windows that can't receive anything, because the link isn't in them.
pub fn unlinked(data: &Path) -> usize {
    let list = Command::new("tasklist").args(["/FI", "IMAGENAME eq blender.exe", "/FO", "CSV", "/NH"]).creation_flags(NO_WINDOW).output();
    let Ok(list) = list else { return 0 };
    let ids: Vec<u32> = String::from_utf8_lossy(&list.stdout).lines().filter_map(|l| l.split("\",\"").nth(1)?.parse().ok()).collect();
    let linked = open_blenders(data);
    // The one this app has just started will have the link once it's up.
    let starting = STARTED.lock().unwrap_or_else(|e| e.into_inner()).as_mut().and_then(|c| matches!(c.try_wait(), Ok(None)).then(|| c.id()));
    with_windows(&ids).into_iter().filter(|id| Some(*id) != starting && !linked.iter().any(|b| b.id == *id)).count()
}

/// Those of these processes that have a visible window, nearest the front first.
fn with_windows(processes: &[u32]) -> Vec<u32> {
    unsafe extern "system" fn each(window: isize, state: isize) -> i32 {
        // Safety: state is the pair below, which outlives the call to EnumWindows.
        let (wanted, found) = unsafe { &mut *(state as *mut (&[u32], Vec<u32>)) };
        let mut process = 0;
        unsafe { GetWindowThreadProcessId(window, &mut process) };
        if unsafe { IsWindowVisible(window) } != 0 && wanted.contains(&process) && !found.contains(&process) {
            found.push(process);
        }
        1
    }
    let mut state = (processes, Vec::new());
    unsafe { EnumWindows(each, &mut state as *mut _ as isize) };
    state.1
}

/// Returns true when it had to start Blender.
pub fn send(blender: &Path, data: &Path, items: &[Item], target: Option<u32>) -> Res<bool> {
    for f in items.iter().flat_map(|i| &i.files) {
        if !Path::new(&f.path).is_file() {
            return Err(format!("{} isn't there anymore", f.path));
        }
    }
    let dir = inbox(data);
    fs::create_dir_all(&dir).map_err(err)?;
    let mut started = STARTED.lock().unwrap_or_else(|e| e.into_inner());
    let blenders = open_blenders(data);
    if target.is_some_and(|t| !blenders.iter().any(|b| b.id == t)) {
        return Err("That Blender has been closed".into());
    }
    let open = !blenders.is_empty();
    let start = !open && !started.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None)));
    if start {
        // Leftovers from a Blender that closed early shouldn't turn up in this one.
        for f in fs::read_dir(&dir).map_err(err)?.flatten().filter(|f| f.path().extension().is_some_and(|e| e == "json" || e == "taken")) {
            let _ = fs::remove_file(f.path());
        }
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_err(err)?.as_nanos();
    let tmp = dir.join(format!("{now}.tmp"));
    fs::write(&tmp, serde_json::json!({ "items": items }).to_string()).map_err(err)?;
    // An open Blender gets a job addressed to it. One that is still starting has no address yet.
    let job = match target.or(blenders.first().map(|b| b.id)) {
        Some(id) => format!("{now}-{id}.json"),
        None => format!("{now}.json"),
    };
    fs::rename(&tmp, dir.join(job)).map_err(err)?;
    if start {
        let py = dir.join("link.py");
        fs::write(&py, script(data)?).map_err(err)?;
        let child = Command::new(blender)
            .arg("--python")
            .arg(py)
            .args(["--", "asset-library-fresh"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Couldn't start Blender: {e}"))?;
        *started = Some(child);
    }
    Ok(start)
}

/// Where the link goes so that every Blender the user opens has it: one file per installed version.
fn startup_files(blender: &Path) -> Vec<PathBuf> {
    let Some(base) = std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("Blender Foundation").join("Blender")) else { return vec![] };
    let used = fs::read_dir(&base).into_iter().flatten().flatten().filter(|d| d.path().is_dir()).filter_map(|d| d.file_name().into_string().ok());
    // The one that was found may not have been opened yet, so it has no settings folder to list.
    let found = blender.parent().and_then(|p| p.file_name()).and_then(|n| n.to_str()?.strip_prefix("Blender ").map(String::from));
    let mut versions: Vec<String> = used.chain(found).filter(|v| v.parse::<f32>().is_ok()).collect();
    versions.sort();
    versions.dedup();
    versions.iter().map(|v| base.join(v).join("scripts").join("startup").join("asset_library_link.py")).collect()
}
pub fn linked(blender: &Path) -> bool {
    startup_files(blender).iter().any(|f| f.is_file())
}
pub fn set_linked(blender: &Path, data: &Path, on: bool) -> Res<()> {
    let files = startup_files(blender);
    if files.is_empty() {
        return Err("Blender's settings folder wasn't found".into());
    }
    for file in files {
        if on {
            fs::create_dir_all(file.parent().ok_or("Bad path")?).map_err(err)?;
            fs::write(&file, script(data)?).map_err(err)?;
        } else if file.is_file() {
            fs::remove_file(&file).map_err(err)?;
        }
    }
    Ok(())
}
