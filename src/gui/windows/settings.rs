//! Settings in their own window, laid out like macOS preferences.
//! Changes apply and save as they are made.

use eframe::egui::{self, Align, Layout, RichText};

use crate::backend::settings::{KeyCombo, KeybindingMode, Settings, Theme};
use crate::gui::theme::{self, Palette};
use crate::gui::widgets;

pub struct SettingsWindow {
    /// Whether this window has the keyboard
    pub focused: bool,
    selected_tab: SettingsTab,
    key_capture: Option<&'static str>,
    unsaved: bool,
    chrome: Option<egui::SystemTheme>,
}

#[derive(PartialEq, Clone, Copy, Debug)]
enum SettingsTab {
    General,
    Appearance,
    Keyboard,
}

impl SettingsWindow {
    pub fn new() -> Self {
        Self {
            focused: false,
            selected_tab: SettingsTab::General,
            key_capture: None,
            unsaved: false,
            chrome: None,
        }
    }

    /// Forget window state after it was closed from outside
    pub fn closed(&mut self) {
        self.focused = false;
        self.key_capture = None;
        self.chrome = None;
    }

    pub fn show(&mut self, ctx: &egui::Context, open: &mut bool, settings: &mut Settings, palette: &Palette) {
        let viewport = widgets::secondary_window("Settings", [520.0, 512.0]);

        ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("settings"), viewport, |ui, _| {
            let ctx = ui.ctx().clone();
            let chrome = theme::palette_theme(palette.dark);
            if self.chrome != Some(chrome) {
                ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(chrome));
                self.chrome = Some(chrome);
            }
            let before = serde_json::to_string(settings).ok();
            let frame = egui::Frame::new().fill(palette.chrome).inner_margin(egui::Margin { left: 20, right: 20, top: 8, bottom: 20 });
            widgets::title_strip(ui, palette.chrome, "Settings");
            egui::CentralPanel::default().frame(frame).show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    widgets::segmented(ui, &mut self.selected_tab, &[
                        (SettingsTab::General, "General"),
                        (SettingsTab::Appearance, "Appearance"),
                        (SettingsTab::Keyboard, "Keyboard"),
                    ]);
                });
                ui.add_space(16.0);
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| match self.selected_tab {
                    SettingsTab::General => general(ui, settings, palette),
                    SettingsTab::Appearance => appearance(ui, settings, palette),
                    SettingsTab::Keyboard => self.keyboard(ui, settings, palette),
                });
            });
            self.unsaved |= serde_json::to_string(settings).ok() != before;
            // Wait for a slider drag to finish before writing
            if self.unsaved && !ctx.input(|i| i.pointer.any_down()) {
                settings.save();
                self.unsaved = false;
            }

            self.focused = ctx.input(|i| i.focused);
            // Cmd+W and Cmd+Q arrive through the menu bar
            if ctx.input(|i| i.viewport().close_requested()) {
                *open = false;
                self.closed();
                if self.unsaved {
                    settings.save();
                    self.unsaved = false;
                }
            }
        });
    }

    fn keyboard(&mut self, ui: &mut egui::Ui, settings: &mut Settings, palette: &Palette) {
        group(ui, palette, "", |g| {
            g.row("Editing style", |ui| {
                widgets::segmented(ui, &mut settings.keybinding_mode, &[
                    (KeybindingMode::Standard, "Standard"),
                    (KeybindingMode::Vim, "Vim"),
                ]);
            });
        });

        let keymap = &mut settings.keymap;
        group(ui, palette, "Shortcuts", |g| {
            for (label, id, combo) in [
                ("Move up", "move_up", &mut keymap.move_up),
                ("Move down", "move_down", &mut keymap.move_down),
                ("Move left", "move_left", &mut keymap.move_left),
                ("Move right", "move_right", &mut keymap.move_right),
                ("Undo", "undo", &mut keymap.undo),
                ("Redo", "redo", &mut keymap.redo),
                ("Save", "save", &mut keymap.save),
                ("Column profile", "toggle_hud", &mut keymap.toggle_hud),
            ] {
                g.row(label, |ui| key_binder(ui, &mut self.key_capture, id, combo));
            }
        });
    }
}

impl Default for SettingsWindow {
    fn default() -> Self {
        Self::new()
    }
}

fn general(ui: &mut egui::Ui, settings: &mut Settings, palette: &Palette) {
    group(ui, palette, "Editing", |g| {
        g.row("Edit cells in a popup", |ui| {
            widgets::switch(ui, &mut settings.use_edit_modal);
        });
        g.row("Format JSON when the popup opens", |ui| {
            widgets::switch(ui, &mut settings.auto_beautify_json);
        });
        g.row("Show column profile", |ui| {
            widgets::switch(ui, &mut settings.show_profile_hud);
        });
    });
    group(ui, palette, "Recent files", |g| {
        g.row("Files to remember", |ui| {
            ui.add(egui::Slider::new(&mut settings.max_recent_files, 1..=20).trailing_fill(true));
        });
        g.row("History", |ui| {
            if ui.add_enabled(!settings.recent_files.is_empty(), egui::Button::new("Clear")).clicked() {
                settings.recent_files.clear();
            }
        });
    });
}

