use std::collections::BTreeSet;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use eframe::egui;
use egui_plot::PlotPoint;
use crate::backend::loader::CsvLoader;
use crate::backend::query::Query;
use crate::backend::save::atomic_write;
use crate::backend::table::Table;
use crate::backend::analysis::ColumnProfile;
use crate::backend::settings::Settings;
use crate::gui::theme::{self, Palette};
use crate::gui::widgets::{HEADER_HEIGHT, primary_button};

mod actions;
mod menu;
mod shell;
mod views;

use menu::{Command, MenuBar};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// Graph axis that plots the row number instead of a column
const ROW_AXIS: usize = usize::MAX;

const ICON_PNG: &[u8] = include_bytes!("../../assets/icon-256.png");

fn file_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map_or_else(|| path.to_string(), |n| n.to_string_lossy().into_owned())
}

#[derive(PartialEq, Clone, Copy, Debug)]
pub enum ViewMode {
    Table,
    Text,
    Graph,
}

/// Vim-like editor modes (only active when keybinding_mode is Vim)
#[derive(PartialEq, Clone, Copy, Default)]
pub enum VimMode {
    #[default]
    Normal,
    Insert,
}

/// Rows being searched and sorted in the background
struct Job {
    result: Receiver<Vec<u32>>,
    cancel: Arc<AtomicBool>,
}

pub struct EditorState {
    // Keeps each open file's scroll position and widgets apart
    id: u64,
    // Set when the user chose not to save before quitting
    discard_ok: bool,
    table: Table,
    // Search, filters and sort, what the shown rows were last built from
    query: Query,
    applied: Query,
    applied_offset: usize,
    // Rows on show, in order; None shows them all
    view: Option<Vec<u32>>,
    job: Option<Job>,
    stale: bool,
    show_filters: bool,
    focus_search: bool,
    // Whole rows picked by their numbers, and where a range starts
    marked: BTreeSet<usize>,
    anchor: usize,
    scroll_to: Option<usize>,
    view_mode: ViewMode,
    input_buffer: String,
    editing_cell: Option<(usize, usize)>,
    filename: String,
    word_wrap: bool,
    json_modal: Option<(usize, String)>,
    num_columns: usize,
    column_widths: Vec<f32>,
    selected_cell: Option<(usize, usize)>,
    edit_modal: Option<(usize, usize, String)>,
    // Graph state
    graph_x_col: usize,
    graph_y_col: usize,
    // Plotted points and the columns they came from
    plot: Option<((usize, usize), Vec<PlotPoint>)>,
    // Show an opened file's first row as column names
    header_row: bool,
    // Column profile for HUD
    column_profile: Option<ColumnProfile>,
    // Vim mode state
    vim_mode: VimMode,
    // Result of the last save or export; the export thread writes to it too
    status: Arc<Mutex<Option<String>>>,
    // Whether `filename` is a file we can save back to
    on_disk: bool,
}

impl EditorState {
    fn new(table: Table, filename: String, on_disk: bool) -> Self {
        let num_columns = table.num_cols();
        let mut state = Self {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            discard_ok: false,
            table,
            query: Query::default(),
            applied: Query::default(),
            applied_offset: 1,
            view: None,
            job: None,
            stale: false,
            show_filters: false,
            focus_search: false,
            marked: BTreeSet::new(),
            anchor: 0,
            scroll_to: None,
            view_mode: ViewMode::Table,
            input_buffer: String::new(),
            editing_cell: None,
            filename,
            word_wrap: false,
            json_modal: None,
            num_columns,
            column_widths: vec![100.0; num_columns],
            selected_cell: None,
            edit_modal: None,
            graph_x_col: 0,
            graph_y_col: 0,
            plot: None,
            header_row: true,
            column_profile: None,
            vim_mode: VimMode::Normal,
            status: Arc::default(),
            on_disk,
        };
        state.pick_graph_columns();
        state
    }

    /// Start the graph on columns that hold numbers, judged from the first rows.
    fn pick_graph_columns(&mut self) {
        let first = self.header_offset();
        let sample: Vec<_> = (first..self.row_count().min(first + 50))
            .map(|r| self.row_fields(r))
            .collect();
        let mut numeric = (0..self.num_columns).filter(|&col| {
            let values = sample.iter().filter_map(|row| row.get(col)).filter(|v| !v.trim().is_empty());
            let (mut total, mut numbers) = (0, 0);
            for value in values {
                total += 1;
                numbers += usize::from(value.trim().parse::<f64>().is_ok());
            }
            total > 0 && numbers * 5 >= total * 4
        });
        (self.graph_x_col, self.graph_y_col) = match (numeric.next(), numeric.next()) {
            (Some(x), Some(y)) => (x, y),
            (Some(y), None) => (ROW_AXIS, y),
            _ => (ROW_AXIS, 0),
        };
    }

