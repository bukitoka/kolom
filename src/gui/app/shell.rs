//! The frame around the documents: sidebar, start screen and About window.

use eframe::egui::{self, Align2, Sense};
use egui::RichText;

use super::menu::Command;
use super::{EditorState, file_name};
use crate::gui::theme::Palette;
use crate::gui::widgets::{self, Icon, HEADER_HEIGHT, HEADER_PADDING, TRAFFIC_LIGHTS_WIDTH, icon_button, paint_icon, primary_button};

/// One line of the sidebar.
fn item(ui: &mut egui::Ui, palette: &Palette, icon: Icon, label: &str, selected: bool) -> egui::Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 36.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, label));
    if selected || response.hovered() {
        let fill = if selected { palette.control_selected() } else { palette.control_hover() };
        ui.painter().rect_filled(rect, 7.0, fill);
    }
    let slot = egui::Rect::from_center_size(rect.left_center() + egui::vec2(16.0, 0.0), egui::Vec2::splat(16.0));
    paint_icon(ui.painter(), slot, icon, palette.muted);
    let clip = rect.with_max_x(rect.right() - 24.0);
    ui.painter().with_clip_rect(clip.intersect(ui.clip_rect())).text(
        rect.left_center() + egui::vec2(32.0, 0.0),
        Align2::LEFT_CENTER,
        label,
        egui::TextStyle::Body.resolve(ui.style()),
        palette.text,
    );
    response
}

fn heading(ui: &mut egui::Ui, palette: &Palette, text: &str) {
    ui.add_space(14.0);
    ui.label(RichText::new(format!("  {text}")).color(palette.muted).small());
    ui.add_space(2.0);
}

pub fn sidebar(
    ui: &mut egui::Ui,
    palette: &Palette,
    documents: &[EditorState],
    active: Option<usize>,
    recent: &[String],
    glass: bool,
) -> Option<Command> {
    let mut command = None;
    let frame = egui::Frame::new()
        .fill(if glass { palette.sidebar_glass() } else { palette.sidebar() })
        .inner_margin(egui::Margin { left: 8, right: 8, top: HEADER_PADDING as i8, bottom: 8 });
    egui::Panel::left("sidebar").frame(frame).default_size(240.0).size_range(180.0..=360.0).show(ui, |ui| {
        let strip = ui.max_rect().with_max_y(ui.max_rect().top() + HEADER_HEIGHT);
        widgets::drag_window(ui, strip);
        ui.horizontal(|ui| {
            let fullscreen = ui.input(|i| i.viewport().fullscreen.unwrap_or(false));
            ui.add_space(if fullscreen { 0.0 } else { TRAFFIC_LIGHTS_WIDTH - 8.0 });
            if icon_button(ui, Icon::Sidebar, "Hide sidebar (⌃⌘S)").clicked() {
                command = Some(Command::ToggleSidebar);
            }
        });
        ui.add_space(10.0);
        ui.spacing_mut().item_spacing.y = 2.0;
        if item(ui, palette, Icon::Plus, "New CSV", false).clicked() {
            command = Some(Command::New);
        }
        if item(ui, palette, Icon::Folder, "Open…", false).clicked() {
            command = Some(Command::Open);
        }

        egui::Panel::bottom("sidebar_bottom")
            .frame(egui::Frame::new())
            .show(ui, |ui| {
                ui.add_space(6.0);
                if item(ui, palette, Icon::Gear, "Settings", false).clicked() {
                    command = Some(Command::Settings);
                }
            });

        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            if !documents.is_empty() {
                heading(ui, palette, "Open files");
            }
            for (index, document) in documents.iter().enumerate() {
                let name = file_name(&document.filename);
                let row = ui
                    .push_id(document.id, |ui| item(ui, palette, Icon::File, &name, active == Some(index)))
                    .inner;
                // Right end: close button under the pointer, else an unsaved dot
                let slot = egui::Rect::from_center_size(row.rect.right_center() - egui::vec2(14.0, 0.0), egui::Vec2::splat(18.0));
                let close = ui.interact(slot, ui.scope_id().with(("close", document.id)), Sense::click());
                if row.hovered() || close.hovered() {
                    paint_icon(ui.painter(), slot, Icon::Close, if close.hovered() { palette.text } else { palette.muted });
                } else if document.has_unsaved() {
                    ui.painter().circle_filled(slot.center(), 3.5, palette.accent);
                }
                if close.clicked() {
                    command = Some(Command::CloseFile(index));
                } else if row.on_hover_text(&document.filename).clicked() {
                    command = Some(Command::Show(index));
                }
            }

            let others: Vec<_> = recent
                .iter()
                .filter(|path| documents.iter().all(|d| d.filename != **path))
                .collect();
            if !others.is_empty() {
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("  Recent").color(palette.muted).small());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let clear = RichText::new("Clear").color(palette.muted).small();
                        if ui.add(egui::Button::new(clear).frame(false))
                            .on_hover_text("Forget recently opened files. The files stay on disk.")
                            .clicked()
                        {
                            command = Some(Command::ClearRecent);
                        }
                    });
                });
                ui.add_space(2.0);
            }
            for path in others {
                let row = ui
                    .push_id(path, |ui| item(ui, palette, Icon::Clock, &file_name(path), false))
                    .inner;
                if row.on_hover_text(path).clicked() {
                    command = Some(Command::OpenPath(path.into()));
                }
            }
        });
    });
    command
}

