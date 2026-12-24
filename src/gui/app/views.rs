//! Everything drawn while a document is open.

use eframe::egui::{self, Align, Align2, Color32, FontId, Layout, RichText, Sense, Stroke};
use egui_extras::{Column, TableBuilder};
use egui_plot::{PlotPoint, PlotPoints};

use super::menu::Command;
use super::{EditorState, ROW_AXIS, ViewMode, VimMode};
use crate::backend::analysis::ColumnAnalyzer;
use crate::backend::query::{self, Filter, Op};
use crate::backend::settings::{KeybindingMode, Settings};
use crate::gui::theme::Palette;
use crate::gui::widgets::{self, Icon, HEADER_PADDING, TRAFFIC_LIGHTS_WIDTH, icon_button, primary_button, segmented, segmented_size};

fn bar(palette: &Palette, x: i8, y: i8) -> egui::Frame {
    egui::Frame::new().fill(palette.chrome).inner_margin(egui::Margin::symmetric(x, y))
}

pub fn render_editor(
    state: &mut EditorState,
    ui: &mut egui::Ui,
    settings: &mut Settings,
    palette: &Palette,
) -> Option<Command> {
    let ctx = ui.ctx().clone();
    handle_shortcuts(state, &ctx, settings);
    state.refresh(&ctx);

    let request = header(state, ui, settings, palette);
    toolbar(state, ui, palette);
    if state.show_filters {
        filter_bar(state, ui, palette);
    }
    status_bar(state, ui, settings, palette);
    if settings.show_profile_hud {
        profile_panel(state, ui, palette);
    }

    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(palette.bg))
        .show(ui, |ui| {
            handle_keys(state, ui, settings);
            ui.push_id(state.id, |ui| match state.view_mode {
                ViewMode::Table => table_view(state, ui, settings, palette),
                ViewMode::Text => text_view(state, ui, settings, palette),
                ViewMode::Graph => graph_view(state, ui, palette),
            });
        });
    if state.view_mode != ViewMode::Graph {
        state.plot = None; // recompute next time, the data may change
    }

    edit_window(state, &ctx);
    json_window(state, &ctx);
    request
}

fn handle_shortcuts(state: &mut EditorState, ctx: &egui::Context, settings: &mut Settings) {
    if ctx.input(|i| settings.keymap.save.matches(i)) {
        state.save();
    }
    if ctx.input(|i| settings.keymap.toggle_hud.matches(i)) {
        settings.show_profile_hud = !settings.show_profile_hud;
    }
    // While a text field is in use, undo and redo belong to it
    if state.editing_cell.is_none() && state.edit_modal.is_none() && !ctx.egui_wants_keyboard_input() {
        if ctx.input(|i| settings.keymap.undo.matches(i)) {
            state.step_history(false);
        }
        if ctx.input(|i| settings.keymap.redo.matches(i)) {
            state.step_history(true);
        }
    }
}

/// The title bar of the open file: its name and what can be done with it.
fn header(
    state: &mut EditorState,
    ui: &mut egui::Ui,
    settings: &mut Settings,
    palette: &Palette,
) -> Option<Command> {
    let mut command = None;
    // With the sidebar hidden the window's own buttons overlay the left end
    let fullscreen = ui.input(|i| i.viewport().fullscreen.unwrap_or(false));
    let lights = !settings.show_sidebar && !fullscreen;
    let margin = egui::Margin {
        left: if lights { TRAFFIC_LIGHTS_WIDTH as i8 } else { 14 },
        right: 10,
        // Equal above and below: the row is centered on the window's buttons
        top: HEADER_PADDING as i8,
        bottom: HEADER_PADDING as i8,
    };
    let frame = egui::Frame::new().fill(palette.bg).inner_margin(margin);
    egui::Panel::top("header").frame(frame).show(ui, |ui| {
        let strip = ui.max_rect().expand2(egui::vec2(TRAFFIC_LIGHTS_WIDTH, 6.0));
        widgets::drag_window(ui, strip.intersect(ui.clip_rect()));
        const VIEWS: [(ViewMode, &str); 3] =
            [(ViewMode::Table, "Table"), (ViewMode::Text, "Text"), (ViewMode::Graph, "Graph")];
        let full = ui.max_rect();
        ui.horizontal(|ui| {
            let switcher = segmented_size(ui, VIEWS.iter().map(|(_, label)| *label));
            widgets::toolbar_style(ui);
            ui.spacing_mut().item_spacing.x = 4.0;
            if !settings.show_sidebar && icon_button(ui, Icon::Sidebar, "Show sidebar (⌃⌘S)").clicked() {
                command = Some(Command::ToggleSidebar);
            }
            let title = super::file_name(&state.filename);
            // The name gives way to the switcher in the middle
            let room = (full.center().x - switcher.x / 2.0 - ui.cursor().left() - 40.0).max(60.0);
            ui.scope(|ui| {
                ui.set_max_width(room);
                ui.add(egui::Label::new(RichText::new(title).strong()).selectable(false).truncate())
                    .on_hover_text(&state.filename);
            });
            let more = icon_button(ui, Icon::More, "File actions");
            egui::Popup::menu(&more).show(|ui| {
                widgets::menu_style(ui, 200.0);
                for (label, action) in [
                    ("Save", Command::Save),
                    ("Save As…", Command::SaveAs),
                    ("Export as JSON…", Command::Export),
                    ("Close", Command::Close),
                ] {
                    if ui.button(label).clicked() {
                        command = Some(action);
                        ui.close();
                    }
                }
            });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.toggle_value(&mut settings.show_profile_hud, "Profile")
                    .on_hover_text("Column statistics (⌘B)");
                ui.menu_button("View", |ui| {
                    widgets::menu_style(ui, 230.0);
                    widgets::menu_check(ui, &mut state.header_row, "First row is the header");
                    widgets::menu_check(ui, &mut state.word_wrap, "Wrap long cells");
                });
                if state.has_unsaved() && primary_button(ui, "Save").on_hover_text("⌘S").clicked() {
                    command = Some(Command::Save);
                }
                // Centered, unless the buttons on the right leave no room there
                let x = full.center().x.min(ui.cursor().right() - 8.0 - switcher.x / 2.0);
                let rect = egui::Rect::from_center_size(egui::pos2(x, ui.max_rect().center().y), switcher);
                segmented(&mut ui.new_child(egui::UiBuilder::new().max_rect(rect)), &mut state.view_mode, &VIEWS);
            });
        });
    });
    command
}

