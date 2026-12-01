use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::Duration;

use egui::{Color32, RichText, Rounding, Stroke, Vec2};
use egui_extras::{Column, TableBuilder};

use crate::cleaner::{start_clean, CleanEvent, CleanTarget, DeleteMode};
use crate::format::{age_days, format_bytes, format_relative_age, open_in_file_manager};
use crate::rules::Ecosystem;
use crate::scanner::{start_scan, ArtifactEntry, ScanEvent};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SortBy {
    SizeDesc,
    AgeOldest,
    NameAsc,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MinSizeFilter {
    All,
    Mb1,
    Mb10,
    Mb100,
}

impl MinSizeFilter {
    fn min_bytes(self) -> u64 {
        match self {
            MinSizeFilter::All => 0,
            MinSizeFilter::Mb1 => 1024 * 1024,
            MinSizeFilter::Mb10 => 10 * 1024 * 1024,
            MinSizeFilter::Mb100 => 100 * 1024 * 1024,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lang {
    En,
    Ru,
}

pub struct CleanStackApp {
    // Settings
    lang: Lang,
    dark_mode: bool,
    delete_mode: DeleteMode,

    // Target directory
    scan_path: String,

    // Scan state
    scanning: bool,
    scan_rx: Option<Receiver<ScanEvent>>,
    scan_cancel: Option<Arc<AtomicBool>>,
    dirs_scanned: usize,
    last_scan_duration: Option<Duration>,

    // Clean state
    cleaning: bool,
    clean_rx: Option<Receiver<CleanEvent>>,
    clean_completed: usize,
    clean_total: usize,
    clean_current: String,
    confirm_modal_open: bool,

    // Data & Filters
    entries: Vec<ArtifactEntry>,
    search_query: String,
    ecosystem_filter: Option<Ecosystem>,
    min_size_filter: MinSizeFilter,
    sort_by: SortBy,

    // Session metrics & notifications
    freed_session_bytes: u64,
    status_message: Option<(String, bool)>, // (message, is_error)
}

impl Default for CleanStackApp {
    fn default() -> Self {
        let default_path = dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .to_string_lossy()
            .into_owned();

        Self {
            lang: Lang::En,
            dark_mode: true,
            delete_mode: DeleteMode::Trash,
            scan_path: default_path,
            scanning: false,
            scan_rx: None,
            scan_cancel: None,
            dirs_scanned: 0,
            last_scan_duration: None,
            cleaning: false,
            clean_rx: None,
            clean_completed: 0,
            clean_total: 0,
            clean_current: String::new(),
            confirm_modal_open: false,
            entries: Vec::new(),
            search_query: String::new(),
            ecosystem_filter: None,
            min_size_filter: MinSizeFilter::All,
            sort_by: SortBy::SizeDesc,
            freed_session_bytes: 0,
            status_message: None,
        }
    }
}

impl CleanStackApp {
    fn is_ru(&self) -> bool {
        self.lang == Lang::Ru
    }

    fn t<'a>(&self, en: &'a str, ru: &'a str) -> &'a str {
        if self.is_ru() {
            ru
        } else {
            en
        }
    }

    fn trigger_scan(&mut self, ctx: &egui::Context) {
        if self.scanning || self.cleaning {
            return;
        }
        let path = PathBuf::from(self.scan_path.trim());
        self.entries.clear();
        self.dirs_scanned = 0;
        self.last_scan_duration = None;
        self.status_message = None;
        self.scanning = true;

        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let repaint_ctx = ctx.clone();

        start_scan(path, tx, Arc::clone(&cancel), move || {
            repaint_ctx.request_repaint();
        });

        self.scan_rx = Some(rx);
        self.scan_cancel = Some(cancel);
    }

    fn stop_scan(&mut self) {
        if let Some(cancel) = &self.scan_cancel {
            cancel.store(true, Ordering::Relaxed);
        }
    }

    fn trigger_clean(&mut self, ctx: &egui::Context) {
        if self.scanning || self.cleaning {
            return;
        }
        let targets: Vec<CleanTarget> = self
            .entries
            .iter()
            .filter(|e| e.selected)
            .map(|e| CleanTarget {
                id: e.id,
                path: e.path.clone(),
                kind: e.kind,
                size_bytes: e.size_bytes,
            })
            .collect();

        if targets.is_empty() {
            return;
        }

        self.cleaning = true;
        self.clean_completed = 0;
        self.clean_total = targets.len();
        self.clean_current.clear();
        self.status_message = None;

        let (tx, rx) = mpsc::channel();
        let repaint_ctx = ctx.clone();

        start_clean(targets, self.delete_mode, tx, move || {
            repaint_ctx.request_repaint();
        });

        self.clean_rx = Some(rx);
    }

    fn poll_background_events(&mut self) {
        // Poll scanner channel
        let mut scan_finished = false;
        let mut new_items = false;

        if let Some(rx) = &self.scan_rx {
            while let Ok(event) = rx.try_recv() {
                match event {
                    ScanEvent::Found(entry) => {
                        self.entries.push(entry);
                        new_items = true;
                    }
                    ScanEvent::Progress { dirs_scanned } => {
                        self.dirs_scanned = dirs_scanned;
                    }
                    ScanEvent::Done {
                        elapsed,
                        dirs_scanned,
                        cancelled,
                    } => {
                        self.dirs_scanned = dirs_scanned;
                        self.last_scan_duration = Some(elapsed);
                        scan_finished = true;
                        let msg = if cancelled {
                            self.t("Scan stopped by user.", "Сканирование остановлено.")
                                .to_string()
                        } else if self.is_ru() {
                            format!(
                                "Готово: проверено {} папок за {:.2} с.",
                                dirs_scanned,
                                elapsed.as_secs_f64()
                            )
                        } else {
                            format!(
                                "Done: scanned {} folders in {:.2}s.",
                                dirs_scanned,
                                elapsed.as_secs_f64()
                            )
                        };
                        self.status_message = Some((msg, false));
                    }
                    ScanEvent::Error(err) => {
                        scan_finished = true;
                        self.status_message = Some((err, true));
                    }
                }
            }
        }

        if new_items {
            self.sort_entries();
        }
        if scan_finished {
            self.scanning = false;
            self.scan_rx = None;
            self.scan_cancel = None;
        }

        // Poll cleaner channel
        let mut clean_finished = false;
        if let Some(rx) = &self.clean_rx {
            while let Ok(event) = rx.try_recv() {
                match event {
                    CleanEvent::Progress {
                        completed,
                        total,
                        current_path,
                    } => {
                        self.clean_completed = completed;
                        self.clean_total = total;
                        self.clean_current = current_path.display().to_string();
                    }
                    CleanEvent::ItemDeleted { id, freed_bytes } => {
                        self.freed_session_bytes += freed_bytes;
                        self.entries.retain(|e| e.id != id);
                    }
                    CleanEvent::ItemFailed { path, error } => {
                        self.status_message =
                            Some((format!("{}: {}", path.display(), error), true));
                    }
                    CleanEvent::Done {
                        deleted_count,
                        failed_count,
                        total_freed_bytes,
                    } => {
                        clean_finished = true;
                        let msg = if self.is_ru() {
                            if failed_count == 0 {
                                format!(
                                    "Очищено папок: {} (освобождено {}).",
                                    deleted_count,
                                    format_bytes(total_freed_bytes)
                                )
                            } else {
                                format!(
                                    "Очищено: {}, ошибок: {} (освобождено {}).",
                                    deleted_count,
                                    failed_count,
                                    format_bytes(total_freed_bytes)
                                )
                            }
                        } else if failed_count == 0 {
                            format!(
                                "Cleaned {} folders ({} freed).",
                                deleted_count,
                                format_bytes(total_freed_bytes)
                            )
                        } else {
                            format!(
                                "Cleaned {}, failed {} ({} freed).",
                                deleted_count,
                                failed_count,
                                format_bytes(total_freed_bytes)
                            )
                        };
                        self.status_message = Some((msg, failed_count > 0));
                    }
                }
            }
        }

        if clean_finished {
            self.cleaning = false;
            self.clean_rx = None;
            self.clean_current.clear();
        }
    }

    fn sort_entries(&mut self) {
        match self.sort_by {
            SortBy::SizeDesc => self
                .entries
                .sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes)),
            SortBy::AgeOldest => self
                .entries
                .sort_by(|a, b| a.last_modified.cmp(&b.last_modified)),
            SortBy::NameAsc => self.entries.sort_by(|a, b| {
                a.project_name
                    .to_ascii_lowercase()
                    .cmp(&b.project_name.to_ascii_lowercase())
            }),
        }
    }

    fn filtered_indices(&self) -> Vec<usize> {
        let query = self.search_query.trim().to_ascii_lowercase();
        let min_bytes = self.min_size_filter.min_bytes();
        self.entries
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                if e.size_bytes < min_bytes {
                    return false;
                }
                if let Some(eco) = self.ecosystem_filter {
                    if e.kind.ecosystem() != eco {
                        return false;
                    }
                }
                if !query.is_empty() {
                    let matches_name = e.project_name.to_ascii_lowercase().contains(&query);
                    let matches_art = e.artifact_name.to_ascii_lowercase().contains(&query);
                    let matches_path = e
                        .path
                        .to_string_lossy()
                        .to_ascii_lowercase()
                        .contains(&query);
                    if !(matches_name || matches_art || matches_path) {
                        return false;
                    }
                }
                true
            })
            .map(|(i, _)| i)
            .collect()
    }

    fn draw_metric_card(
        ui: &mut egui::Ui,
        title: &str,
        value: &str,
        subtitle: &str,
        accent: Color32,
        dark_mode: bool,
    ) {
        let fill = if dark_mode {
            Color32::from_rgb(28, 31, 38)
        } else {
            Color32::from_rgb(245, 247, 250)
        };
        let stroke = if dark_mode {
            Color32::from_rgb(48, 54, 66)
        } else {
            Color32::from_rgb(218, 223, 232)
        };

        egui::Frame::none()
            .fill(fill)
            .stroke(Stroke::new(1.0_f32, stroke))
            .rounding(Rounding::same(8.0))
            .inner_margin(egui::Margin::symmetric(14.0, 10.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical(|ui| {
                    ui.label(RichText::new(title).size(11.5).weak());
                    ui.add_space(2.0);
                    ui.label(RichText::new(value).size(22.0).strong().color(accent));
                    ui.add_space(1.0);
                    ui.label(RichText::new(subtitle).size(11.0).weak());
                });
            });
    }
}

