# Asset Library

A Windows desktop app for browsing your game assets: 3D models, materials, images and sounds.

![Favorites, recent sounds and a folder of models](docs/home.jpg)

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

## Install

For Windows 10 or 11. Download the installer from the Releases page. Windows may show a SmartScreen warning because the installer isn't signed.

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

## License

[MIT](LICENSE). The bundled Hanken Grotesk font is under the [SIL Open Font License](src/assets/hanken-OFL.txt). Licences of the other software in the app are in [THIRD-PARTY-NOTICES](public/THIRD-PARTY-NOTICES.txt).