fn toolbar(state: &mut EditorState, ui: &mut egui::Ui, palette: &Palette) {
    egui::Panel::top("toolbar").frame(bar(palette, 12, 5)).show(ui, |ui| {
        ui.horizontal(|ui| {
            let table = state.view_mode == ViewMode::Table;
            let selected = state.selected_cell.map(|(_, c)| c);
            let targets = state.target_rows().len();
            if ui.add_enabled(table, egui::Button::new("Add row")).on_hover_text("⌘Return").clicked() {
                state.add_row(false);
            }
            let delete = match targets {
                0 | 1 => "Delete row".to_string(),
                n => format!("Delete {n} rows"),
            };
            if ui.add_enabled(table && targets > 0, egui::Button::new(delete)).on_hover_text("⌘Delete").clicked() {
                state.delete_rows();
            }
            ui.separator();
            if ui.add_enabled(table, egui::Button::new("Add column")).clicked() {
                state.insert_column(selected.map_or(state.num_columns, |c| c + 1));
            }
            let removable = table && selected.is_some() && state.num_columns > 1;
            if ui.add_enabled(removable, egui::Button::new("Delete column")).clicked()
                && let Some(col) = selected {
                    state.delete_column(col);
                }
            ui.separator();
            if ui.add_enabled(state.table.can_undo(), egui::Button::new("Undo")).on_hover_text("⌘Z").clicked() {
                state.step_history(false);
            }
            if ui.add_enabled(state.table.can_redo(), egui::Button::new("Redo")).on_hover_text("⇧⌘Z").clicked() {
                state.step_history(true);
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                search_field(state, ui);
                let active = state.query.filters.iter().filter(|f| f.is_ready()).count();
                let label = if active == 0 { "Filter".to_string() } else { format!("Filter ({active})") };
                if ui.toggle_value(&mut state.show_filters, label).clicked()
                    && state.show_filters
                    && state.query.filters.is_empty()
                {
                    state.add_filter(selected.unwrap_or(0), Op::Contains, String::new());
                }
            });
        });
    });
}

fn search_field(state: &mut EditorState, ui: &mut egui::Ui) {
    let field = egui::TextEdit::singleline(&mut state.query.search)
        .id_salt(("search", state.id))
        .hint_text("Search (⌘F)")
        .desired_width(200.0f32.min(ui.available_width() - 60.0));
    let response = ui.add(field);
    if std::mem::take(&mut state.focus_search) {
        response.request_focus();
    }
    let (enter, escape, shift) = ui.input(|i| {
        (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape), i.modifiers.shift)
    });
    if response.lost_focus() && enter {
        state.find_next(shift);
        // Stay in the field so Enter keeps stepping through the matches
        response.request_focus();
    } else if response.lost_focus() && escape {
        state.query.search.clear();
    }
}

