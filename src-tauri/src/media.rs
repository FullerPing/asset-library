//! Reads image and audio details, makes thumbnails, and converts .blend files for previewing.
use crate::db::{err, Res};
use image::{imageops::FilterType, DynamicImage, ImageReader, RgbaImage};
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use symphonia::core::{
    audio::SampleBuffer, codecs::CODEC_TYPE_NULL, errors::Error as SymError, io::MediaSourceStream, probe::Hint,
};

pub struct ImageInfo {
    pub width: u32,
    pub height: u32,
    pub alpha: bool,
}

pub fn thumb_path(data: &Path, id: i64) -> PathBuf {
    data.join("cache").join(format!("{id}.png"))
}
pub fn icon_path(data: &Path, id: i64) -> PathBuf {
    data.join("cache").join(format!("{id}-drag.png"))
}
pub fn large_path(data: &Path, id: i64) -> PathBuf {
    data.join("cache").join(format!("{id}-large.png"))
}

pub fn save_thumb(img: &DynamicImage, data: &Path, id: i64) -> Res<()> {
    img.save(thumb_path(data, id)).map_err(err)?;
    img.resize(96, 96, FilterType::Triangle).to_rgba8().save(icon_path(data, id)).map_err(err)
}

pub fn image(path: &Path, ext: &str, data: &Path, id: i64) -> Res<ImageInfo> {
    let img = ImageReader::open(path).map_err(err)?.with_guessed_format().map_err(err)?.decode().map_err(err)?;
    let (width, height) = (img.width(), img.height());
    let alpha = img.color().has_alpha() && img.to_rgba8().pixels().any(|p| p[3] < 255);
    let img = if ext == "hdr" || ext == "exr" { tone_map(&img) } else { DynamicImage::ImageRgba8(img.to_rgba8()) };
    let fit = |side: u32| if width.max(height) > side { img.resize(side, side, FilterType::Triangle) } else { img.clone() };
    save_thumb(&fit(400), data, id)?;
    // Formats the app window can't show by itself get a large converted copy.
    if ["tga", "tif", "tiff", "hdr", "exr"].contains(&ext) {
        fit(1600).save(large_path(data, id)).map_err(err)?;
    }
    Ok(ImageInfo { width, height, alpha })
}

fn tone_map(img: &DynamicImage) -> DynamicImage {
    let src = img.to_rgba32f();
    let curve = |v: f32| {
        let v = v.max(0.0);
        ((v / (1.0 + v)).powf(1.0 / 2.2) * 255.0) as u8
    };
    DynamicImage::ImageRgba8(RgbaImage::from_fn(src.width(), src.height(), |x, y| {
        let p = src.get_pixel(x, y);
        image::Rgba([curve(p[0]), curve(p[1]), curve(p[2]), (p[3].clamp(0.0, 1.0) * 255.0) as u8])
    }))
}

pub struct AudioInfo {
    pub duration: f64,
    pub sample_rate: u32,
    pub channels: usize,
    pub peaks: Vec<f32>,
}

pub fn audio(path: &Path, ext: &str) -> Res<AudioInfo> {
    let stream = MediaSourceStream::new(Box::new(File::open(path).map_err(err)?), Default::default());
    let mut hint = Hint::new();
    hint.with_extension(ext);
    let mut format = symphonia::default::get_probe()
        .format(&hint, stream, &Default::default(), &Default::default())
        .map_err(err)?
        .format;
    let track = format.tracks().iter().find(|t| t.codec_params.codec != CODEC_TYPE_NULL).ok_or("No audio found in this file")?;
    let id = track.id;
    let mut decoder = symphonia::default::get_codecs().make(&track.codec_params, &Default::default()).map_err(err)?;
    let (mut rate, mut channels, mut frames) = (0u32, 0usize, 0u64);
    let (mut blocks, mut top, mut filled) = (Vec::<f32>::new(), 0f32, 0usize);
    while let Ok(packet) = format.next_packet() {
        if packet.track_id() != id {
            continue;
        }
        let buf = match decoder.decode(&packet) {
            Ok(b) => b,
            Err(SymError::DecodeError(_)) => continue,
            Err(_) => break,
        };
        let spec = *buf.spec();
        rate = spec.rate;
        channels = spec.channels.count().max(1);
        let mut samples = SampleBuffer::<f32>::new(buf.capacity() as u64, spec);
        samples.copy_interleaved_ref(buf);
        for frame in samples.samples().chunks(channels) {
            top = frame.iter().fold(top, |m, s| m.max(s.abs()));
            frames += 1;
            filled += 1;
            if filled == 256 {
                blocks.push(top);
                (top, filled) = (0.0, 0);
            }
        }
    }
    if frames == 0 {
        return Err("This audio file couldn't be decoded".into());
    }
    if filled > 0 {
        blocks.push(top);
    }
    const BARS: usize = 120;
    let loudest = blocks.iter().fold(0.0001f32, |m, v| m.max(*v));
    let peaks = (0..BARS)
        .map(|i| {
            let from = i * blocks.len() / BARS;
            let to = ((i + 1) * blocks.len() / BARS).max(from + 1).min(blocks.len());
            let v = blocks[from..to].iter().fold(0f32, |m, v| m.max(*v)) / loudest;
            (v * 100.0).round() / 100.0
        })
        .collect();
    Ok(AudioInfo { duration: frames as f64 / rate.max(1) as f64, sample_rate: rate, channels, peaks })
}

