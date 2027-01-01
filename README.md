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
  <a href="#keyboard-and-mouse">Keys</a> ·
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

- Formats: JPG, PNG, GIF, WebP, AVIF, BMP, HEIC, TIFF, ICO, JPEG XL, PSD, SVG, camera RAW (CR2, CR3, NEF, ARW, DNG, ORF, RW2, RAF, PEF, SRW), MP4, MKV, MOV, AVI and WebM.
- RAW files need Microsoft's free Raw Image Extension and show the preview the camera stored in them. SVG is drawn without text or style sheets; PSD shows the flattened image.
- Plays animated GIF, WebP and AVIF. WebP and AVIF need Microsoft's free WebP, HEIF and AV1 extensions; AVIF is shown without transparency.
- Folder list with thumbnails, clickable path and back/forward like File Explorer.
- Esc closes the app, or only the open file when the folder list is showing; in crop mode or fullscreen it leaves that first.
- Delete key moves the file to the Recycle Bin; info panel (I) with path, date, size and the camera's EXIF data; undo a delete with Ctrl+Z.
- Save as (Ctrl+Shift+S): convert to JPG, PNG, WebP, BMP or TIFF, resize, and do the whole folder at once.
- Compare two photos side by side with synced zoom (D), pick a color (P), flip (H / V).
- Paste an image or a copied file (Ctrl+V), print (Ctrl+P), sort the folder by name, date or size (O).
- Step through video and GIF frame by frame (`,` and `.`), save a frame as an image, and show `.srt` / `.vtt` subtitles (T).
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

## Keyboard and mouse

Press <kbd>F1</kbd> in the viewer to see this list; <kbd>Right click</kbd> opens the menu, <kbd>Esc</kbd> goes back or closes and <kbd>Q</kbd> quits.

<table>
<tr><th colspan="2" align="left">Browse and view</th><td width="48"></td><th colspan="2" align="left">Files</th></tr>
<tr><td nowrap><kbd>←</kbd>&nbsp;&nbsp;<kbd>→</kbd></td><td nowrap>Previous / next file (video: 5 s)</td><td width="48"></td><td nowrap><kbd>F2</kbd></td><td nowrap>Rename</td></tr>
<tr><td nowrap><kbd>Wheel</kbd>&nbsp;&nbsp;<kbd>+</kbd>&nbsp;&nbsp;<kbd>−</kbd></td><td nowrap>Zoom</td><td width="48"></td><td nowrap><kbd>Del</kbd>&nbsp;&nbsp;<kbd>Ctrl</kbd> + <kbd>Z</kbd></td><td nowrap>Recycle Bin / undo</td></tr>
<tr><td nowrap><kbd>0</kbd>&nbsp;&nbsp;<kbd>Ctrl</kbd> + <kbd>1</kbd></td><td nowrap>Fit / actual size</td><td width="48"></td><td nowrap><kbd>Ctrl</kbd> + <kbd>C</kbd>&nbsp;&nbsp;<kbd>Ctrl</kbd> + <kbd>V</kbd></td><td nowrap>Copy / paste</td></tr>
<tr><td nowrap><kbd>F</kbd></td><td nowrap>Full screen</td><td width="48"></td><td nowrap><kbd>C</kbd>&nbsp;&nbsp;<kbd>Enter</kbd></td><td nowrap>Crop / save the copy</td></tr>
<tr><td nowrap><kbd>R</kbd>&nbsp;&nbsp;<kbd>H</kbd>&nbsp;&nbsp;<kbd>V</kbd></td><td nowrap>Rotate / flip</td><td width="48"></td><td nowrap><kbd>Ctrl</kbd> + <kbd>S</kbd></td><td nowrap>Save rotation or video frame</td></tr>
<tr><td nowrap><kbd>I</kbd></td><td nowrap>Info panel</td><td width="48"></td><td nowrap><kbd>Ctrl</kbd> + <kbd>Shift</kbd> + <kbd>S</kbd></td><td nowrap>Save as (convert, resize)</td></tr>
<tr><td nowrap><kbd>D</kbd></td><td nowrap>Compare two photos</td><td width="48"></td><td nowrap><kbd>Ctrl</kbd> + <kbd>P</kbd></td><td nowrap>Print</td></tr>
<tr><td nowrap><kbd>P</kbd></td><td nowrap>Pick a color</td><td width="48"></td><td colspan="2"><b>Video</b></td></tr>
<tr><td nowrap><kbd>O</kbd></td><td nowrap>Change sort order</td><td width="48"></td><td nowrap><kbd>Space</kbd></td><td nowrap>Play / pause</td></tr>
<tr><td nowrap><kbd>F5</kbd></td><td nowrap>Slideshow</td><td width="48"></td><td nowrap><kbd>↑</kbd>&nbsp;&nbsp;<kbd>↓</kbd>&nbsp;&nbsp;<kbd>M</kbd></td><td nowrap>Volume / mute</td></tr>
<tr><td nowrap><kbd>Tab</kbd></td><td nowrap>Folder list</td><td width="48"></td><td nowrap><kbd>,</kbd>&nbsp;&nbsp;<kbd>.</kbd></td><td nowrap>Frame by frame</td></tr>
<tr><td></td><td></td><td width="48"></td><td nowrap><kbd>L</kbd>&nbsp;&nbsp;<kbd>T</kbd></td><td nowrap>Repeat / subtitles</td></tr>
</table>

## Build

Needs Rust with MSVC. From a short path:

```powershell
cargo build --release
```

`empaquetar.ps1` builds the add-on to try it in rustyfiles without publishing.

## Support the project

⭐ [Star the repository](https://github.com/imczars-exe/rustyviewer) if you like it, and [open an issue](https://github.com/imczars-exe/rustyviewer/issues) if something fails or is missing.

License: MIT.