    /// Load a CSV or .kol file.
    fn open(path: &Path) -> anyhow::Result<Self> {
        let filename = path.to_string_lossy().to_string();
        if crate::backend::kol::is_kol_file(path) {
            let (csv, _) = crate::backend::kol::load_kol(path)?;
            Ok(Self::new(Table::from_csv(&csv)?, filename, true))
        } else {
            let loader = CsvLoader::new(path)?;
            let widths = loader.estimate_column_widths();
            let mut state = Self::new(Table::open(loader)?, filename, true);
            state.column_widths = widths;
            Ok(state)
        }
    }

    /// Rows at the top that are shown as headers instead of data
    fn header_offset(&self) -> usize {
        usize::from(self.header_row && self.table.len() > 0)
    }

    fn column_name(&self, col: usize) -> String {
        Some(self.header_offset())
            .filter(|&offset| offset == 1)
            .map(|_| self.table.cell(0, col))
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| format!("Column {}", col + 1))
    }

    /// All column names, reading the header row once
    fn column_names(&self) -> Vec<String> {
        let header = if self.header_offset() == 1 { self.row_fields(0) } else { Vec::new() };
        let mut header = header.into_iter();
        (0..self.num_columns)
            .map(|c| header.next().filter(|n| !n.is_empty()).unwrap_or_else(|| format!("Column {}", c + 1)))
            .collect()
    }

    fn row_count(&self) -> usize {
        self.table.len()
    }

    /// A row as currently edited.
    fn row_fields(&self, row: usize) -> Vec<String> {
        self.table.row(row)
    }

    fn graph_points(&self) -> Vec<[f64; 2]> {
        let offset = self.header_offset();
        // Limited to 5000 rows to keep plotting responsive
        (0..self.shown_len().min(5000))
            .filter_map(|index| {
                let row = self.shown_row(index);
                let fields = self.row_fields(row);
                let number = |col: usize| {
                    if col == ROW_AXIS {
                        Some((row + 1 - offset.min(row + 1)) as f64)
                    } else {
                        fields.get(col)?.trim().parse::<f64>().ok()
                    }
                };
                Some([number(self.graph_x_col)?, number(self.graph_y_col)?])
            })
            .collect()
    }

    fn has_unsaved(&self) -> bool {
        let differs = |row: usize, col: usize, value: &str| {
            self.row_fields(row).get(col).map_or("", String::as_str) != value
        };
        self.table.is_dirty()
            || self.editing_cell.is_some_and(|(r, c)| differs(r, c, &self.input_buffer))
            || self.edit_modal.as_ref().is_some_and(|(r, c, text)| differs(*r, *c, text))
    }

    /// Save to the current file, or ask for one. False if nothing was saved.
    fn save(&mut self) -> bool {
        if self.on_disk {
            let path = std::path::PathBuf::from(&self.filename);
            self.save_to(&path)
        } else {
            self.save_as()
        }
    }

    fn save_as(&mut self) -> bool {
        let mut dialog = rfd::FileDialog::new().add_filter("CSV", &["csv"]);
        dialog = dialog.add_filter("Kolom", &["kol"]);
        match dialog.save_file() {
            Some(path) => self.save_to(&path),
            None => false,
        }
    }

    fn set_cell(&mut self, row: usize, col: usize, value: String) {
        self.table.set_cells([(row, col, value)]);
        self.plot = None;
    }

    /// Commit a cell that is still being typed in, so saving includes it.
    fn commit_pending_edit(&mut self) {
        if let Some((row, col)) = self.editing_cell.take() {
            let value = self.input_buffer.clone();
            self.set_cell(row, col, value);
        }
    }

    fn save_to(&mut self, path: &Path) -> bool {
        self.commit_pending_edit();
        let result = if crate::backend::kol::is_kol_file(path) {
            let mut csv = Vec::new();
            self.table.write(&mut csv).and_then(|()| {
                let metadata = crate::backend::kol::KolMetadata::default();
                crate::backend::kol::save_kol(path, &String::from_utf8_lossy(&csv), &metadata)
            })
        } else {
            atomic_write(path, |file| self.table.write(file))
        };
        let saved = result.is_ok();
        let message = match result {
            Ok(()) => {
                self.on_disk = true;
                self.filename = path.to_string_lossy().to_string();
                self.table.mark_saved();
                format!("Saved {}", path.display())
            }
            Err(e) => format!("Save failed: {:#}", e),
        };
        *self.status.lock().unwrap() = Some(message);
        saved
    }

    /// Export the data as currently shown, including unsaved edits.
    fn export_json(&mut self, output: std::path::PathBuf, ctx: egui::Context) {
        self.commit_pending_edit();
        let table = self.table.snapshot();
        let status = self.status.clone();
        *status.lock().unwrap() = Some("Exporting...".to_string());

        std::thread::spawn(move || {
            let result = (|| -> anyhow::Result<()> {
                let mut current = tempfile::NamedTempFile::new()?;
                table.write(current.as_file_mut())?;
                current.flush()?;
                let input = current.path().to_string_lossy();
                crate::backend::export::export_to_json(&input, &output.to_string_lossy())
            })();
            *status.lock().unwrap() = Some(match result {
                Ok(()) => format!("Exported {}", output.display()),
                Err(e) => format!("Export failed: {:#}", e),
            });
            ctx.request_repaint();
        });
    }
}

