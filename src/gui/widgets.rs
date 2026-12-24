//! Controls egui lacks, drawn the way macOS draws them.

use eframe::egui::{self, Color32, CornerRadius, Response, RichText, Sense, Stroke, StrokeKind};

/// Height of the main window's header; its close/minimise/zoom buttons are moved to suit
pub const HEADER_HEIGHT: f32 = 46.0;
/// Height of a row of controls
pub const CONTROL_HEIGHT: f32 = 30.0;
/// Space above and below such a row that centers it in the header
pub const HEADER_PADDING: f32 = (HEADER_HEIGHT - CONTROL_HEIGHT) / 2.0;
/// Height of the system's own title strip, as on the secondary windows
pub const TITLE_BAR_HEIGHT: f32 = 32.0;
/// Room those buttons take on the left of that strip
pub const TRAFFIC_LIGHTS_WIDTH: f32 = 88.0;

/// Let empty parts of `rect` move and zoom the window, like a title bar.
/// Call before adding widgets so that they stay on top.
pub fn drag_window(ui: &egui::Ui, rect: egui::Rect) {
    let response = ui.interact(rect, ui.scope_id().with("title_bar"), Sense::click_and_drag());
    if response.double_clicked() {
        let maximized = ui.input(|i| i.viewport().maximized.unwrap_or(false));
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
    } else if response.drag_started_by(egui::PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }
}

/// A secondary window whose title strip we paint ourselves. The system one comes
/// out see-through once the app has a translucent window.
pub fn secondary_window(title: &str, size: [f32; 2]) -> egui::ViewportBuilder {
    egui::ViewportBuilder::default()
        .with_title(title)
        .with_inner_size(size)
        .with_fullsize_content_view(true)
        .with_titlebar_shown(false)
        .with_title_shown(false)
        .with_resizable(false)
        .with_maximize_button(false)
        .with_minimize_button(false)
}

/// The top strip of such a window: draggable, with an optional centered title.
pub fn title_strip(ui: &mut egui::Ui, fill: Color32, title: &str) {
    egui::Panel::top("window_title")
        .frame(egui::Frame::new().fill(fill))
        .exact_size(TITLE_BAR_HEIGHT)
        .show_separator_line(false)
        .show(ui, |ui| {
            let rect = ui.max_rect();
            drag_window(ui, rect);
            let font = egui::TextStyle::Button.resolve(ui.style());
            let color = ui.visuals().text_color();
            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, title, font, color);
        });
}

/// The default action of a dialog or toolbar: text and background swapped.
pub fn primary_button(ui: &mut egui::Ui, text: &str) -> Response {
    let (fill, label) = (ui.visuals().text_color(), ui.visuals().panel_fill);
    ui.add(egui::Button::new(RichText::new(text).color(label)).fill(fill).stroke(Stroke::NONE))
}

/// A button that only shows its shape under the pointer, as in a toolbar.
pub fn toolbar_style(ui: &mut egui::Ui) {
    let widgets = &mut ui.visuals_mut().widgets;
    widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    widgets.inactive.bg_stroke = Stroke::NONE;
}

/// Lay out a dropdown's entries like a macOS menu: room around the text and a
/// rounded accent highlight. Call first thing inside the menu.
pub fn menu_style(ui: &mut egui::Ui, width: f32) {
    ui.set_min_width(width);
    let spacing = ui.spacing_mut();
    spacing.button_padding = egui::vec2(10.0, 4.0);
    spacing.item_spacing.y = 2.0;
    spacing.interact_size.y = 28.0;
    let visuals = ui.visuals_mut();
    let accent = visuals.selection.stroke.color;
    for widget in [&mut visuals.widgets.hovered, &mut visuals.widgets.active] {
        widget.weak_bg_fill = accent;
        widget.bg_stroke = Stroke::NONE;
        widget.fg_stroke.color = Color32::WHITE;
        widget.corner_radius = CornerRadius::same(6);
        widget.expansion = 0.0;
    }
}

/// A menu entry that is on or off, marked with a check as on the Mac.
pub fn menu_check(ui: &mut egui::Ui, on: &mut bool, text: &str) {
    let mark = if *on { "✓" } else { "    " };
    if ui.button(format!("{mark}  {text}")).clicked() {
        *on = !*on;
        ui.close();
    }
}

/// An on/off switch.
pub fn switch(ui: &mut egui::Ui, on: &mut bool) -> Response {
    let (rect, mut response) = ui.allocate_exact_size(egui::vec2(36.0, 21.0), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), *on, ""));

    let t = ui.ctx().animate_bool_responsive(response.id, *on);
    let visuals = ui.visuals();
    let accent = visuals.selection.stroke.color;
    let off = visuals.widgets.noninteractive.bg_stroke.color;
    let track = Color32::from(egui::lerp(egui::Rgba::from(off)..=egui::Rgba::from(accent), t));
    ui.painter().rect_filled(rect, CornerRadius::same(11), track);
    let x = egui::lerp((rect.left() + 10.5)..=(rect.right() - 10.5), t);
    ui.painter().circle_filled(egui::pos2(x, rect.center().y), 8.5, Color32::WHITE);
    response
}