impl eframe::App for CleanStackApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_background_events();

        if self.dark_mode {
            ctx.set_visuals(egui::Visuals::dark());
        } else {
            ctx.set_visuals(egui::Visuals::light());
        }

        // Top Header & Controls
        egui::TopBottomPanel::top("top_panel")
            .frame(
                egui::Frame::none()
                    .fill(ctx.style().visuals.panel_fill)
                    .inner_margin(egui::Margin::symmetric(16.0, 12.0)),
            )
            .show(ctx, |ui| {
                // Title Row
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("CleanStack")
                            .size(22.0)
                            .strong()
                            .color(Color32::from_rgb(90, 175, 255)),
                    );
                    ui.label(
                        RichText::new(self.t(
                            "Fast & safe developer artifact cleaner",
                            "Быстрый и безопасный очиститель dev-артефактов",
                        ))
                        .size(13.0)
                        .weak(),
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let theme_label = if self.dark_mode {
                            self.t("Light", "Светлая")
                        } else {
                            self.t("Dark", "Тёмная")
                        };
                        if ui.button(theme_label).clicked() {
                            self.dark_mode = !self.dark_mode;
                        }
                        let lang_label = match self.lang {
                            Lang::En => "RU",
                            Lang::Ru => "EN",
                        };
                        if ui.button(lang_label).clicked() {
                            self.lang = match self.lang {
                                Lang::En => Lang::Ru,
                                Lang::Ru => Lang::En,
                            };
                        }
                    });
                });

                ui.add_space(10.0);

                // Path picker & Scan button row
                ui.horizontal(|ui| {
                    ui.label(self.t("Folder:", "Папка:"));
                    let scan_hint = self.t(
                        "Select folder to scan...",
                        "Выберите папку для сканирования...",
                    );
                    let edit = egui::TextEdit::singleline(&mut self.scan_path)
                        .desired_width((ui.available_width() - 215.0).max(200.0))
                        .hint_text(scan_hint);
                    let resp = ui.add_enabled(!self.scanning && !self.cleaning, edit);
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        self.trigger_scan(ctx);
                    }

                    if ui
                        .add_enabled(
                            !self.scanning && !self.cleaning,
                            egui::Button::new(self.t("Browse...", "Обзор...")),
                        )
                        .clicked()
                    {
                        if let Some(folder) = rfd::FileDialog::new()
                            .set_directory(&self.scan_path)
                            .pick_folder()
                        {
                            self.scan_path = folder.to_string_lossy().into_owned();
                        }
                    }

                    if self.scanning {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(self.t("Stop", "Стоп")).color(Color32::WHITE),
                                )
                                .fill(Color32::from_rgb(195, 65, 65))
                                .min_size(Vec2::new(112.0, 26.0)),
                            )
                            .clicked()
                        {
                            self.stop_scan();
                        }
                    } else if ui
                        .add_enabled(
                            !self.cleaning && !self.scan_path.trim().is_empty(),
                            egui::Button::new(
                                RichText::new(self.t("Scan Now", "Сканировать"))
                                    .color(Color32::WHITE)
                                    .strong(),
                            )
                            .fill(Color32::from_rgb(46, 125, 233))
                            .min_size(Vec2::new(112.0, 26.0)),
                        )
                        .clicked()
                    {
                        self.trigger_scan(ctx);
                    }
                });

                ui.add_space(10.0);

                // Even 4-column Summary Cards
                let total_bytes: u64 = self.entries.iter().map(|e| e.size_bytes).sum();
                let selected_count = self.entries.iter().filter(|e| e.selected).count();
                let selected_bytes: u64 = self
                    .entries
                    .iter()
                    .filter(|e| e.selected)
                    .map(|e| e.size_bytes)
                    .sum();

                let speed_val = if self.scanning {
                    format!("{}...", self.dirs_scanned)
                } else if let Some(d) = self.last_scan_duration {
                    format!("{:.2}s", d.as_secs_f64())
                } else {
                    "—".to_string()
                };
                let speed_sub = if self.scanning {
                    self.t("scanning dirs", "проверено папок").to_string()
                } else {
                    format!(
                        "{} {}",
                        self.dirs_scanned,
                        self.t("dirs checked", "папок проверено")
                    )
                };

                let found_title = self.t("FOUND", "НАЙДЕНО").to_string();
                let found_sub = format!("{} {}", self.entries.len(), self.t("folders", "папок"));
                let sel_title = self.t("SELECTED", "ВЫБРАНО").to_string();
                let sel_sub = format!("{} {}", selected_count, self.t("folders", "папок"));
                let freed_title = self.t("FREED (SESSION)", "ОСВОБОЖДЕНО").to_string();
                let freed_sub = self.t("safe cleanup", "безопасная очистка").to_string();
                let speed_title = self.t("SCAN SPEED", "СКОРОСТЬ").to_string();
                let dark = self.dark_mode;

                ui.columns(4, |cols| {
                    Self::draw_metric_card(
                        &mut cols[0],
                        &found_title,
                        &format_bytes(total_bytes),
                        &found_sub,
                        Color32::from_rgb(90, 175, 255),
                        dark,
                    );
                    Self::draw_metric_card(
                        &mut cols[1],
                        &sel_title,
                        &format_bytes(selected_bytes),
                        &sel_sub,
                        Color32::from_rgb(235, 170, 60),
                        dark,
                    );
                    Self::draw_metric_card(
                        &mut cols[2],
                        &freed_title,
                        &format_bytes(self.freed_session_bytes),
                        &freed_sub,
                        Color32::from_rgb(72, 196, 118),
                        dark,
                    );
                    Self::draw_metric_card(
                        &mut cols[3],
                        &speed_title,
                        &speed_val,
                        &speed_sub,
                        Color32::from_rgb(175, 130, 245),
                        dark,
                    );
                });

                ui.add_space(10.0);

                // Filter & Bulk selection bar
                ui.horizontal_wrapped(|ui| {
                    let filter_hint = self.t(
                        "Filter by name or path...",
                        "Поиск по имени или пути...",
                    );
                    let all_eco_label = self.t("All ecosystems", "Все типы");
                    let all_sizes_label = self.t("All sizes", "Любой размер");
                    let sort_largest_label = self.t("Largest first", "Сначала большие");
                    let sort_oldest_label = self.t("Oldest first", "Сначала старые");
                    let sort_name_label = self.t("Project name (A-Z)", "По названию (A-Z)");

                    ui.add(
                        egui::TextEdit::singleline(&mut self.search_query)
                            .desired_width(190.0)
                            .hint_text(filter_hint),
                    );

                    let current_eco = self
                        .ecosystem_filter
                        .map(|e| e.label())
                        .unwrap_or(all_eco_label);
                    egui::ComboBox::from_id_salt("eco_filter")
                        .selected_text(current_eco)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut self.ecosystem_filter,
                                None,
                                all_eco_label,
                            );
                            for &eco in Ecosystem::ALL {
                                ui.selectable_value(
                                    &mut self.ecosystem_filter,
                                    Some(eco),
                                    eco.label(),
                                );
                            }
                        });

                    let size_label = match self.min_size_filter {
                        MinSizeFilter::All => all_sizes_label,
                        MinSizeFilter::Mb1 => "> 1 MB",
                        MinSizeFilter::Mb10 => "> 10 MB",
                        MinSizeFilter::Mb100 => "> 100 MB",
                    };
                    egui::ComboBox::from_id_salt("size_filter")
                        .selected_text(size_label)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut self.min_size_filter,
                                MinSizeFilter::All,
                                all_sizes_label,
                            );
                            ui.selectable_value(
                                &mut self.min_size_filter,
                                MinSizeFilter::Mb1,
                                "> 1 MB",
                            );
                            ui.selectable_value(
                                &mut self.min_size_filter,
                                MinSizeFilter::Mb10,
                                "> 10 MB",
                            );
                            ui.selectable_value(
                                &mut self.min_size_filter,
                                MinSizeFilter::Mb100,
                                "> 100 MB",
                            );
                        });

                    let sort_label = match self.sort_by {
                        SortBy::SizeDesc => self.t("Sort: Largest", "Сорт: Размер"),
                        SortBy::AgeOldest => self.t("Sort: Oldest", "Сорт: Старые"),
                        SortBy::NameAsc => self.t("Sort: Name", "Сорт: Имя"),
                    };
                    let prev_sort = self.sort_by;
                    egui::ComboBox::from_id_salt("sort_by")
                        .selected_text(sort_label)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut self.sort_by,
                                SortBy::SizeDesc,
                                sort_largest_label,
                            );
                            ui.selectable_value(
                                &mut self.sort_by,
                                SortBy::AgeOldest,
                                sort_oldest_label,
                            );
                            ui.selectable_value(
                                &mut self.sort_by,
                                SortBy::NameAsc,
                                sort_name_label,
                            );
                        });
                    if self.sort_by != prev_sort {
                        self.sort_entries();
                    }

                    ui.separator();

                    let visible = self.filtered_indices();
                    if ui.button(self.t("Select All", "Выбрать все")).clicked() {
                        for idx in &visible {
                            self.entries[*idx].selected = true;
                        }
                    }
                    if ui.button(self.t("Clear", "Снять")).clicked() {
                        for idx in &visible {
                            self.entries[*idx].selected = false;
                        }
                    }
                    if ui.button(self.t("Older 30d", "Старше 30д")).clicked() {
                        for idx in &visible {
                            self.entries[*idx].selected =
                                age_days(self.entries[*idx].last_modified) >= 30;
                        }
                    }
                    if ui.button(self.t("Older 90d", "Старше 90д")).clicked() {
                        for idx in &visible {
                            self.entries[*idx].selected =
                                age_days(self.entries[*idx].last_modified) >= 90;
                        }
                    }
                });
            });

        // Bottom Action & Safety Bar
        egui::TopBottomPanel::bottom("bottom_panel")
            .frame(
                egui::Frame::none()
                    .fill(ctx.style().visuals.panel_fill)
                    .inner_margin(egui::Margin::symmetric(16.0, 10.0)),
            )
            .show(ctx, |ui| {
                if self.cleaning {
                    let frac = if self.clean_total > 0 {
                        self.clean_completed as f32 / self.clean_total as f32
                    } else {
                        0.0
                    };
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::ProgressBar::new(frac)
                                .desired_width(260.0)
                                .text(format!("{}/{}", self.clean_completed, self.clean_total)),
                        );
                        ui.label(RichText::new(&self.clean_current).size(12.0).weak());
                    });
                    ui.add_space(6.0);
                } else if let Some((msg, is_err)) = &self.status_message {
                    let color = if *is_err {
                        Color32::from_rgb(235, 95, 95)
                    } else {
                        Color32::from_rgb(80, 195, 120)
                    };
                    ui.label(RichText::new(msg).color(color).size(12.5));
                    ui.add_space(4.0);
                }

                ui.horizontal(|ui| {
                    // Checked by default = Safe Recycle Bin mode (intuitive!)
                    let mut use_trash = self.delete_mode == DeleteMode::Trash;
                    let safe_text = if use_trash {
                        RichText::new(self.t(
                            "Move to Recycle Bin (safe, recoverable)",
                            "Перемещать в Корзину (безопасно, можно восстановить)",
                        ))
                        .color(Color32::from_rgb(80, 195, 120))
                    } else {
                        RichText::new(self.t(
                            "Permanent delete enabled (bypasses Recycle Bin!)",
                            "Удаление навсегда (минуя Корзину!)",
                        ))
                        .color(Color32::from_rgb(235, 95, 90))
                        .strong()
                    };
                    if ui
                        .add_enabled(!self.cleaning, egui::Checkbox::new(&mut use_trash, safe_text))
                        .changed()
                    {
                        self.delete_mode = if use_trash {
                            DeleteMode::Trash
                        } else {
                            DeleteMode::Permanent
                        };
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let selected_count = self.entries.iter().filter(|e| e.selected).count();
                        let selected_bytes: u64 = self
                            .entries
                            .iter()
                            .filter(|e| e.selected)
                            .map(|e| e.size_bytes)
                            .sum();

                        let btn_text = if selected_count > 0 {
                            format!(
                                "{} ({})",
                                self.t("Clean Selected", "Очистить выбранное"),
                                format_bytes(selected_bytes)
                            )
                        } else {
                            self.t("Clean Selected", "Очистить выбранное").to_string()
                        };

                        let btn_color = if self.delete_mode == DeleteMode::Permanent {
                            Color32::from_rgb(200, 60, 60)
                        } else {
                            Color32::from_rgb(46, 155, 95)
                        };

                        if ui
                            .add_enabled(
                                !self.scanning && !self.cleaning && selected_count > 0,
                                egui::Button::new(
                                    RichText::new(btn_text).color(Color32::WHITE).strong(),
                                )
                                .fill(btn_color)
                                .min_size(Vec2::new(195.0, 30.0)),
                            )
                            .clicked()
                        {
                            self.confirm_modal_open = true;
                        }
                    });
                });
            });

        // Main Results Table
        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(ctx.style().visuals.extreme_bg_color)
                    .inner_margin(egui::Margin::symmetric(14.0, 6.0)),
            )
            .show(ctx, |ui| {
                let visible = self.filtered_indices();

                if self.entries.is_empty() {
                    ui.vertical_centered(|ui| {
                        ui.add_space(90.0);
                        if self.scanning {
                            ui.spinner();
                            ui.add_space(10.0);
                            ui.label(
                                RichText::new(self.t(
                                    "Scanning directories in parallel...",
                                    "Параллельное сканирование папок...",
                                ))
                                .size(16.0),
                            );
                        } else {
                            ui.label(
                                RichText::new(self.t(
                                    "Choose a folder above and click Scan Now",
                                    "Выберите папку сверху и нажмите «Сканировать»",
                                ))
                                .size(16.0)
                                .weak(),
                            );
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new(self.t(
                                    "Safety guarantee: Only verified project build folders (with matching package.json, Cargo.toml, pyvenv.cfg, etc.) are shown.\nSystem folders, IDE extensions, toolchains, and symlinks are always protected, and Recycle Bin mode is enabled by default.",
                                    "Гарантия безопасности: показываются только подтверждённые папки сборки (рядом с package.json, Cargo.toml, pyvenv.cfg и др.).\nСистемные папки, расширения IDE, Conda/тулчейны и ссылки всегда защищены, а по умолчанию всё отправляется в Корзину.",
                                ))
                                .size(12.5)
                                .weak(),
                            );
                        }
                    });
                    return;
                }

                let max_size = self
                    .entries
                    .iter()
                    .map(|e| e.size_bytes)
                    .max()
                    .unwrap_or(1)
                    .max(1);

                let is_ru = self.is_ru();

                TableBuilder::new(ui)
                    .striped(true)
                    .resizable(false)
                    .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                    .column(Column::exact(28.0)) // checkbox
                    .column(Column::exact(155.0).clip(true)) // project
                    .column(Column::exact(76.0)) // ecosystem
                    .column(Column::exact(106.0).clip(true)) // artifact
                    .column(Column::exact(88.0)) // size
                    .column(Column::exact(82.0)) // modified
                    .column(Column::remainder().at_least(120.0).clip(true)) // path
                    .column(Column::exact(68.0)) // open button
                    .header(26.0, |mut header| {
                        header.col(|ui| {
                            ui.label("");
                        });
                        header.col(|ui| {
                            ui.strong(self.t("Project", "Проект"));
                        });
                        header.col(|ui| {
                            ui.strong(self.t("Type", "Тип"));
                        });
                        header.col(|ui| {
                            ui.strong(self.t("Folder", "Папка"));
                        });
                        header.col(|ui| {
                            ui.strong(self.t("Size", "Размер"));
                        });
                        header.col(|ui| {
                            ui.strong(self.t("Modified", "Изменён"));
                        });
                        header.col(|ui| {
                            ui.strong(self.t("Path", "Путь"));
                        });
                        header.col(|ui| {
                            ui.strong(self.t("Open", "Папка"));
                        });
                    })
                    .body(|body| {
                        body.rows(28.0, visible.len(), |mut row| {
                            let idx = visible[row.index()];
                            let entry = &mut self.entries[idx];

                            row.col(|ui| {
                                ui.add_enabled(
                                    !self.cleaning,
                                    egui::Checkbox::without_text(&mut entry.selected),
                                );
                            });

                            row.col(|ui| {
                                ui.add(
                                    egui::Label::new(RichText::new(&entry.project_name).strong())
                                        .truncate(),
                                )
                                .on_hover_text(&entry.project_name);
                            });

                            row.col(|ui| {
                                let eco = entry.kind.ecosystem();
                                let (r, g, b) = eco.badge_rgb();
                                egui::Frame::none()
                                    .fill(Color32::from_rgba_unmultiplied(r, g, b, 45))
                                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(r, g, b)))
                                    .rounding(Rounding::same(4.0))
                                    .inner_margin(egui::Margin::symmetric(6.0, 2.0))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(eco.label())
                                                .size(11.5)
                                                .color(Color32::from_rgb(r, g, b))
                                                .strong(),
                                        );
                                    });
                            });

                            row.col(|ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&entry.artifact_name)
                                            .monospace()
                                            .size(12.0),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(format!(
                                    "Verified by marker: {}",
                                    entry.kind.marker_description()
                                ));
                            });

                            row.col(|ui| {
                                let ratio = entry.size_bytes as f32 / max_size as f32;
                                let size_color = if ratio > 0.6 {
                                    Color32::from_rgb(240, 120, 90)
                                } else if ratio > 0.25 {
                                    Color32::from_rgb(235, 185, 75)
                                } else {
                                    ui.style().visuals.text_color()
                                };
                                ui.label(
                                    RichText::new(format_bytes(entry.size_bytes))
                                        .color(size_color)
                                        .strong(),
                                )
                                .on_hover_text(format!("{} files", entry.file_count));
                            });

                            row.col(|ui| {
                                ui.label(
                                    RichText::new(format_relative_age(entry.last_modified, is_ru))
                                        .size(12.0)
                                        .weak(),
                                );
                            });

                            row.col(|ui| {
                                let full = entry.path.display().to_string();
                                ui.add(
                                    egui::Label::new(RichText::new(&full).size(11.5).weak())
                                        .truncate(),
                                )
                                .on_hover_text(full);
                            });

                            row.col(|ui| {
                                if ui
                                    .small_button(if is_ru { "Открыть" } else { "Open" })
                                    .clicked()
                                {
                                    open_in_file_manager(&entry.path);
                                }
                            });
                        });
                    });
            });

        // Confirmation Modal
        if self.confirm_modal_open {
            let preview_items: Vec<(String, u64)> = self
                .entries
                .iter()
                .filter(|e| e.selected)
                .map(|e| (e.path.display().to_string(), e.size_bytes))
                .collect();
            let total_bytes: u64 = preview_items.iter().map(|(_, s)| *s).sum();
            let count = preview_items.len();

            egui::Window::new(self.t("Confirm Cleanup", "Подтверждение очистки"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.set_min_width(440.0);
                    let mode_desc = match self.delete_mode {
                        DeleteMode::Trash => self.t(
                            "Selected folders will be moved to the Recycle Bin (recoverable).",
                            "Выбранные папки будут перемещены в Корзину (их можно восстановить).",
                        ),
                        DeleteMode::Permanent => self.t(
                            "WARNING: Selected folders will be PERMANENTLY deleted!",
                            "ВНИМАНИЕ: Выбранные папки будут удалены НАВСЕГДА!",
                        ),
                    };

                    let mode_color = match self.delete_mode {
                        DeleteMode::Trash => Color32::from_rgb(80, 195, 120),
                        DeleteMode::Permanent => Color32::from_rgb(235, 90, 90),
                    };

                    ui.label(RichText::new(mode_desc).color(mode_color).strong());
                    ui.add_space(8.0);
                    ui.label(format!(
                        "{}: {} ({})",
                        self.t("Folders to clean", "Папок к очистке"),
                        count,
                        format_bytes(total_bytes)
                    ));

                    ui.add_space(6.0);
                    egui::ScrollArea::vertical().max_height(150.0).show(ui, |ui| {
                        for (path_str, size) in preview_items.iter().take(12) {
                            ui.label(
                                RichText::new(format!("• {} ({})", path_str, format_bytes(*size)))
                                    .size(11.5)
                                    .monospace(),
                            );
                        }
                        if count > 12 {
                            ui.label(
                                RichText::new(format!(
                                    "... +{} {}",
                                    count - 12,
                                    self.t("more", "ещё")
                                ))
                                .weak(),
                            );
                        }
                    });

                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if ui.button(self.t("Cancel", "Отмена")).clicked() {
                            self.confirm_modal_open = false;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let confirm_color = match self.delete_mode {
                                DeleteMode::Trash => Color32::from_rgb(46, 155, 95),
                                DeleteMode::Permanent => Color32::from_rgb(200, 60, 60),
                            };
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(self.t("Yes, Clean Now", "Да, очистить"))
                                            .color(Color32::WHITE)
                                            .strong(),
                                    )
                                    .fill(confirm_color),
                                )
                                .clicked()
                            {
                                self.confirm_modal_open = false;
                                self.trigger_clean(ctx);
                            }
                        });
                    });
                });
        }
    }
}