fn filter_bar(state: &mut EditorState, ui: &mut egui::Ui, palette: &Palette) {
    let names = state.column_names();
    egui::Panel::top("filter_bar").frame(bar(palette, 12, 5)).show(ui, |ui| {
        let mut remove = None;
        for (i, filter) in state.query.filters.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.label(RichText::new(if i == 0 { "Where" } else { "and" }).color(palette.muted));
                egui::ComboBox::from_id_salt(("filter_column", i))
                    .width(150.0)
                    .selected_text(names.get(filter.col).map_or("", String::as_str))
                    .show_ui(ui, |ui| {
                        for (col, name) in names.iter().enumerate() {
                            ui.selectable_value(&mut filter.col, col, name);
                        }
                    });
                egui::ComboBox::from_id_salt(("filter_op", i))
                    .width(130.0)
                    .selected_text(filter.op.label())
                    .show_ui(ui, |ui| {
                        for op in Op::ALL {
                            ui.selectable_value(&mut filter.op, op, op.label());
                        }
                    });
                if filter.op.needs_value() {
                    ui.add(egui::TextEdit::singleline(&mut filter.value).hint_text("Value").desired_width(180.0));
                }
                if ui.button("×").on_hover_text("Remove this condition").clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            state.query.filters.remove(i);
        }
        ui.horizontal(|ui| {
            if ui.button("Add condition").clicked() {
                let col = state.selected_cell.map_or(0, |(_, c)| c);
                state.query.filters.push(Filter { col, op: Op::Contains, value: String::new() });
            }
            if ui.button("Clear all").clicked() {
                state.query.filters.clear();
                state.show_filters = false;
            }
        });
    });
}

fn status_bar(state: &mut EditorState, ui: &mut egui::Ui, settings: &Settings, palette: &Palette) {
    let frame = egui::Frame::new().fill(palette.bg).inner_margin(egui::Margin::symmetric(14, 3));
    egui::Panel::bottom("status_bar").frame(frame).show(ui, |ui| {
        ui.horizontal(|ui| {
            let muted = |text: String| RichText::new(text).color(palette.muted).small();
            if settings.keybinding_mode == KeybindingMode::Vim {
                let mode = match state.vim_mode {
                    VimMode::Normal => "NORMAL",
                    VimMode::Insert => "INSERT",
                };
                ui.label(RichText::new(mode).color(palette.accent).monospace().small());
            }
            if state.has_unsaved() {
                ui.label(RichText::new("● Unsaved").color(palette.accent).small());
            }
            let total = state.row_count() - state.header_offset();
            let rows = match state.view {
                Some(ref view) if view.len() != total => format!("{} of {total} rows", view.len()),
                _ => format!("{total} rows"),
            };
            ui.label(muted(format!("{rows}, {} columns", state.num_columns)));
            if state.job.is_some() {
                ui.label(muted("Searching…".to_string()));
            }
            if state.marked.len() > 1 {
                ui.label(muted(format!("{} rows selected", state.marked.len())));
            }
            if state.query.is_active() && ui.small_button("Show all").clicked() {
                state.clear_query();
            }
            if let Some((r, c)) = state.selected_cell {
                ui.label(muted(format!("{}, row {}", state.column_name(c), r + 1 - state.header_offset().min(r + 1))));
            }
            if let Some(message) = state.status.lock().unwrap().as_deref() {
                let color = if message.contains("failed") { ui.visuals().error_fg_color } else { palette.muted };
                ui.add(egui::Label::new(RichText::new(message).color(color).small()).truncate())
                    .on_hover_text(message);
            }
        });
    });
}

fn profile_panel(state: &mut EditorState, ui: &mut egui::Ui, palette: &Palette) {
    egui::Panel::right("profile_panel")
        .frame(bar(palette, 14, 12))
        .default_size(260.0)
        .min_size(200.0)
        .show(ui, |ui| {
            let Some(ref profile) = state.column_profile else {
                ui.label(RichText::new("Select a cell to profile its column.").color(palette.muted));
                return;
            };
            ui.heading(&profile.header);
            let kind = profile.data_type.as_ref().map_or("Unknown", |t| t.name());
            let scope = if state.shown_len() > 1000 { ", first 1000 rows" } else { "" };
            ui.label(RichText::new(format!("{kind}{scope}")).color(palette.muted));
            ui.add_space(8.0);

            let stats = |ui: &mut egui::Ui, id: &str, rows: Vec<(&str, String)>| {
                egui::Grid::new(id).num_columns(2).spacing([16.0, 4.0]).show(ui, |ui| {
                    for (name, value) in rows {
                        ui.label(RichText::new(name).color(palette.muted));
                        ui.label(RichText::new(value).monospace());
                        ui.end_row();
                    }
                });
            };
            stats(ui, "health", vec![
                ("Rows", profile.total_count.to_string()),
                ("Empty", format!("{} ({:.1}%)", profile.null_count, profile.null_percentage())),
                ("Unique", profile.unique_count.to_string()),
            ]);
            let numbers: Vec<_> = [
                ("Min", profile.min),
                ("Max", profile.max),
                ("Mean", profile.mean),
                ("Std dev", profile.std_dev),
                ("Sum", profile.sum),
            ]
            .into_iter()
            .filter_map(|(name, v)| v.map(|v| (name, format!("{v:.4}"))))
            .collect();
            if !numbers.is_empty() {
                ui.separator();
                stats(ui, "numbers", numbers);
            }
            if !profile.top_values.is_empty() {
                ui.separator();
                ui.label(RichText::new("Most frequent").color(palette.muted));
                for (value, count) in &profile.top_values {
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(RichText::new(count.to_string()).monospace().color(palette.muted));
                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                ui.add(egui::Label::new(value).truncate());
                            });
                        });
                    });
                }
            }
        });
}

