# Asset Library

A Windows desktop app for browsing your game assets: 3D models, materials, images and sounds.

- Point it at folders you already have, or drag files in to copy them into one managed library.
- Previews models (`glb`, `gltf`, `fbx`, `obj`, `blend`), images (including `tga`, `hdr`, `exr`) and audio.
- Send assets to Blender, or drag files out into other apps.
- Optional style and tag suggestions from Google Gemini.

## Install

Download the installer from the Releases page. Windows may show a SmartScreen warning because the installer isn't signed.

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