/// Shown while no file is open.
pub fn welcome(
    ui: &mut egui::Ui,
    palette: &Palette,
    logo: &egui::TextureHandle,
    sidebar: bool,
) -> Option<Command> {
    let mut command = None;
    egui::CentralPanel::default().show(ui, |ui| {
        let strip = ui.max_rect().with_max_y(ui.max_rect().top() + HEADER_HEIGHT);
        widgets::drag_window(ui, strip);
        if !sidebar {
            let corner = egui::Rect::from_min_size(egui::pos2(TRAFFIC_LIGHTS_WIDTH, HEADER_PADDING), egui::vec2(32.0, widgets::CONTROL_HEIGHT));
            let mut corner = ui.new_child(egui::UiBuilder::new().max_rect(corner));
            if icon_button(&mut corner, Icon::Sidebar, "Show sidebar (⌃⌘S)").clicked() {
                command = Some(Command::ToggleSidebar);
            }
        }
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.5 - 130.0).max(40.0));
            ui.add(egui::Image::new(logo).fit_to_exact_size(egui::vec2(96.0, 96.0)));
            ui.add_space(8.0);
            ui.label(RichText::new("Open a CSV file").size(22.0).strong());
            ui.label(RichText::new("Or drop files anywhere on this window.").color(palette.muted));
            ui.add_space(16.0);
            if primary_button(ui, "Open…").clicked() {
                command = Some(Command::Open);
            }
            ui.add_space(4.0);
            if ui.button("New CSV").clicked() {
                command = Some(Command::New);
            }
        });
    });
    command
}

/// The About window. Returns whether it has keyboard focus.
pub fn about(ctx: &egui::Context, open: &mut bool, palette: &Palette, logo: &egui::TextureHandle, chrome: egui::SystemTheme) -> bool {
    let viewport = widgets::secondary_window("About Kolom", [300.0, 300.0]);
    ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("about"), viewport, |ui, _| {
        let ctx = ui.ctx().clone();
        ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(chrome));
        let frame = egui::Frame::new().fill(palette.chrome).inner_margin(egui::Margin { left: 20, right: 20, top: 0, bottom: 20 });
        widgets::title_strip(ui, palette.chrome, "");
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add(egui::Image::new(logo).fit_to_exact_size(egui::vec2(104.0, 104.0)));
                ui.add_space(6.0);
                ui.label(RichText::new("Kolom").size(20.0).strong());
                ui.label(RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION"))).color(palette.muted).small());
                ui.add_space(10.0);
                ui.label("A CSV viewer and editor for large files.");
            });
        });
        if ctx.input(|i| i.viewport().close_requested()) {
            *open = false;
        }
        ctx.input(|i| i.focused)
    })
}