fn start_editing(state: &mut EditorState, settings: &Settings, row: usize, col: usize) {
    let text = state.row_fields(row).into_iter().nth(col).unwrap_or_default();
    if settings.use_edit_modal {
        let text = match serde_json::from_str::<serde_json::Value>(&text) {
            Ok(value) if settings.auto_beautify_json && (value.is_object() || value.is_array()) => {
                serde_json::to_string_pretty(&value).unwrap_or(text)
            }
            _ => text,
        };
        state.edit_modal = Some((row, col, text));
    } else {
        state.editing_cell = Some((row, col));
        state.input_buffer = text;
    }
}

/// Keys that act on the table while no text field has the keyboard.
fn handle_keys(state: &mut EditorState, ui: &mut egui::Ui, settings: &Settings) {
    let vim_on = settings.keybinding_mode == KeybindingMode::Vim;
    if vim_on && state.vim_mode == VimMode::Insert && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        state.vim_mode = VimMode::Normal;
    }

    let (rows, cols) = (state.shown_len(), state.num_columns);
    let busy = state.editing_cell.is_some() || state.edit_modal.is_some() || ui.ctx().egui_wants_keyboard_input();
    if busy || state.view_mode != ViewMode::Table || cols == 0 {
        return;
    }
    let command = egui::Modifiers::COMMAND;
    let shift_command = command | egui::Modifiers::SHIFT;
    let take = |ui: &mut egui::Ui, modifiers, key| ui.input_mut(|i| i.consume_key(modifiers, key));

    // Shift first, or the plain shortcut would take it
    if take(ui, shift_command, egui::Key::Enter) {
        return state.add_row(true);
    }
    if take(ui, command, egui::Key::Enter) {
        return state.add_row(false);
    }
    if take(ui, command, egui::Key::D) {
        return state.duplicate_rows();
    }
    if take(ui, command, egui::Key::Backspace) {
        return state.delete_rows();
    }

    let (copy, cut, paste) = ui.input(|i| {
        let has = |wanted: fn(&egui::Event) -> bool| i.events.iter().any(wanted);
        let paste = i.events.iter().find_map(|e| match e {
            egui::Event::Paste(text) => Some(text.clone()),
            _ => None,
        });
        (has(|e| matches!(e, egui::Event::Copy)), has(|e| matches!(e, egui::Event::Cut)), paste)
    });
    if (copy || cut)
        && let Some(text) = state.copied()
    {
        ui.ctx().copy_text(text);
    }
    if let Some(text) = paste {
        return state.paste(&text);
    }

    let erase = take(ui, egui::Modifiers::NONE, egui::Key::Delete)
        || take(ui, egui::Modifiers::NONE, egui::Key::Backspace);
    if erase && !state.marked.is_empty() {
        return state.delete_rows();
    }
    if (erase || cut)
        && let Some((r, c)) = state.selected_cell
    {
        return state.set_cell(r, c, String::new());
    }
    if rows == 0 {
        return;
    }

    let vim = vim_on && state.vim_mode == VimMode::Normal;
    let keymap = &settings.keymap;
    let vim_key = |i: &egui::InputState, key| vim && i.key_pressed(key);
    let down = ui.input(|i| keymap.move_down.matches(i) || vim_key(i, egui::Key::J));
    let up = ui.input(|i| keymap.move_up.matches(i) || vim_key(i, egui::Key::K));
    let right = ui.input(|i| keymap.move_right.matches(i) || vim_key(i, egui::Key::L));
    let left = ui.input(|i| keymap.move_left.matches(i) || vim_key(i, egui::Key::H));

    let current = state.selected_cell.and_then(|(r, c)| Some((state.shown_index(r)?, c)));
    let Some((index, c)) = current else {
        if down || up || left || right {
            state.select(state.shown_row(0), 0);
        }
        return;
    };
    let r = state.shown_row(index);

    let last = rows - 1;
    let (top, bottom) = ui.input(|i| {
        let g = vim_key(i, egui::Key::G);
        (g && !i.modifiers.shift, g && i.modifiers.shift)
    });
    let line_start = ui.input(|i| vim_key(i, egui::Key::Num0) || vim_key(i, egui::Key::Home));
    let line_end = ui.input(|i| vim_key(i, egui::Key::Num4) && i.modifiers.shift);

    let target = if down {
        Some(((index + 1).min(last), c))
    } else if up {
        Some((index.saturating_sub(1), c))
    } else if right {
        Some((index, (c + 1).min(cols - 1)))
    } else if left {
        Some((index, c.saturating_sub(1)))
    } else if top {
        Some((0, c))
    } else if bottom {
        Some((last, c))
    } else if line_start {
        Some((index, 0))
    } else if line_end {
        Some((index, cols - 1))
    } else {
        None
    };
    if let Some((index, col)) = target {
        state.select(state.shown_row(index), col);
        return;
    }

    if ui.input(|i| vim_key(i, egui::Key::I)) {
        // Keep the 'i' itself out of the editor
        ui.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Text(t) if t == "i")));
        state.vim_mode = VimMode::Insert;
        state.editing_cell = Some((r, c));
        state.input_buffer = state.table.cell(r, c);
    } else if take(ui, egui::Modifiers::NONE, egui::Key::Enter) || take(ui, egui::Modifiers::NONE, egui::Key::F2) {
        // Consumed so the new editor does not see it and close at once
        if vim && !settings.use_edit_modal {
            state.vim_mode = VimMode::Insert;
        }
        start_editing(state, settings, r, c);
    } else if !vim_on && !settings.use_edit_modal {
        // Typing over a selected cell replaces it
        let typed = ui.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Text(text) => Some(text.clone()),
                _ => None,
            })
        });
        if let Some(text) = typed {
            ui.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Text(_))));
            state.editing_cell = Some((r, c));
            state.input_buffer = text;
        }
    }
}

