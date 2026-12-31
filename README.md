<p align="center">
  <img src="assets/icono.png" width="112" alt="rustyviewer icon">
</p>

<h1 align="center">rustyviewer</h1>

<p align="center">
  <b>⚡ Opens photos up to 4× faster than Windows Photos.</b><br>
  A small, fast photo and video viewer for Windows that follows the look of
  <a href="https://github.com/gelenmedya/rustyfiles">rustyfiles</a>.<br>
  Community project, not official.
</p>

<p align="center">
  <a href="https://github.com/imczars-exe/rustyviewer/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/imczars-exe/rustyviewer?style=for-the-badge&color=e8590c"></a>
  <a href="https://github.com/imczars-exe/rustyviewer/releases"><img alt="Downloads" src="https://img.shields.io/github/downloads/imczars-exe/rustyviewer/total?style=for-the-badge&color=2f9e44"></a>
  <a href="https://github.com/imczars-exe/rustyviewer/stargazers"><img alt="Stars" src="https://img.shields.io/github/stars/imczars-exe/rustyviewer?style=for-the-badge&color=f5c211"></a>
  <img alt="Windows 11" src="https://img.shields.io/badge/Windows-11-0078d4?style=for-the-badge">
  <a href="LICENSE"><img alt="MIT license" src="https://img.shields.io/badge/license-MIT-555555?style=for-the-badge"></a>
</p>

<p align="center">
  <a href="https://github.com/imczars-exe/rustyviewer/releases/latest"><b>⬇️ Download</b></a> ·
  <a href="#features">Features</a> ·
  <a href="#build">Build</a>
</p>

<p align="center">
  <img src="assets/readme/viewer.png" alt="rustyviewer showing a photo with the folder list open">
</p>

<p align="center">
  <b>If rustyviewer is useful to you, please <a href="https://github.com/imczars-exe/rustyviewer">give it a ⭐</a> — it helps other people find it.</b>
</p>

## Download

Get the zip from the [latest release](https://github.com/imczars-exe/rustyviewer/releases/latest), unzip it and run `rustyviewer.exe`, or install it from the add-on store inside rustyfiles.

## Features

- Formats: JPG, PNG, GIF, WebP, AVIF, BMP, HEIC, TIFF, ICO, JPEG XL, MP4, MKV, MOV, AVI and WebM.
- Plays animated GIF, WebP and AVIF. WebP and AVIF need Microsoft's free WebP, HEIF and AV1 extensions; AVIF is shown without transparency.
- Folder list with thumbnails, clickable path and back/forward like File Explorer.
- Esc closes the app, or only the open file when the folder list is showing; in crop mode or fullscreen it leaves that first.
- Delete key moves the file to the Recycle Bin; info panel (I) with path, date and size.
- Crop (C): resize the frame by its handles, free or with a fixed aspect ratio, and save a copy wherever you choose.
- Rename (F2), copy (Ctrl+C) and save a rotation (Ctrl+S).
- `rustyviewer --uninstall` removes its registry entries and its data folder (`%APPDATA%\rustyviewer`).
- Slideshow (F5); video repeat (L) and speed; the volume is remembered.
- Arrows wrap around at both ends of the folder.
- Remembers full screen; the right-click menu can register it as your default viewer.
- Opens your Pictures folder when started without a file.
- Follows rustyfiles' theme, colours, font and text size (`look.json`).
- Speaks Spanish, English or Korean, following rustyfiles' language (or Windows' when there is none).
- A single exe with no runtime to install: built-in decoders for JPEG XL, PNG, WebP and progressive JPEG; everything else uses Windows' WIC, Direct2D and Media Foundation.

<p align="center">
  <img src="assets/readme/crop.png" width="80%" alt="Cropping a photo and saving a copy">
</p>

## Build

Needs Rust with MSVC. From a short path:

```powershell
cargo build --release
```

`empaquetar.ps1` builds the add-on to try it in rustyfiles without publishing.

## Support the project

⭐ [Star the repository](https://github.com/imczars-exe/rustyviewer) if you like it, and [open an issue](https://github.com/imczars-exe/rustyviewer/issues) if something fails or is missing.

License: MIT.