const SEGMENT_HEIGHT: f32 = CONTROL_HEIGHT;

/// The space a segmented control with these labels takes.
pub fn segmented_size<'a>(ui: &egui::Ui, labels: impl ExactSizeIterator<Item = &'a str>) -> egui::Vec2 {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let count = labels.len();
    let widest = labels
        .map(|label| ui.painter().layout_no_wrap(label.to_string(), font.clone(), Color32::WHITE).size().x)
        .fold(0.0, f32::max);
    egui::vec2((widest + 38.0).ceil() * count as f32, SEGMENT_HEIGHT)
}

/// A segmented control: one choice among a few, all visible.
pub fn segmented<T: PartialEq + Copy>(ui: &mut egui::Ui, value: &mut T, choices: &[(T, &str)]) {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let size = segmented_size(ui, choices.iter().map(|(_, label)| *label));
    let segment = egui::vec2(size.x / choices.len() as f32, size.y);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());

    let visuals = ui.visuals().clone();
    let border = visuals.widgets.noninteractive.bg_stroke;
    ui.painter().rect(rect, 8.0, visuals.extreme_bg_color, border, StrokeKind::Inside);
    for (i, (choice, label)) in choices.iter().enumerate() {
        let part = egui::Rect::from_min_size(rect.min + egui::vec2(segment.x * i as f32, 0.0), segment);
        let response = ui.interact(part, ui.scope_id().with(("segment", label)), Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::RadioButton, true, *value == *choice, *label)
        });
        if response.clicked() {
            *value = *choice;
        }
        if *value == *choice {
            let fill = visuals.widgets.inactive.bg_fill;
            ui.painter().rect(part.shrink(2.0), 6.0, fill, border, StrokeKind::Inside);
        }
        ui.painter().text(part.center(), egui::Align2::CENTER_CENTER, *label, font.clone(), visuals.text_color());
    }
}

/// Line icons, drawn so they stay sharp and follow the theme.
#[derive(Clone, Copy)]
pub enum Icon {
    Plus,
    Folder,
    File,
    Clock,
    Gear,
    Sidebar,
    Close,
    More,
}

pub fn paint_icon(painter: &egui::Painter, rect: egui::Rect, icon: Icon, color: Color32) {
    let c = rect.center();
    let line = Stroke::new(1.3_f32, color);
    let p = |x: f32, y: f32| c + egui::vec2(x, y);
    let path = |points: &[(f32, f32)]| {
        painter.add(egui::Shape::line(points.iter().map(|&(x, y)| p(x, y)).collect(), line));
    };
    let outline = |w: f32, h: f32, r: u8| {
        painter.rect_stroke(egui::Rect::from_center_size(c, egui::vec2(w, h)), r, line, StrokeKind::Middle);
    };
    match icon {
        Icon::Plus => {
            path(&[(-5.0, 0.0), (5.0, 0.0)]);
            path(&[(0.0, -5.0), (0.0, 5.0)]);
        }
        Icon::Folder => path(&[(-6.5, 5.0), (-6.5, -5.0), (-2.0, -5.0), (0.0, -2.5), (6.5, -2.5), (6.5, 5.0), (-6.5, 5.0)]),
        Icon::File => {
            path(&[(-5.0, -6.5), (2.0, -6.5), (5.0, -3.5), (5.0, 6.5), (-5.0, 6.5), (-5.0, -6.5)]);
            path(&[(-2.0, 0.0), (2.0, 0.0)]);
            path(&[(-2.0, 3.0), (2.0, 3.0)]);
        }
        Icon::Clock => {
            painter.circle_stroke(c, 6.0, line);
            path(&[(0.0, -3.0), (0.0, 0.0), (2.5, 1.5)]);
        }
        Icon::Gear => {
            painter.circle_stroke(c, 2.0, line);
            painter.circle_stroke(c, 4.8, line);
            for i in 0..8 {
                let (sin, cos) = (i as f32 * std::f32::consts::TAU / 8.0).sin_cos();
                path(&[(cos * 4.8, sin * 4.8), (cos * 6.8, sin * 6.8)]);
            }
        }
        Icon::Sidebar => {
            outline(14.0, 12.0, 3);
            path(&[(-2.5, -6.0), (-2.5, 6.0)]);
        }
        Icon::Close => {
            path(&[(-3.5, -3.5), (3.5, 3.5)]);
            path(&[(-3.5, 3.5), (3.5, -3.5)]);
        }
        Icon::More => {
            for x in [-5.0, 0.0, 5.0] {
                painter.circle_filled(p(x, 0.0), 1.5, color);
            }
        }
    }
}

/// A small borderless button holding an icon.
pub fn icon_button(ui: &mut egui::Ui, icon: Icon, hint: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(32.0, CONTROL_HEIGHT), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, hint));
    if response.hovered() {
        ui.painter().rect_filled(rect, 6.0, ui.visuals().widgets.hovered.bg_fill);
    }
    paint_icon(ui.painter(), rect, icon, ui.visuals().weak_text_color());
    response.on_hover_text(hint)
}
