<div align="center">

<img src="src-tauri/icons/128x128.png" alt="" width="64">

# Asset Library

Find, preview and use your game assets from one place.<br>
Free and open source, for Windows 10 and 11.

[![CI](https://github.com/FullerPing/asset-library/actions/workflows/ci.yml/badge.svg)](https://github.com/FullerPing/asset-library/actions/workflows/ci.yml)
[![Latest release](https://img.shields.io/github/v/release/FullerPing/asset-library)](https://github.com/FullerPing/asset-library/releases/latest)
[![MIT license](https://img.shields.io/github/license/FullerPing/asset-library)](LICENSE)

**[Download for Windows](https://github.com/FullerPing/asset-library/releases/latest)** · [Performance](#performance) · [Changelog](CHANGELOG.md)

<img src="docs/home.jpg" alt="Favorites, recent sounds and a folder of models" width="640">

</div>

## What it does

- **Browse folders where they are.** Add folder keeps track of files without moving them, and picks up changes by itself.
- **Or collect them.** Drag files or folders in to copy them into one managed library. Your originals aren't changed.
- **See before you open.** Previews models (`glb`, `gltf`, `fbx`, `obj`, `blend`), images (including `tga`, `hdr`, `exr`) and audio.
- **Find things.** Search names, folders and tags, filter by size and style, keep favorites, rename projects.
- **Tidy up packs.** A file holding many objects can be split into separate entries, and texture maps are grouped into materials.
- **Use them.** Send assets to Blender (choosing which, if several are open), or drag them out into other apps.
- **Optional AI.** Style and tag suggestions from Google Gemini.

| Models | Materials |
| --- | --- |
| ![A selected model with its details](docs/model.jpg) | ![A material made from three texture maps](docs/material.jpg) |

## Performance

| | 1,000 files | 10,000 files | 50,000 files |
| --- | ---: | ---: | ---: |
| Scan a folder for the first time | 55 ms | 0.6 s | 3.3 s |
| Check it again when nothing changed | 5 ms | 48 ms | 0.25 s |
| Search names, folders and tags | 3 ms | 17 ms | 76 ms |

| | |
| --- | ---: |
| Preview a 2048 × 2048 texture | 30 ms (JPEG), 54 ms (PNG) |
| Installer | 5.9 MB |
| Installed size | 21 MB |

<sub>Measured on a Ryzen 5 5600 with 16 GB of RAM and an SSD. Times are medians from running the app's own code on generated test files. Scan times are for the version after 0.4.3.</sub>

## Supported files

| | |
| --- | --- |
| Models | `glb` `gltf` `fbx` `obj` `blend` |
| Images | `png` `jpg` `webp` `gif` `bmp` `tga` `tiff` `hdr` `exr` |
| Sounds | `wav` `mp3` `ogg` `flac` `m4a` `aac` `aiff` |

## Install

1. Get the installer from the [latest release](https://github.com/FullerPing/asset-library/releases/latest).
2. Run it. Windows may show a SmartScreen warning because the installer isn't signed.

[Blender](https://www.blender.org/) is optional. It's needed to preview `.blend` files and to send assets to it.

## Privacy

Gemini suggestions are off unless you turn them on and add your own API key. When on, each asset's preview picture, type and file name are sent to Google. On Google's free plan, they may use these to improve their products. Sounds are never sent.

## Build from source

You need [Node.js](https://nodejs.org/) 22.18 or newer, [Rust](https://rustup.rs/), and the [Tauri prerequisites for Windows](https://tauri.app/start/prerequisites/).

```sh
npm install
npm run tauri dev     # run the app
npm run tauri build   # build the installer
```

Tests:

```sh
npm test
cargo test --manifest-path src-tauri/Cargo.toml
```

The app is built with [Tauri](https://tauri.app/) and Rust, with SQLite for the library and React and three.js for the window.

## License

[MIT](LICENSE). The bundled Hanken Grotesk font is under the [SIL Open Font License](src/assets/hanken-OFL.txt). Licences of the other software in the app are in [THIRD-PARTY-NOTICES](public/THIRD-PARTY-NOTICES.txt).
