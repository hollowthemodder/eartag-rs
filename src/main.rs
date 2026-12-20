#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod tags;

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use eframe::egui;
use tags::{is_supported_audio_file, AudioTrack};

fn main() -> eframe::Result<()> {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([960.0, 640.0])
            .with_min_inner_size([680.0, 480.0])
            .with_title("EarTag RS"),
        ..Default::default()
    };

    eframe::run_native(
        "EarTag RS",
        options,
        Box::new(move |cc| {
            configure_theme(&cc.egui_ctx);
            let mut app = EarTagApp::default();
            app.load_paths(&args);
            let repaint_ctx = cc.egui_ctx.clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_millis(1200));
                repaint_ctx.request_repaint();
            });
            Ok(Box::new(app))
        }),
    )
}

fn configure_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_rounding = egui::Rounding::same(10.0);
    visuals.widgets.noninteractive.rounding = egui::Rounding::same(6.0);
    visuals.widgets.inactive.rounding = egui::Rounding::same(6.0);
    visuals.widgets.hovered.rounding = egui::Rounding::same(6.0);
    visuals.widgets.active.rounding = egui::Rounding::same(6.0);
    visuals.selection.bg_fill = egui::Color32::from_rgb(53, 132, 228);
    ctx.set_visuals(visuals);
}

#[derive(Default)]
struct EarTagApp {
    tracks: Vec<AudioTrack>,
    watched_dirs: Vec<PathBuf>,
    failed_paths: HashMap<PathBuf, (u64, SystemTime)>,
    last_dir_scan: Option<Instant>,
    selected: BTreeSet<usize>,
    filter: String,
    status_msg: Option<(String, bool)>,
    cover_texture: Option<(usize, egui::TextureHandle)>,
    batch_artist: String,
    batch_album: String,
    batch_album_artist: String,
    batch_year: String,
    batch_genre: String,
}

impl EarTagApp {
    fn load_paths(&mut self, paths: &[PathBuf]) {
        let mut added = 0usize;
        for p in paths {
            if p.is_dir() {
                if !self.watched_dirs.contains(p) {
                    self.watched_dirs.push(p.clone());
                }
                added += self.scan_directory(p);
            } else if p.is_file() && is_supported_audio_file(p) && self.add_single_file(p) {
                added += 1;
            }
        }
        if added > 0 && self.selected.is_empty() {
            self.selected.insert(0);
        }
    }