/// What the unsaved-changes prompt is holding back
#[derive(Clone, Copy)]
enum Pending {
    CloseFile(u64),
    Quit,
}

pub struct GuiApp {
    documents: Vec<EditorState>,
    active: Option<usize>,
    settings: Settings,
    show_settings: bool,
    show_about: bool,
    // Which secondary window has the keyboard, for Cmd+W
    about_focused: bool,
    settings_window: crate::gui::windows::settings::SettingsWindow,
    show_new_csv_dialog: bool,
    new_csv_columns: usize,
    new_csv_rows: usize,
    // Waiting for the user to save or discard changes, and for which file
    pending: Option<(Pending, u64)>,
    quit_confirmed: bool,
    error: Option<String>,
    menu: MenuBar,
    // What the current style and fonts were built from
    look: Option<(Palette, f32)>,
    mono_font: String,
    logo: egui::TextureHandle,
    // Whether the system blur is behind the window
    glass: bool,
}

impl GuiApp {
    pub fn new(cc: &eframe::CreationContext<'_>, file: Option<std::path::PathBuf>) -> Self {
        let mut settings = Settings::load();

        settings.load_custom_themes();

        theme::install_fonts(&cc.egui_ctx, &settings.font_family);
        crate::gui::finder::wake_with(&cc.egui_ctx);
        // The title bars' appearance is chosen here, from the app's own theme setting
        cc.egui_ctx.options_mut(|o| o.sync_window_theme = false);
        let icon = eframe::icon_data::from_png_bytes(ICON_PNG).expect("bundled icon is a valid PNG");
        let logo = cc.egui_ctx.load_texture(
            "logo",
            egui::ColorImage::from_rgba_unmultiplied([icon.width as usize, icon.height as usize], &icon.rgba),
            egui::TextureOptions::LINEAR,
        );

        let mut app = Self {
            documents: Vec::new(),
            active: None,
            show_settings: false,
            show_about: false,
            about_focused: false,
            settings_window: crate::gui::windows::settings::SettingsWindow::new(),
            show_new_csv_dialog: false,
            new_csv_columns: 5,
            new_csv_rows: 10,
            pending: None,
            quit_confirmed: false,
            error: None,
            menu: MenuBar::install(&cc.egui_ctx),
            look: None,
            mono_font: settings.font_family.clone(),
            logo,
            glass: crate::gui::vibrancy::install(cc),
            settings,
        };
        if let Some(path) = file {
            app.open(&path);
        }
        app
    }

    fn active_document(&mut self) -> Option<&mut EditorState> {
        self.documents.get_mut(self.active?)
    }

    /// Open a file, or switch to it if it is already open.
    fn open(&mut self, path: &Path) {
        let same = |a: &Path| std::fs::canonicalize(a).ok() == std::fs::canonicalize(path).ok();
        if let Some(index) = self.documents.iter().position(|d| d.on_disk && same(Path::new(&d.filename))) {
            self.show(index);
            return;
        }
        match EditorState::open(path) {
            Ok(document) => {
                self.settings.add_recent_file(&document.filename);
                self.add(document);
            }
            Err(e) => self.error = Some(format!("{}\n{e:#}", path.display())),
        }
    }