fn appearance(ui: &mut egui::Ui, settings: &mut Settings, palette: &Palette) {
    group(ui, palette, "Theme", |g| {
        g.row("Colors", |ui| {
            let selected = match settings.theme {
                Theme::Custom(i) => settings.custom_themes.get(i).map_or("Custom", |t| t.name.as_str()),
                theme => theme.name(),
            };
            egui::ComboBox::from_id_salt("theme").selected_text(selected.to_string()).show_ui(ui, |ui| {
                for theme in Theme::builtin_all() {
                    ui.selectable_value(&mut settings.theme, *theme, theme.name());
                }
                for (i, custom) in settings.custom_themes.iter().enumerate() {
                    ui.selectable_value(&mut settings.theme, Theme::Custom(i), &custom.name);
                }
            });
        });
        let mut custom_stripe = settings.stripe_color.is_some();
        g.row("Custom stripe color", |ui| {
            if widgets::switch(ui, &mut custom_stripe).changed() {
                let [r, green, b, _] = palette.stripe.to_array();
                settings.stripe_color = custom_stripe.then_some([r, green, b]);
            }
            if let Some(ref mut color) = settings.stripe_color {
                ui.color_edit_button_srgb(color);
            }
        });
    });
    group(ui, palette, "Text and rows", |g| {
        g.row("Text size", |ui| {
            ui.add(egui::Slider::new(&mut settings.font_size, 10.0..=24.0).step_by(1.0).trailing_fill(true));
        });
        g.row("Row height", |ui| {
            ui.add(egui::Slider::new(&mut settings.row_height, 20.0..=60.0).step_by(1.0).trailing_fill(true));
        });
        g.row("Monospace font", |ui| {
            egui::ComboBox::from_id_salt("font").selected_text(settings.font_family.clone()).show_ui(ui, |ui| {
                for font in Settings::available_fonts() {
                    ui.selectable_value(&mut settings.font_family, font.to_string(), font);
                }
            });
        });
    });
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if ui.button("Restore Defaults").clicked() {
            let recent = std::mem::take(&mut settings.recent_files);
            let custom = std::mem::take(&mut settings.custom_themes);
            *settings = Settings::default();
            settings.recent_files = recent;
            settings.custom_themes = custom;
        }
    });
}

/// Rows of a rounded box, separated by hairlines.
struct Group<'a> {
    ui: &'a mut egui::Ui,
    palette: &'a Palette,
    rows: usize,
}

impl Group<'_> {
    fn row(&mut self, label: &str, control: impl FnOnce(&mut egui::Ui)) {
        if self.rows > 0 {
            let width = self.ui.available_width();
            let (line, _) = self.ui.allocate_exact_size(egui::vec2(width, 1.0), egui::Sense::hover());
            self.ui.painter().hline(line.x_range(), line.center().y, (1.0_f32, self.palette.border));
        }
        self.rows += 1;
        self.ui.horizontal(|ui| {
            ui.set_min_height(30.0);
            ui.label(label);
            ui.with_layout(Layout::right_to_left(Align::Center), control);
        });
    }
}

fn group(ui: &mut egui::Ui, palette: &Palette, title: &str, rows: impl FnOnce(&mut Group)) {
    if !title.is_empty() {
        ui.label(RichText::new(title).strong());
    }
    egui::Frame::new()
        .fill(palette.group())
        .stroke((1.0_f32, palette.border))
        .corner_radius(10.0)
        .inner_margin(egui::Margin::symmetric(12, 4))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            rows(&mut Group { ui, palette, rows: 0 });
        });
    ui.add_space(14.0);
}

/// A shortcut shown with the Mac's modifier symbols.
fn describe(combo: &KeyCombo) -> String {
    let m = combo.modifiers;
    let mut text = String::new();
    for (held, symbol) in [(m.ctrl && !m.command, "⌃"), (m.alt, "⌥"), (m.shift, "⇧"), (m.command || m.mac_cmd, "⌘")] {
        if held {
            text.push_str(symbol);
        }
    }
    text.push_str(match combo.key {
        egui::Key::ArrowUp => "↑",
        egui::Key::ArrowDown => "↓",
        egui::Key::ArrowLeft => "←",
        egui::Key::ArrowRight => "→",
        key => key.symbol_or_name(),
    });
    text
}

fn key_binder(ui: &mut egui::Ui, capture: &mut Option<&'static str>, id: &'static str, combo: &mut KeyCombo) {
    let capturing = *capture == Some(id);
    let text = if capturing { "Press a shortcut".to_string() } else { describe(combo) };
    if ui.add(egui::Button::new(text).min_size(egui::vec2(110.0, 22.0))).clicked() {
        *capture = Some(id);
    }
    if !capturing {
        return;
    }
    let pressed = ui.input(|i| {
        i.events.iter().find_map(|event| match event {
            egui::Event::Key { key, pressed: true, modifiers, .. } => Some(KeyCombo { key: *key, modifiers: *modifiers }),
            _ => None,
        })
    });
    if let Some(new) = pressed {
        // A bare Escape cancels
        if !(new.key == egui::Key::Escape && new.modifiers.is_none()) {
            *combo = new;
        }
        *capture = None;
    }
}