/// Draw text inside `rect`, never spilling into the neighbouring cell.
fn paint_cell(ui: &egui::Ui, rect: egui::Rect, text: &str, color: Color32, size: f32, wrap: bool) {
    let inner = rect.shrink2(egui::vec2(6.0, 2.0));
    let numeric = !text.is_empty() && text.trim().parse::<f64>().is_ok();
    let mut job = egui::text::LayoutJob::simple(
        if wrap { text.to_string() } else { text.replace(['\n', '\r'], " ") },
        FontId::proportional(size),
        color,
        inner.width().max(0.0),
    );
    job.wrap.max_rows = if wrap { (inner.height() / (size * 1.25)).floor().max(1.0) as usize } else { 1 };
    job.wrap.break_anywhere = !wrap;
    // Numbers line up on the right so magnitudes can be compared
    if numeric {
        job.halign = Align::RIGHT;
    }
    let galley = ui.painter().layout_job(job);
    let x = if numeric { inner.right() } else { inner.left() };
    let y = inner.center().y - galley.size().y / 2.0;
    ui.painter().with_clip_rect(rect.intersect(ui.clip_rect())).galley(egui::pos2(x, y), galley, color);
}

/// Something picked in the table, done once it has been drawn
enum Action {
    Edit(usize, usize),
    Sort(usize, Option<bool>),
    Filter(usize, Op, String),
    Rename(usize),
    InsertColumn(usize),
    DeleteColumn(usize),
    AddRow { above: bool },
    Duplicate,
    DeleteRows,
    Copy,
    Clear(usize, usize),
    Json(usize),
}

fn table_view(state: &mut EditorState, ui: &mut egui::Ui, settings: &Settings, palette: &Palette) {
    let offset = state.header_offset();
    let rows = state.shown_len();
    let row_height = if state.word_wrap { settings.row_height * 2.5 } else { settings.row_height };
    let names = state.column_names();
    let digits = state.row_count().max(1).to_string().len();
    let number_width = (digits as f32 * settings.font_size * 0.65 + 20.0).max(48.0);
    let scroll_to = state.scroll_to.take();
    let mut action = None;

    egui::ScrollArea::horizontal().auto_shrink(false).show(ui, |ui| {
        ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
        let mut table = TableBuilder::new(ui)
            .striped(true)
            .resizable(true)
            .auto_shrink(false)
            .cell_layout(Layout::left_to_right(Align::Center))
            .column(Column::exact(number_width));
        for width in &state.column_widths {
            table = table.column(Column::initial(width.max(96.0)).at_least(48.0).clip(true));
        }
        if let Some(index) = scroll_to {
            table = table.scroll_to_row(index, None);
        }

        table
            .header(32.0, |mut header| {
                header.col(|_| {});
                for (col, name) in names.iter().enumerate() {
                    header.col(|ui| column_header(state, ui, settings, palette, col, name, &mut action));
                }
            })
            .body(|body| {
                body.rows(row_height, rows, |mut row| {
                    let row_index = state.shown_row(row.index());
                    let mut fields = state.row_fields(row_index);
                    fields.resize(fields.len().max(state.num_columns), String::new());
                    row.set_selected(state.marked.contains(&row_index));

                    row.col(|ui| row_number(state, ui, settings, palette, row_index, offset, &mut action));
                    for col in 0..state.num_columns {
                        row.col(|ui| cell(state, ui, settings, palette, row_index, col, &fields, &mut action));
                    }
                });
            });
    });

    if let Some(action) = action {
        perform(state, ui.ctx(), settings, &names, action);
    }
}