    fn add(&mut self, document: EditorState) {
        self.documents.push(document);
        self.show(self.documents.len() - 1);
    }

    fn show(&mut self, index: usize) {
        if let Some(current) = self.active_document() {
            current.commit_pending_edit();
        }
        self.active = Some(index);
    }

    fn remove(&mut self, id: u64) {
        let Some(index) = self.documents.iter().position(|d| d.id == id) else { return };
        self.documents.remove(index);
        self.active = match self.active {
            _ if self.documents.is_empty() => None,
            Some(active) if active > index => Some(active - 1),
            Some(active) => Some(active.min(self.documents.len() - 1)),
            None => None,
        };
    }

    fn close_file(&mut self, index: usize) {
        let Some(document) = self.documents.get(index) else { return };
        let id = document.id;
        if document.has_unsaved() {
            self.show(index);
            self.pending = Some((Pending::CloseFile(id), id));
        } else {
            self.remove(id);
        }
    }

    /// Quit, asking about each file with unsaved changes first.
    fn quit(&mut self, ctx: &egui::Context) {
        match self.documents.iter().position(|d| !d.discard_ok && d.has_unsaved()) {
            Some(index) => {
                self.show(index);
                self.pending = Some((Pending::Quit, self.documents[index].id));
            }
            None => {
                self.quit_confirmed = true;
                ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
            }
        }
    }

    fn run(&mut self, command: Command, ctx: &egui::Context) {
        // The prompt must be answered first
        if self.pending.is_some() {
            return;
        }
        match command {
            Command::About => self.show_about = true,
            Command::Settings => self.show_settings = true,
            Command::Quit => self.quit(ctx),
            Command::New => self.show_new_csv_dialog = true,
            Command::Open => {
                let dialog = rfd::FileDialog::new().add_filter("CSV / Kolom", &["csv", "kol"]);
                for path in dialog.pick_files().unwrap_or_default() {
                    self.open(&path);
                }
            }
            Command::OpenPath(path) => self.open(&path),
            Command::ClearRecent => {
                self.settings.recent_files.clear();
                self.settings.save();
            }
            Command::Close => {
                if self.settings_window.focused {
                    self.show_settings = false;
                    self.settings_window.closed();
                } else if self.about_focused {
                    self.show_about = false;
                    self.about_focused = false;
                } else if let Some(index) = self.active {
                    self.close_file(index);
                } else {
                    self.quit(ctx);
                }
            }
            Command::CloseFile(index) => self.close_file(index),
            Command::Show(index) => self.show(index),
            Command::Save => {
                if let Some(document) = self.active_document() {
                    document.save();
                }
            }
            Command::SaveAs => {
                if let Some(document) = self.active_document() {
                    document.save_as();
                }
            }
            Command::Export => {
                if let Some(document) = self.active_document()
                    && let Some(path) = rfd::FileDialog::new().add_filter("JSON", &["json"]).save_file() {
                        document.export_json(path, ctx.clone());
                    }
            }
            Command::Undo | Command::Redo => {
                let redo = command == Command::Redo;
                // A text field being typed in keeps its own history
                if ctx.egui_wants_keyboard_input() {
                    let mut modifiers = egui::Modifiers::COMMAND;
                    modifiers.mac_cmd = true;
                    modifiers.shift = redo;
                    ctx.input_mut(|i| {
                        i.events.push(egui::Event::Key {
                            key: egui::Key::Z,
                            physical_key: None,
                            pressed: true,
                            repeat: false,
                            modifiers,
                        })
                    });
                } else if let Some(document) = self.active_document() {
                    document.step_history(redo);
                }
            }
            Command::ToggleSidebar => {
                self.settings.show_sidebar = !self.settings.show_sidebar;
                self.settings.save();
            }
            Command::View(view) => {
                if let Some(document) = self.active_document() {
                    document.view_mode = view;
                }
            }
            Command::ToggleProfile => self.settings.show_profile_hud = !self.settings.show_profile_hud,
            Command::Find => {
                if let Some(document) = self.active_document() {
                    document.focus_search = true;
                }
            }
            Command::AddRow => {
                if let Some(document) = self.active_document() {
                    document.add_row(false);
                }
            }
            Command::DeleteRows => {
                if let Some(document) = self.active_document() {
                    document.delete_rows();
                }
            }
        }
    }

