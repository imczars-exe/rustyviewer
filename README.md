# rustyviewer

**⚡ Opens a photo about 4× faster than Windows Photos.**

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

| Time until the photo is on screen | rustyviewer | Windows Photos |
|---|---|---|
| Median of 5 launches | **0.32 s** | 1.21 s |

One 800×600 PNG on one Windows 11 PC, timed by watching the screen. Both apps had been used before (not a cold boot). Your numbers will vary.

## Build

Needs Rust with MSVC. From a short path:

```powershell
cargo build --release
```

`empaquetar.ps1` builds the add-on to try it in rustyfiles without publishing.

License: MIT.
