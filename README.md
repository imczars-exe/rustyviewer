# rustyviewer

**⚡ Opens photos up to 4× faster than Windows Photos.**

A small, fast photo and video viewer for Windows that follows the look of [rustyfiles](https://github.com/gelenmedya/rustyfiles).
Community project, not official.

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

## Build

Needs Rust with MSVC. From a short path:

```powershell
cargo build --release
```

`empaquetar.ps1` builds the add-on to try it in rustyfiles without publishing.

License: MIT.