fn perform(state: &mut EditorState, ctx: &egui::Context, settings: &Settings, names: &[String], action: Action) {
    match action {
        Action::Edit(row, col) => start_editing(state, settings, row, col),
        Action::Sort(col, order) => state.query.sort = order.map(|descending| (col, descending)),
        Action::Filter(col, op, value) => state.add_filter(col, op, value),
        Action::Rename(col) => state.edit_modal = Some((0, col, state.table.cell(0, col))),
        Action::InsertColumn(at) => state.insert_column(at),
        Action::DeleteColumn(col) => state.delete_column(col),
        Action::AddRow { above } => state.add_row(above),
        Action::Duplicate => state.duplicate_rows(),
        Action::DeleteRows => state.delete_rows(),
        Action::Copy => {
            if let Some(text) = state.copied() {
                ctx.copy_text(text);
            }
        }
        Action::Clear(row, col) => state.set_cell(row, col, String::new()),
        Action::Json(row) => {
            let map: serde_json::Map<String, serde_json::Value> = state
                .row_fields(row)
                .into_iter()
                .enumerate()
                .map(|(i, value)| {
                    let mut key = names.get(i).cloned().unwrap_or_else(|| format!("Column {}", i + 1));
                    if names[..i.min(names.len())].contains(&key) {
                        key = format!("{key} ({})", i + 1); // keep duplicate headers
                    }
                    (key, serde_json::Value::String(value))
                })
                .collect();
            state.json_modal = Some((row, serde_json::to_string_pretty(&map).unwrap_or_default()));
        }
    }
}

/// A button in a context menu that picks an action
fn choose(ui: &mut egui::Ui, label: &str, action: Action, out: &mut Option<Action>) {
    if ui.button(label).clicked() {
        *out = Some(action);
        ui.close();
    }
}

fn column_header(
    state: &mut EditorState,
    ui: &mut egui::Ui,
    settings: &Settings,
    palette: &Palette,
    col: usize,
    name: &str,
    action: &mut Option<Action>,
) {
    let rect = ui.max_rect();
    let response = ui.allocate_rect(rect, Sense::click()).on_hover_text("Click to sort");
    let sorted = state.query.sort.filter(|&(c, _)| c == col).map(|(_, descending)| descending);
    let marked = state.selected_cell.is_some_and(|(_, c)| c == col)
        || sorted.is_some()
        || state.query.filters.iter().any(|f| f.col == col && f.is_ready());
    let color = if marked { palette.accent } else { palette.text };
    let label = match sorted {
        Some(false) => format!("{name}  ↑"),
        Some(true) => format!("{name}  ↓"),
        None => name.to_string(),
    };
    paint_cell(ui, rect, &label, color, settings.font_size, false);

    if response.clicked() {
        // Ascending, descending, then the file's own order again
        let next = match sorted {
            None => Some(false),
            Some(false) => Some(true),
            Some(true) => None,
        };
        *action = Some(Action::Sort(col, next));
    }
    response.context_menu(|ui| {
        widgets::menu_style(ui, 210.0);
        choose(ui, "Sort ascending", Action::Sort(col, Some(false)), action);
        choose(ui, "Sort descending", Action::Sort(col, Some(true)), action);
        if sorted.is_some() {
            choose(ui, "Remove sort", Action::Sort(col, None), action);
        }
        choose(ui, "Filter this column", Action::Filter(col, Op::Contains, String::new()), action);
        ui.separator();
        if state.header_offset() == 1 {
            choose(ui, "Rename column", Action::Rename(col), action);
        }
        choose(ui, "Insert column left", Action::InsertColumn(col), action);
        choose(ui, "Insert column right", Action::InsertColumn(col + 1), action);
        if state.num_columns > 1 {
            choose(ui, "Delete column", Action::DeleteColumn(col), action);
        }
    });
}

/// The actions on whole rows, for both context menus
fn row_menu(ui: &mut egui::Ui, row: usize, count: usize, action: &mut Option<Action>) {
    choose(ui, "Insert row above", Action::AddRow { above: true }, action);
    choose(ui, "Insert row below", Action::AddRow { above: false }, action);
    let plural = if count > 1 { "rows" } else { "row" };
    choose(ui, &format!("Duplicate {plural}"), Action::Duplicate, action);
    choose(ui, &format!("Delete {plural}"), Action::DeleteRows, action);
    if count == 1 {
        choose(ui, "View row as JSON", Action::Json(row), action);
    }
}