    fn scan_directory(&mut self, dir: &Path) -> usize {
        let mut added = 0usize;
        if let Ok(entries) = std::fs::read_dir(dir) {
            let mut sub: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|sp| sp.is_file() && is_supported_audio_file(sp))
                .collect();
            sub.sort();
            for sp in sub {
                if self.add_single_file(&sp) {
                    added += 1;
                }
            }
        }
        added
    }

    fn refresh_watched_dirs(&mut self) {
        if self.watched_dirs.is_empty() {
            return;
        }
        let dirs = self.watched_dirs.clone();
        let mut added = 0usize;
        for dir in dirs {
            added += self.scan_directory(&dir);
        }
        // Drop non-dirty tracks whose files were deleted from disk
        let mut changed = added > 0;
        let selected_paths: Vec<PathBuf> = self
            .selected
            .iter()
            .filter_map(|&i| self.tracks.get(i).map(|t| t.path.clone()))
            .collect();

        let mut idx = 0usize;
        while idx < self.tracks.len() {
            if !self.tracks[idx].dirty && !self.tracks[idx].path.exists() {
                self.tracks.remove(idx);
                self.cover_texture = None;
                changed = true;
            } else {
                idx += 1;
            }
        }

        if changed {
            self.tracks.sort_by(|a, b| {
                a.file_name
                    .to_ascii_lowercase()
                    .cmp(&b.file_name.to_ascii_lowercase())
            });
            self.selected.clear();
            for sp in selected_paths {
                if let Some(pos) = self.tracks.iter().position(|t| t.path == sp) {
                    self.selected.insert(pos);
                }
            }
            self.cover_texture = None;
        }
    }

    fn add_single_file(&mut self, path: &Path) -> bool {
        if self.tracks.iter().any(|t| t.path == path) {
            return false;
        }
        let meta = std::fs::metadata(path).ok();
        let sig = meta
            .as_ref()
            .and_then(|m| Some((m.len(), m.modified().ok()?)));

        if let Some((len, mtime)) = sig {
            if len == 0 {
                return false;
            }
            // Wait ~1s after last write so partially downloaded files finish writing
            if mtime.elapsed().map(|d| d < Duration::from_secs(1)).unwrap_or(false) {
                return false;
            }
            if self.failed_paths.get(path) == Some(&(len, mtime)) {
                return false;
            }
        }

        match AudioTrack::load(path) {
            Ok(track) => {
                self.failed_paths.remove(path);
                self.tracks.push(track);
                true
            }
            Err(e) => {
                if let Some(s) = sig {
                    self.failed_paths.insert(path.to_path_buf(), s);
                }
                self.status_msg = Some((e, true));
                false
            }
        }
    }

    fn open_files_dialog(&mut self) {
        if let Some(files) = rfd::FileDialog::new()
            .add_filter(
                "Audio Files",
                &["mp3", "flac", "ogg", "opus", "m4a", "wav", "aac", "aiff"],
            )
            .pick_files()
        {
            self.load_paths(&files);
        }
    }

    fn open_folder_dialog(&mut self) {
        if let Some(folder) = rfd::FileDialog::new().pick_folder() {
            self.load_paths(&[folder]);
        }
    }

    fn save_selected(&mut self) {
        let indices: Vec<usize> = self.selected.iter().copied().collect();
        let mut saved = 0usize;
        for idx in indices {
            if let Some(track) = self.tracks.get_mut(idx) {
                if track.dirty {
                    match track.save() {
                        Ok(()) => saved += 1,
                        Err(e) => {
                            self.status_msg = Some((e, true));
                            return;
                        }
                    }
                }
            }
        }
        self.status_msg = Some((format!("Saved {saved} file(s)."), false));
    }

    fn save_all(&mut self) {
        let mut saved = 0usize;
        for track in &mut self.tracks {
            if track.dirty {
                match track.save() {
                    Ok(()) => saved += 1,
                    Err(e) => {
                        self.status_msg = Some((e, true));
                        return;
                    }
                }
            }
        }
        self.status_msg = Some((format!("Saved {saved} file(s)."), false));
    }

    fn ensure_cover_texture(&mut self, ctx: &egui::Context, track_idx: usize) {
        let needs_reload = self
            .cover_texture
            .as_ref()
            .map(|(i, _)| *i != track_idx)
            .unwrap_or(true);
        if !needs_reload {
            return;
        }
        self.cover_texture = None;
        let Some(bytes) = self.tracks.get(track_idx).and_then(|t| t.cover_bytes.as_ref()) else {
            return;
        };
        if let Ok(img) = image::load_from_memory(bytes) {
            let rgba = img.to_rgba8();
            let size = [rgba.width() as usize, rgba.height() as usize];
            let color_img = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
            let tex = ctx.load_texture("cover_art", color_img, egui::TextureOptions::LINEAR);
            self.cover_texture = Some((track_idx, tex));
        }
    }
}