    fn new_csv_dialog(&mut self, ctx: &egui::Context) {
        if !self.show_new_csv_dialog {
            return;
        }
        let (mut create, mut cancel) = (false, false);
        egui::Modal::new(egui::Id::unique("new_csv")).show(ctx, |ui| {
            ui.heading("New CSV");
            egui::Grid::new("new_csv_size").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
                ui.label("Columns");
                ui.add(egui::DragValue::new(&mut self.new_csv_columns).range(1..=100));
                ui.end_row();
                ui.label("Rows");
                ui.add(egui::DragValue::new(&mut self.new_csv_rows).range(1..=1000));
                ui.end_row();
            });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                cancel = ui.button("Cancel").clicked();
                create = primary_button(ui, "Create").clicked();
            });
        });
        if create {
            let (cols, rows) = (self.new_csv_columns, self.new_csv_rows);
            self.add(EditorState::new(Table::blank(cols, rows), "Untitled.csv".to_string(), false));
        }
        if create || cancel {
            self.show_new_csv_dialog = false;
        }
    }

    fn alerts(&mut self, ctx: &egui::Context) {
        if let Some(message) = &self.error {
            let mut dismissed = false;
            egui::Modal::new(egui::Id::unique("open_error")).show(ctx, |ui| {
                ui.set_max_width(420.0);
                ui.heading("That file could not be opened");
                ui.label(message);
                ui.add_space(10.0);
                dismissed = primary_button(ui, "OK").clicked();
            });
            if dismissed {
                self.error = None;
            }
        }

        let Some((pending, id)) = self.pending else { return };
        let Some(document) = self.documents.iter_mut().find(|d| d.id == id) else {
            self.pending = None;
            return;
        };
        let (mut save, mut discard, mut cancel) = (false, false, false);
        egui::Modal::new(egui::Id::unique("unsaved_changes")).show(ctx, |ui| {
            ui.heading(format!("Save changes to {}?", file_name(&document.filename)));
            ui.label("Your changes are lost if you don't save them.");
            if let Some(message) = document.status.lock().unwrap().as_deref() {
                ui.colored_label(ui.visuals().error_fg_color, message);
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                discard = ui.button("Don't Save").clicked();
                ui.add_space(24.0);
                cancel = ui.button("Cancel").clicked();
                save = primary_button(ui, "Save").clicked();
            });
        });

        if save {
            if let Some((r, c, text)) = document.edit_modal.take() {
                document.set_cell(r, c, text);
            }
            // A failed or cancelled save keeps the prompt open
            save = document.save();
        }
        if cancel {
            self.pending = None;
            self.documents.iter_mut().for_each(|d| d.discard_ok = false);
        } else if save || discard {
            self.pending = None;
            match pending {
                Pending::CloseFile(id) => self.remove(id),
                Pending::Quit => {
                    if let Some(document) = self.documents.iter_mut().find(|d| d.id == id) {
                        document.discard_ok = discard;
                    }
                    self.quit(ctx);
                }
            }
        }
    }
}

