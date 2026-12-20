# EarTag RS

A fast, crash-free native Linux audio tag editor written in Rust (`eframe` + `lofty`), inspired by GNOME Ear Tag.

## Features
- Supports MP3, FLAC, OGG, Opus, M4A/MP4, AAC, WAV, AIFF, and WavPack
- Cover art preview, replacement, and removal
- Batch editing across multiple selected tracks (`Ctrl+Click`)
- Drag-and-drop files or folders, `Ctrl+S` quick save

## Install via UniRepo
```bash
unirepo -Sy
unirepo -S eartag-rs
```

## Build from source
```bash
cargo build --release
```
