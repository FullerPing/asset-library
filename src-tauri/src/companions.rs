//! The files a model needs beside it, so dragging it out takes them along.
use std::{
    fs,
    path::{Component, Path, PathBuf},
};

/// The model itself, then what it refers to. A reference into a subfolder takes that whole folder, so the
/// layout survives the drop. References leading outside the model's folder are left out.
pub fn with_model(model: &Path) -> Vec<PathBuf> {
    let mut out = vec![model.to_path_buf()];
    let Some(dir) = model.parent() else { return out };
    let ext = model.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    let refs = match ext.as_str() {
        "gltf" => gltf(model),
        "obj" => obj(model, dir),
        _ => vec![],
    };
    for r in refs {
        let parts: Vec<_> = Path::new(&r).components().filter(|c| *c != Component::CurDir).collect();
        if parts.is_empty() || !parts.iter().all(|c| matches!(c, Component::Normal(_))) {
            continue;
        }
        let first = dir.join(parts[0]);
        if first.exists() && parts.iter().collect::<PathBuf>().as_path().to_str().is_some_and(|p| dir.join(p).is_file()) && !out.contains(&first) {
            out.push(first);
        }
    }
    out
}

fn gltf(model: &Path) -> Vec<String> {
    let Some(json) = fs::read(model).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()) else { return vec![] };
    ["buffers", "images"]
        .iter()
        .filter_map(|k| json[*k].as_array())
        .flatten()
        .filter_map(|e| e["uri"].as_str())
        .filter(|u| !u.starts_with("data:"))
        .map(decode)
        .collect()
}

/// glTF writes paths as URIs, so a space is %20.
fn decode(uri: &str) -> String {
    let b = uri.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| uri.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        match hex {
            Some(v) => {
                out.push(v);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn obj(model: &Path, dir: &Path) -> Vec<String> {
    let text = |p: &Path| fs::read(p).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    let mut out = vec![];
    for lib in text(model).lines().filter_map(|l| l.trim().strip_prefix("mtllib ")) {
        let lib = lib.trim().to_string();
        for line in text(&dir.join(&lib)).lines() {
            let Some((key, rest)) = line.trim().split_once(char::is_whitespace) else { continue };
            if !(key.starts_with("map_") || ["bump", "disp", "norm", "decal", "refl"].contains(&key)) {
                continue;
            }
            // With options before it, the file name is the last word. Without, it may contain spaces.
            let rest = rest.trim();
            let file = if rest.starts_with('-') { rest.split_whitespace().last().unwrap_or("") } else { rest };
            out.push(file.to_string());
        }
        out.push(lib);
    }
    out
}