impl eframe::App for EarTagApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.watched_dirs.is_empty() {
            let should_scan = self
                .last_dir_scan
                .map(|t| t.elapsed() >= Duration::from_millis(1500))
                .unwrap_or(true);
            if should_scan {
                self.refresh_watched_dirs();
                self.last_dir_scan = Some(Instant::now());
            }
            ctx.request_repaint_after(Duration::from_millis(1500));
        }

        // Handle drag-and-drop files/folders
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if !dropped.is_empty() {
            self.load_paths(&dropped);
        }

        // Ctrl+S shortcut
        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::S)) {
            self.save_selected();
        }

        // Top toolbar
        egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.button("Open Files…").clicked() {
                    self.open_files_dialog();
                }
                if ui.button("Open Folder…").clicked() {
                    self.open_folder_dialog();
                }
                ui.separator();
                let any_dirty_selected = self
                    .selected
                    .iter()
                    .any(|&i| self.tracks.get(i).map(|t| t.dirty).unwrap_or(false));
                if ui
                    .add_enabled(any_dirty_selected, egui::Button::new("Save (Ctrl+S)"))
                    .clicked()
                {
                    self.save_selected();
                }
                let any_dirty = self.tracks.iter().any(|t| t.dirty);
                if ui
                    .add_enabled(any_dirty, egui::Button::new("Save All"))
                    .clicked()
                {
                    self.save_all();
                }
                if !self.tracks.is_empty() && ui.button("Clear List").clicked() {
                    self.tracks.clear();
                    self.watched_dirs.clear();
                    self.failed_paths.clear();
                    self.selected.clear();
                    self.cover_texture = None;
                    self.status_msg = None;
                }

                if let Some((msg, is_err)) = &self.status_msg {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let color = if *is_err {
                            egui::Color32::from_rgb(248, 113, 113)
                        } else {
                            egui::Color32::from_rgb(74, 222, 128)
                        };
                        ui.colored_label(color, msg);
                    });
                }
            });
            ui.add_space(4.0);
        });

        // Left sidebar: track list
        egui::SidePanel::left("file_sidebar")
            .default_width(270.0)
            .min_width(200.0)
            .show(ctx, |ui| {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label("Filter:");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.filter)
                            .hint_text("Title, artist, filename…")
                            .desired_width(f32::INFINITY),
                    );
                });
                ui.add_space(6.0);
                ui.separator();

                let needle = self.filter.to_ascii_lowercase();
                let ctrl = ctx.input(|i| i.modifiers.ctrl);
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for idx in 0..self.tracks.len() {
                        let track = &self.tracks[idx];
                        if !needle.is_empty()
                            && !track.file_name.to_ascii_lowercase().contains(&needle)
                            && !track.title.to_ascii_lowercase().contains(&needle)
                            && !track.artist.to_ascii_lowercase().contains(&needle)
                        {
                            continue;
                        }
                        let is_sel = self.selected.contains(&idx);
                        let display_title = if track.title.trim().is_empty() {
                            &track.file_name
                        } else {
                            &track.title
                        };
                        let prefix = if track.dirty { "• " } else { "" };
                        let sub = if track.artist.trim().is_empty() {
                            track.duration_str.as_str()
                        } else {
                            track.artist.as_str()
                        };
                        let label = format!("{prefix}{display_title}\n  {sub}");
                        if ui.selectable_label(is_sel, label).clicked() {
                            if ctrl {
                                if is_sel {
                                    self.selected.remove(&idx);
                                } else {
                                    self.selected.insert(idx);
                                }
                            } else {
                                self.selected.clear();
                                self.selected.insert(idx);
                            }
                        }
                    }
                });
            });

        // Main panel: editor
        egui::CentralPanel::default().show(ctx, |ui| {
            if self.tracks.is_empty() {
                ui.centered_and_justified(|ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space(120.0);
                        ui.heading("EarTag RS");
                        ui.add_space(8.0);
                        ui.label("Drop audio files or folders here to edit tags.");
                        ui.add_space(16.0);
                        ui.horizontal(|ui| {
                            if ui.button("Open Files…").clicked() {
                                self.open_files_dialog();
                            }
                            if ui.button("Open Folder…").clicked() {
                                self.open_folder_dialog();
                            }
                        });
                    });
                });
                return;
            }

            if self.selected.len() == 1 {
                let idx = *self.selected.iter().next().unwrap();
                self.ensure_cover_texture(ctx, idx);
                self.render_single_editor(ui, idx);
            } else if self.selected.len() > 1 {
                self.render_batch_editor(ui);
            } else {
                ui.centered_and_justified(|ui| {
                    ui.label("Select a track from the sidebar.");
                });
            }
        });
    }
}