/// A row's number. Clicking picks the whole row; Shift and ⌘ pick several.
fn row_number(
    state: &mut EditorState,
    ui: &mut egui::Ui,
    settings: &Settings,
    palette: &Palette,
    row: usize,
    offset: usize,
    action: &mut Option<Action>,
) {
    let rect = ui.max_rect();
    let response = ui.allocate_rect(rect, Sense::click());
    let color = if state.marked.contains(&row) { palette.accent } else { palette.muted };
    ui.painter().text(
        rect.right_center() - egui::vec2(10.0, 0.0),
        Align2::RIGHT_CENTER,
        (row + 1 - offset).to_string(),
        FontId::monospace(settings.font_size - 2.0),
        color,
    );

    let col = state.selected_cell.map_or(0, |(_, c)| c);
    if response.clicked() {
        state.commit_pending_edit();
        let modifiers = ui.input(|i| i.modifiers);
        if modifiers.shift && !state.marked.is_empty() {
            // Everything shown between here and where the range began
            if let (Some(a), Some(b)) = (state.shown_index(state.anchor), state.shown_index(row)) {
                state.marked = (a.min(b)..=a.max(b)).map(|i| state.shown_row(i)).collect();
            }
        } else if modifiers.command {
            if !state.marked.remove(&row) {
                state.marked.insert(row);
                state.anchor = row;
            }
        } else {
            state.marked = [row].into();
            state.anchor = row;
        }
        state.selected_cell = Some((row, col));
    }
    if response.secondary_clicked() && !state.marked.contains(&row) {
        state.marked = [row].into();
        state.anchor = row;
        state.selected_cell = Some((row, col));
    }
    response.context_menu(|ui| {
        widgets::menu_style(ui, 200.0);
        choose(ui, "Copy", Action::Copy, action);
        row_menu(ui, row, state.marked.len().max(1), action);
    });
}

#[allow(clippy::too_many_arguments)]
fn cell(
    state: &mut EditorState,
    ui: &mut egui::Ui,
    settings: &Settings,
    palette: &Palette,
    row: usize,
    col: usize,
    fields: &[String],
    action: &mut Option<Action>,
) {
    if state.editing_cell == Some((row, col)) {
        let field = egui::TextEdit::singleline(&mut state.input_buffer)
            .id_salt(("cell", row, col))
            // Tab is ours: it commits and moves to the next cell
            .lock_focus(true)
            .desired_width(f32::INFINITY);
        let response = ui.add(field);
        let (escape, enter, tab, shift) = ui.input(|i| {
            (
                i.key_pressed(egui::Key::Escape),
                i.key_pressed(egui::Key::Enter),
                i.key_pressed(egui::Key::Tab),
                i.modifiers.shift,
            )
        });
        if escape {
            state.editing_cell = None;
        } else if response.lost_focus() || enter || tab {
            response.surrender_focus();
            state.commit_pending_edit();
            // Enter moves down and Tab sideways, ready for the next value
            if enter {
                if let Some(index) = state.shown_index(row) {
                    state.select(state.shown_row((index + 1).min(state.shown_len() - 1)), col);
                }
            } else if tab {
                let next = if shift { col.saturating_sub(1) } else { (col + 1).min(state.num_columns - 1) };
                state.select(row, next);
            }
        } else if !response.has_focus() {
            // Only when needed: asking again would drop the hold on Tab
            response.request_focus();
        }
        return;
    }

    let text = &fields[col];
    let rect = ui.max_rect();
    let response = ui.allocate_rect(rect, Sense::click());
    if !state.query.search.is_empty() && query::contains(text, &state.query.search) {
        ui.painter().rect_filled(rect.shrink(1.0), 3.0, palette.accent.gamma_multiply(0.25));
    }
    paint_cell(ui, rect, text, palette.text, settings.font_size, state.word_wrap);
    if state.selected_cell == Some((row, col)) {
        ui.painter().rect_stroke(rect, 2.0, Stroke::new(2.0_f32, palette.accent), egui::StrokeKind::Inside);
    }

    if response.clicked() || response.secondary_clicked() {
        // A right click inside the marked rows keeps them for the menu
        if response.clicked() || !state.marked.contains(&row) {
            state.marked.clear();
        }
        state.selected_cell = Some((row, col));
    }
    if response.clicked() && settings.show_profile_hud {
        let name = state.column_name(col);
        // Large files are sampled: the first 1000 rows on show
        let values: Vec<String> = (0..state.shown_len().min(1000))
            .map(|i| state.table.cell(state.shown_row(i), col))
            .collect();
        state.column_profile = Some(ColumnAnalyzer::analyze_column(&name, col, &values));
    }
    if response.double_clicked() {
        *action = Some(Action::Edit(row, col));
    }
    response.context_menu(|ui| {
        widgets::menu_style(ui, 210.0);
        choose(ui, "Edit cell", Action::Edit(row, col), action);
        choose(ui, "Copy", Action::Copy, action);
        choose(ui, "Clear cell", Action::Clear(row, col), action);
        choose(ui, "Show only this value", Action::Filter(col, Op::Equals, text.clone()), action);
        ui.separator();
        row_menu(ui, row, state.marked.len().max(1), action);
    });
}