/// The newest Blender in the usual install folder.
pub fn find_blender() -> Option<PathBuf> {
    let base = PathBuf::from(std::env::var_os("ProgramFiles")?).join("Blender Foundation");
    let version = |p: &PathBuf| -> Vec<u32> {
        let name = p.file_name().unwrap_or_default().to_string_lossy().to_string();
        name.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse().ok()).collect()
    };
    let mut dirs: Vec<PathBuf> =
        fs::read_dir(base).ok()?.flatten().map(|e| e.path()).filter(|p| p.join("blender.exe").is_file()).collect();
    dirs.sort_by_key(version);
    Some(dirs.pop()?.join("blender.exe"))
}

const EXPORT: &str = r#"
import bpy, sys
out = sys.argv[sys.argv.index("--") + 1]
if bpy.context.mode != "OBJECT":
    bpy.ops.object.mode_set(mode="OBJECT")
try:
    bpy.ops.export_scene.gltf(filepath=out, export_format="GLB", export_apply=True, use_visible=True)
except TypeError:
    bpy.ops.export_scene.gltf(filepath=out, export_format="GLB")
"#;

pub fn convert_blend(blender: &Path, file: &Path, data: &Path, id: i64) -> Res<PathBuf> {
    let out = data.join("cache").join(format!("{id}.glb"));
    let script = data.join("export_blend.py");
    fs::write(&script, EXPORT).map_err(err)?;
    let _ = fs::remove_file(&out);
    let mut cmd = Command::new(blender);
    // Library files may come from strangers, so scripts inside them must not run.
    cmd.args(["--background", "--factory-startup", "--disable-autoexec"]).arg(file).arg("--python").arg(&script).arg("--").arg(&out);
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000);
    let mut child = cmd.spawn().map_err(|e| format!("Couldn't start Blender: {e}"))?;
    let start = Instant::now();
    while child.try_wait().map_err(err)?.is_none() {
        if start.elapsed() > Duration::from_secs(180) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Blender took longer than 3 minutes to open this file".into());
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    if out.is_file() {
        Ok(out)
    } else {
        Err("Blender couldn't export this file".into())
    }
}

/// The main hue (0 to 360) and how colourful a thumbnail is (0 to 1), for the tile behind it.
pub fn tint(path: &Path) -> Res<(f64, f64)> {
    let img = image::open(path).map_err(err)?.thumbnail(64, 64).to_rgba8();
    let (mut x, mut y, mut weight, mut n) = (0.0, 0.0, 0.0, 0.0);
    for p in img.pixels().filter(|p| p[3] > 128) {
        let [r, g, b] = [p[0], p[1], p[2]].map(|c| c as f64 / 255.0);
        let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
        let chroma = hi - lo;
        n += 1.0;
        if chroma < 0.04 {
            continue;
        }
        let hue = 60.0 * if hi == r { ((g - b) / chroma).rem_euclid(6.0) } else if hi == g { (b - r) / chroma + 2.0 } else { (r - g) / chroma + 4.0 };
        x += hue.to_radians().cos() * chroma;
        y += hue.to_radians().sin() * chroma;
        weight += chroma;
    }
    if weight == 0.0 {
        return Ok((220.0, 0.0));
    }
    Ok((y.atan2(x).to_degrees().rem_euclid(360.0), f64::min(1.0, weight / n * 2.0)))
}
