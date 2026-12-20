# EarTag RS

A fast, crash-free cross-platform (Linux & Windows) audio tag editor written in Rust (`eframe` + `lofty`), inspired by GNOME Ear Tag.

## Features
- Supports MP3, FLAC, OGG, Opus, M4A/MP4, AAC, WAV, AIFF, and WavPack
- Cover art preview, replacement, and removal
- Batch editing across multiple selected tracks (`Ctrl+Click`)
- Drag-and-drop files or folders, `Ctrl+S` quick save

## Install

### Linux & Windows via UniRepo
```bash
unirepo -Sy
unirepo -S eartag-rs
```

### Windows (from source or GitHub Actions artifact)
Requires Rust (`https://rustup.rs/`):
```powershell
git clone https://github.com/hollowthemodder/eartag-rs.git
cd eartag-rs
cargo build --release
.\target\release\eartag-rs.exe
```

## Build from source (Linux)
```bash
cargo build --release
```