fn text_view(state: &EditorState, ui: &mut egui::Ui, settings: &Settings, palette: &Palette) {
    let digits = state.row_count().to_string().len();
    // The header row stays at the top, then the rows on show
    let offset = state.header_offset();
    let count = state.shown_len() + offset;
    egui::ScrollArea::both().auto_shrink(false).show_rows(ui, settings.row_height, count, |ui, range| {
        for index in range {
            let row = if index < offset { index } else { state.shown_row(index - offset) };
            let line = state.table.text(row);
            ui.horizontal(|ui| {
                ui.set_height(settings.row_height);
                ui.add_space(12.0);
                ui.label(RichText::new(format!("{:>digits$}", row + 1)).color(palette.muted).monospace());
                ui.add_space(8.0);
                ui.add(egui::Label::new(RichText::new(line.trim_end().replace(['\n', '\r'], "⏎")).monospace()).extend());
            });
        }
    });
}

fn graph_view(state: &mut EditorState, ui: &mut egui::Ui, palette: &Palette) {
    let names = state.column_names();
    let name = |c: usize| {
        if c == ROW_AXIS { "Row number".to_string() } else { names.get(c).cloned().unwrap_or_default() }
    };

    egui::Frame::new().inner_margin(12.0).show(ui, |ui| {
        ui.horizontal(|ui| {
            for (label, id, selected) in [("X", "x_axis", &mut state.graph_x_col), ("Y", "y_axis", &mut state.graph_y_col)] {
                ui.label(RichText::new(label).color(palette.muted));
                egui::ComboBox::from_id_salt(id).selected_text(name(*selected)).show_ui(ui, |ui| {
                    if id == "x_axis" {
                        ui.selectable_value(selected, ROW_AXIS, "Row number");
                    }
                    for (i, column) in names.iter().enumerate() {
                        ui.selectable_value(selected, i, column);
                    }
                });
            }
        });

        let columns = (state.graph_x_col, state.graph_y_col);
        if state.plot.as_ref().is_none_or(|(cached, _)| *cached != columns) {
            let points = state.graph_points().into_iter().map(PlotPoint::from).collect();
            state.plot = Some((columns, points));
        }
        let Some((_, points)) = &state.plot else { return };
        if points.is_empty() {
            ui.add_space(24.0);
            ui.label(RichText::new("No numeric pairs in these two columns. Pick other columns.").color(palette.muted));
            return;
        }
        egui_plot::Plot::new("csv_plot")
            .x_axis_label(name(columns.0))
            .y_axis_label(name(columns.1))
            .show(ui, |plot| {
                plot.points(
                    egui_plot::Points::new(name(columns.1), PlotPoints::Borrowed(points))
                        .color(palette.accent)
                        .radius(4.0_f32),
                );
            });
    });
}

fn edit_window(state: &mut EditorState, ctx: &egui::Context) {
    let Some((row, col, mut text)) = state.edit_modal.clone() else { return };
    let mut open = true;
    let mut done = false;
    let title = if row < state.header_offset() {
        "Rename column".to_string()
    } else {
        format!("Edit {}, row {}", state.column_name(col), row + 1 - state.header_offset())
    };
    egui::Window::new(title)
        .id(egui::Id::unique("edit_cell"))
        .open(&mut open)
        .collapsible(false)
        .default_width(440.0)
        .anchor(Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| {
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                ui.add(egui::TextEdit::multiline(&mut text).desired_width(f32::INFINITY).desired_rows(10));
            });
            ui.horizontal(|ui| {
                if ui.button("Cancel").clicked() {
                    done = true;
                }
                if primary_button(ui, "Save").clicked() {
                    state.set_cell(row, col, text.clone());
                    done = true;
                }
                if ui.button("Format JSON").clicked()
                    && let Ok(value) = serde_json::from_str::<serde_json::Value>(&text)
                        && let Ok(pretty) = serde_json::to_string_pretty(&value) {
                            text = pretty;
                        }
            });
        });
    state.edit_modal = (open && !done).then_some((row, col, text));
}

fn json_window(state: &mut EditorState, ctx: &egui::Context) {
    let Some((row, json)) = &state.json_modal else { return };
    let mut open = true;
    egui::Window::new(format!("Row {} as JSON", row + 1 - state.header_offset().min(row + 1)))
        .open(&mut open)
        .collapsible(false)
        .default_width(440.0)
        .show(ctx, |ui| {
            egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                ui.add(egui::TextEdit::multiline(&mut json.as_str()).code_editor().desired_width(f32::INFINITY));
            });
        });
    if !open {
        state.json_modal = None;
    }
}
