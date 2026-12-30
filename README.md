# rustyviewer

A small, fast photo and video viewer for Windows that follows the look of [rustyfiles](https://github.com/gelenmedya/rustyfiles).
Community project, not official.

## Features

- Formats: JPG, PNG, GIF, WebP, BMP, MP4, MKV, MOV, AVI and WebM.
- Folder list with thumbnails, clickable path and back/forward like File Explorer.
- Opens your Pictures folder when started without a file.
- Follows rustyfiles' theme, colours, font and text size (`look.json`).
- Speaks Spanish, English or Korean, following rustyfiles' language (or Windows' when there is none).
- No external libraries: uses Windows' WIC, Direct2D and Media Foundation.

## Build

Needs Rust with MSVC. From a short path:

```powershell
cargo build --release
```

`empaquetar.ps1` builds the add-on to try it in rustyfiles without publishing.

License: MIT.