impl eframe::App for GuiApp {
    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        // Nothing but the panels themselves may hide the blur
        if self.glass { [0.0; 4] } else { visuals.panel_fill.to_normalized_gamma_f32() }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = &ui.ctx().clone();
        crate::gui::vibrancy::center_window_buttons(frame, HEADER_HEIGHT.into());
        // Restyle only when something it depends on changed
        let system_dark = ctx.system_theme() != Some(egui::Theme::Light);
        let palette = Palette::for_settings(&self.settings, system_dark);
        let chrome = theme::window_theme(self.settings.theme, palette.dark);
        if self.look != Some((palette, self.settings.font_size)) {
            palette.apply(ctx, self.settings.font_size);
            self.look = Some((palette, self.settings.font_size));
            // The window's own chrome follows the theme too
            ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(chrome));
        }
        if self.mono_font != self.settings.font_family {
            self.mono_font = self.settings.font_family.clone();
            theme::install_fonts(ctx, &self.mono_font);
        }

        self.menu.set_recent(&self.settings.recent_files);
        for command in self.menu.commands() {
            self.run(command, ctx);
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.quit_confirmed
            && self.documents.iter().any(|d| !d.discard_ok && d.has_unsaved()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.quit(ctx);
            }

        // Left waiting while the unsaved-changes prompt is up
        if self.pending.is_none() {
            for path in crate::gui::finder::take() {
                self.run(Command::OpenPath(path), ctx);
            }
        }

        let dropped: Vec<_> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        for path in dropped {
            self.run(Command::OpenPath(path), ctx);
        }

        let sidebar = self.settings.show_sidebar;
        let mut command = None;
        if sidebar {
            command = shell::sidebar(ui, &palette, &self.documents, self.active, &self.settings.recent_files, self.glass);
        }
        let shown = match self.active.and_then(|i| self.documents.get_mut(i)) {
            Some(document) => views::render_editor(document, ui, &mut self.settings, &palette),
            None => shell::welcome(ui, &palette, &self.logo, sidebar),
        };
        if let Some(command) = command.or(shown) {
            self.run(command, ctx);
        }

        if self.show_settings {
            self.settings_window.show(ctx, &mut self.show_settings, &mut self.settings, &palette);
        }
        if self.show_about {
            self.about_focused = shell::about(ctx, &mut self.show_about, &palette, &self.logo, theme::palette_theme(palette.dark));
        } else {
            self.about_focused = false;
        }
        self.new_csv_dialog(ctx);
        self.alerts(ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(table: Table) -> EditorState {
        EditorState::new(table, String::new(), false)
    }

    fn opened(dir: &tempfile::TempDir, text: &str) -> (std::path::PathBuf, EditorState) {
        let path = dir.path().join("a.csv");
        std::fs::write(&path, text).unwrap();
        let state = EditorState::open(&path).unwrap();
        (path, state)
    }

    fn status(state: &EditorState) -> String {
        state.status.lock().unwrap().clone().unwrap_or_default()
    }

    /// Wait for the background search and sort to finish
    fn refresh(s: &mut EditorState) {
        let ctx = egui::Context::default();
        s.refresh(&ctx);
        while s.job.is_some() {
            std::thread::yield_now();
            s.refresh(&ctx);
        }
    }

    fn names(s: &EditorState) -> Vec<String> {
        (0..s.shown_len()).map(|i| s.table.cell(s.shown_row(i), 0)).collect()
    }

    /// Draw the open file once, with these events arriving
    fn frame(ctx: &egui::Context, s: &mut EditorState, settings: &mut Settings, events: Vec<egui::Event>) {
        let palette = Palette::for_settings(settings, true);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 700.0))),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            views::render_editor(s, ui, settings, &palette);
        });
        output.textures_delta.clear();
    }

    fn press(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }
    }

    #[test]
    fn typing_tab_and_enter_fill_cells_one_after_another() {
        let ctx = egui::Context::default();
        let mut settings = Settings { use_edit_modal: false, ..Settings::default() };
        let mut s = state(Table::blank(3, 2));
        let none = egui::Modifiers::NONE;
        let typed = |t: &str| egui::Event::Text(t.to_string());
        let mut send = |s: &mut EditorState, event: egui::Event| {
            frame(&ctx, s, &mut settings, vec![event]);
            // Two quiet frames, as between a person's key presses
            frame(&ctx, s, &mut settings, Vec::new());
            frame(&ctx, s, &mut settings, Vec::new());
        };
        s.select(1, 0);

        send(&mut s, typed("a"));
        send(&mut s, typed("b"));
        send(&mut s, press(egui::Key::Tab, none));
        assert_eq!((s.row_fields(1), s.selected_cell), (vec!["ab".into(), "".into(), "".into()], Some((1, 1))));

        send(&mut s, typed("c"));
        send(&mut s, press(egui::Key::Enter, none));
        assert_eq!((s.table.cell(1, 1), s.selected_cell), ("c".into(), Some((2, 1))));

        // Arrows, erase, then the row shortcuts
        send(&mut s, press(egui::Key::ArrowUp, none));
        send(&mut s, press(egui::Key::Delete, none));
        assert_eq!(s.table.cell(1, 1), "");
        send(&mut s, press(egui::Key::Enter, egui::Modifiers::COMMAND));
        assert_eq!((s.row_count(), s.selected_cell), (4, Some((2, 1))));
        send(&mut s, press(egui::Key::Backspace, egui::Modifiers::COMMAND));
        assert_eq!(s.row_count(), 3);
    }

    #[test]
    fn opened_file_saves_edits_including_cleared_and_pending_cells() {
        let dir = tempfile::tempdir().unwrap();
        let (path, mut s) = opened(&dir, "a,b\n1,2\n");

        s.set_cell(1, 0, String::new()); // popup editor path
        s.editing_cell = Some((1, 1)); // still typing when Save is clicked
        s.input_buffer = "9".into();
        s.save_to(&path);

        assert!(status(&s).starts_with("Saved"), "{}", status(&s));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "a,b\n,9\n");
    }

    #[test]
    fn new_file_saves_popup_edits_and_reports_failure() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = state(Table::blank(2, 1));
        s.set_cell(1, 1, "popup".into());

        let path = dir.path().join("new.csv");
        s.save_to(&path);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "Column 1,Column 2\n,popup\n");

        s.save_to(&dir.path().join("missing/new.csv"));
        assert!(status(&s).starts_with("Save failed"), "{}", status(&s));
    }

    #[test]
    fn adding_a_column_after_undo_does_not_panic() {
        let mut s = state(Table::blank(5, 2));
        s.insert_column(5);
        s.selected_cell = Some((1, 5));
        s.step_history(false);
        s.insert_column(6);
        s.step_history(false);
        assert_eq!((s.num_columns, s.column_widths.len(), s.selected_cell), (5, 5, Some((1, 4))));
    }

    #[test]
    fn every_view_shows_edits_and_tracks_unsaved_changes() {
        let dir = tempfile::tempdir().unwrap();
        let (path, mut s) = opened(&dir, "x,y\n1,2\n");
        assert!(!s.has_unsaved());

        s.set_cell(1, 1, "7".into());
        assert!(s.has_unsaved());
        assert_eq!(s.table.text(1), "1,7\n");
        assert_eq!(s.graph_points(), vec![[1.0, 7.0]]);

        assert!(s.save()); // Cmd+S writes back to the opened file
        assert!(!s.has_unsaved());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "x,y\n1,7\n");
    }

    #[test]
    fn rows_are_edited_where_they_are_shown_when_sorted_and_filtered() {
        let dir = tempfile::tempdir().unwrap();
        let (_, mut s) = opened(&dir, "name,qty\nc,3\na,1\nb,2\nd,0\n");
        s.query.sort = Some((0, false));
        s.add_filter(1, crate::backend::query::Op::Greater, "0".into());
        refresh(&mut s);
        assert_eq!(names(&s), ["a", "b", "c"]);

        // A new row shows right below the selected one though it matches nothing
        s.select(s.shown_row(0), 0);
        s.add_row(false);
        assert_eq!(names(&s), ["a", "", "b", "c"]);

        s.delete_rows();
        assert_eq!(names(&s), ["a", "b", "c"]);
        assert_eq!(s.selected_cell.map(|(r, _)| s.table.cell(r, 0)), Some("b".into()));

        // Pasting a block follows the shown order and adds rows past the end
        s.select(s.shown_row(2), 0);
        s.paste("z\t9\ny\t8\n");
        assert_eq!(names(&s), ["a", "b", "z", "y"]);

        s.step_history(false);
        s.step_history(false);
        refresh(&mut s);
        assert_eq!(names(&s), ["a", "b", "c"]);
    }

    #[test]
    fn search_finds_cells_and_hidden_rows_cannot_stay_selected() {
        let mut s = state(Table::from_csv("n,v\nred,1\nblue,2\ndarkred,3\n").unwrap());
        s.select(2, 0);
        s.query.search = "RED".into();
        refresh(&mut s);
        assert_eq!((names(&s), s.selected_cell), (vec!["red".into(), "darkred".into()], None));

        s.find_next(false);
        assert_eq!(s.selected_cell, Some((1, 0)));
        s.find_next(false);
        assert_eq!(s.selected_cell, Some((3, 0)));
        s.find_next(true);
        assert_eq!(s.selected_cell, Some((1, 0)));
    }

    #[test]
    fn saved_kol_reopens_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        for cols in [1, 3] {
            let mut s = state(Table::blank(cols, 2));
            s.set_cell(2, 0, "  two\nlines, \"q\"\r ".into());
            let rows: Vec<_> = (0..s.row_count()).map(|r| s.row_fields(r)).collect();
            let path = dir.path().join(format!("{cols}.kol"));
            assert!(s.save_to(&path));

            let opened = EditorState::open(&path).unwrap();
            assert_eq!((0..opened.row_count()).map(|r| opened.row_fields(r)).collect::<Vec<_>>(), rows);
        }
    }
}
