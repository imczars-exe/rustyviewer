# rustyviewer

**⚡ Opens photos up to 4× faster than Windows Photos.**

A small, fast photo and video viewer for Windows that follows the look of [rustyfiles](https://github.com/gelenmedya/rustyfiles).
Community project, not official.

## Features

- Formats: JPG, PNG, GIF, WebP, BMP, MP4, MKV, MOV, AVI and WebM.
- Folder list with thumbnails, clickable path and back/forward like File Explorer.
- Delete key moves the file to the Recycle Bin; info panel (I) with path, date and size.
- Crop (C): resize the frame by its handles, free or with a fixed aspect ratio, and save a copy wherever you choose.
- Opens your Pictures folder when started without a file.
- Follows rustyfiles' theme, colours, font and text size (`look.json`).
- Speaks Spanish or English, following rustyfiles' language (or Windows' when there is none).
- No external libraries: uses Windows' WIC, Direct2D and Media Foundation.

## Speed

Time until the photo is on screen (Windows 11, median of 5 launches):

| Photo | rustyviewer | Windows Photos |
|---|---|---|
| 800×600 PNG | **0.28 s** | 1.15 s |
| 4K PNG (17 MB) | **0.58 s** | 1.12 s |
| 12 MP JPG | **0.38 s** | 1.13 s |
| 24 MP JPG | **0.47 s** | 1.08 s |
| 48 MP JPG | **0.68 s** | 1.06 s |

## Build

Needs Rust with MSVC. From a short path:

```powershell
cargo build --release
```

`empaquetar.ps1` builds the add-on to try it in rustyfiles without publishing.

License: MIT.