impl EarTagApp {
    fn render_single_editor(&mut self, ui: &mut egui::Ui, idx: usize) {
        let mut reload_cover = false;
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                // Cover art box
                ui.vertical(|ui| {
                    let frame = egui::Frame::group(ui.style()).rounding(8.0);
                    frame.show(ui, |ui| {
                        if let Some((_, tex)) = &self.cover_texture {
                            ui.image((tex.id(), egui::vec2(170.0, 170.0)));
                        } else {
                            ui.allocate_ui(egui::vec2(170.0, 170.0), |ui| {
                                ui.centered_and_justified(|ui| {
                                    ui.label("No Cover Art");
                                });
                            });
                        }
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if ui.button("Set Cover…").clicked() {
                            if let Some(img_path) = rfd::FileDialog::new()
                                .add_filter("Images", &["png", "jpg", "jpeg", "webp"])
                                .pick_file()
                            {
                                if let Ok(bytes) = std::fs::read(&img_path) {
                                    let track = &mut self.tracks[idx];
                                    track.cover_bytes = Some(bytes);
                                    track.cover_changed = true;
                                    track.cover_removed = false;
                                    track.dirty = true;
                                    reload_cover = true;
                                }
                            }
                        }
                        if self.tracks[idx].cover_bytes.is_some() && ui.button("Remove").clicked() {
                            let track = &mut self.tracks[idx];
                            track.cover_bytes = None;
                            track.cover_removed = true;
                            track.cover_changed = false;
                            track.dirty = true;
                            reload_cover = true;
                        }
                    });
                });

                ui.add_space(16.0);

                // Tag fields
                let track = &mut self.tracks[idx];
                egui::Grid::new("tag_grid")
                    .num_columns(2)
                    .spacing([12.0, 10.0])
                    .show(ui, |ui| {
                        tag_row(ui, "Title", &mut track.title, &mut track.dirty);
                        tag_row(ui, "Artist", &mut track.artist, &mut track.dirty);
                        tag_row(ui, "Album", &mut track.album, &mut track.dirty);
                        tag_row(ui, "Album Artist", &mut track.album_artist, &mut track.dirty);

                        ui.label("Track #");
                        ui.horizontal(|ui| {
                            if ui
                                .add(egui::TextEdit::singleline(&mut track.track_number).desired_width(60.0))
                                .changed()
                            {
                                track.dirty = true;
                            }
                            ui.label("/");
                            if ui
                                .add(egui::TextEdit::singleline(&mut track.track_total).desired_width(60.0))
                                .changed()
                            {
                                track.dirty = true;
                            }
                            ui.add_space(12.0);
                            ui.label("Year");
                            if ui
                                .add(egui::TextEdit::singleline(&mut track.year).desired_width(70.0))
                                .changed()
                            {
                                track.dirty = true;
                            }
                        });
                        ui.end_row();

                        tag_row(ui, "Genre", &mut track.genre, &mut track.dirty);
                        tag_row(ui, "Comment", &mut track.comment, &mut track.dirty);
                    });
            });

            ui.add_space(16.0);
            ui.separator();
            ui.add_space(6.0);
            let track = &self.tracks[idx];
            ui.weak(&track.properties_summary);
            ui.weak(track.path.display().to_string());
        });

        if reload_cover {
            self.cover_texture = None;
        }
    }

    fn render_batch_editor(&mut self, ui: &mut egui::Ui) {
        ui.add_space(10.0);
        ui.heading(format!("Batch Edit ({} tracks selected)", self.selected.len()));
        ui.weak("Non-empty fields below will be applied to all selected tracks.");
        ui.add_space(12.0);

        egui::Grid::new("batch_grid")
            .num_columns(2)
            .spacing([12.0, 10.0])
            .show(ui, |ui| {
                let mut dummy = false;
                tag_row(ui, "Artist", &mut self.batch_artist, &mut dummy);
                tag_row(ui, "Album", &mut self.batch_album, &mut dummy);
                tag_row(ui, "Album Artist", &mut self.batch_album_artist, &mut dummy);
                tag_row(ui, "Year", &mut self.batch_year, &mut dummy);
                tag_row(ui, "Genre", &mut self.batch_genre, &mut dummy);
            });

        ui.add_space(12.0);
        if ui.button("Apply to Selected").clicked() {
            let indices: Vec<usize> = self.selected.iter().copied().collect();
            for idx in indices {
                if let Some(t) = self.tracks.get_mut(idx) {
                    if !self.batch_artist.trim().is_empty() {
                        t.artist = self.batch_artist.clone();
                        t.dirty = true;
                    }
                    if !self.batch_album.trim().is_empty() {
                        t.album = self.batch_album.clone();
                        t.dirty = true;
                    }
                    if !self.batch_album_artist.trim().is_empty() {
                        t.album_artist = self.batch_album_artist.clone();
                        t.dirty = true;
                    }
                    if !self.batch_year.trim().is_empty() {
                        t.year = self.batch_year.clone();
                        t.dirty = true;
                    }
                    if !self.batch_genre.trim().is_empty() {
                        t.genre = self.batch_genre.clone();
                        t.dirty = true;
                    }
                }
            }
            self.status_msg = Some(("Applied batch changes (press Save to write to disk).".into(), false));
        }
    }
}

fn tag_row(ui: &mut egui::Ui, label: &str, value: &mut String, dirty: &mut bool) {
    ui.label(label);
    if ui
        .add(egui::TextEdit::singleline(value).desired_width(360.0))
        .changed()
    {
        *dirty = true;
    }
    ui.end_row();
}
