//! One palette per theme, applied to every widget.

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Stroke};
use std::sync::{Arc, Mutex};

use memmap2::Mmap;

use crate::backend::settings::{Settings, Theme};

#[derive(Clone, Copy, PartialEq)]
pub struct Palette {
    pub dark: bool,
    /// Data area
    pub bg: Color32,
    /// Toolbar, status bar, side panel
    pub chrome: Color32,
    /// Buttons and inputs
    pub control: Color32,
    pub border: Color32,
    pub text: Color32,
    pub muted: Color32,
    /// Selection and the primary action, nothing else
    pub accent: Color32,
    pub stripe: Color32,
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

#[allow(clippy::too_many_arguments)]
const fn palette(dark: bool, bg: u32, chrome: u32, control: u32, border: u32, text: u32, muted: u32, accent: u32, stripe: u32) -> Palette {
    Palette {
        dark,
        bg: rgb(bg),
        chrome: rgb(chrome),
        control: rgb(control),
        border: rgb(border),
        text: rgb(text),
        muted: rgb(muted),
        accent: rgb(accent),
        stripe: rgb(stripe),
    }
}

// The system colors and blue accent of macOS
const DARK: Palette = palette(true, 0x1a1a1a, 0x212121, 0x333333, 0x333333, 0xececec, 0x9b9b9b, 0x2f8cff, 0x1f1f1f);
const LIGHT: Palette = palette(false, 0xffffff, 0xf2f2f4, 0xffffff, 0xd6d6da, 0x1d1d1f, 0x6e6e73, 0x007aff, 0xf7f7f9);

/// Mix `amount` of `b` into `a`
fn blend(a: Color32, b: Color32, amount: f32) -> Color32 {
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * amount).round() as u8;
    Color32::from_rgb(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()))
}

impl Palette {
    pub fn sidebar(&self) -> Color32 {
        blend(self.chrome, self.bg, if self.dark { 0.0 } else { 0.3 })
    }

    /// A tint thin enough for the blur behind the window to show through
    pub fn sidebar_glass(&self) -> Color32 {
        let [r, g, b, _] = self.sidebar().to_array();
        Color32::from_rgba_unmultiplied(r, g, b, if self.dark { 110 } else { 120 })
    }

    // Washes over the sidebar, so they work on glass as well as on a flat color
    pub fn control_hover(&self) -> Color32 {
        self.text.gamma_multiply(0.06)
    }

    pub fn control_selected(&self) -> Color32 {
        self.text.gamma_multiply(0.11)
    }

    /// Boxes that group rows in the settings window
    pub fn group(&self) -> Color32 {
        blend(self.chrome, if self.dark { Color32::WHITE } else { self.bg }, if self.dark { 0.04 } else { 1.0 })
    }

    pub fn for_settings(settings: &Settings, system_dark: bool) -> Self {
        let mut p = match settings.theme {
            Theme::System => if system_dark { DARK } else { LIGHT },
            Theme::Dark => DARK,
            Theme::Light => LIGHT,
            Theme::Monokai => palette(true, 0x272822, 0x2e2f29, 0x3e3f37, 0x49483e, 0xf8f8f2, 0x99947c, 0xa6e22e, 0x2b2c26),
            Theme::Solarized => palette(true, 0x002b36, 0x073642, 0x0f4a59, 0x1c5564, 0xbcc7c7, 0x71878e, 0x268bd2, 0x03303c),
            Theme::Nord => palette(true, 0x2e3440, 0x353c4a, 0x434c5e, 0x4c566a, 0xeceff4, 0x97a1b5, 0x88c0d0, 0x323845),
            Theme::Dracula => palette(true, 0x282a36, 0x303241, 0x44475a, 0x4d5066, 0xf8f8f2, 0x8b93b8, 0xbd93f9, 0x2c2e3b),
            Theme::Catppuccin => palette(true, 0x1e1e2e, 0x262637, 0x313244, 0x45475a, 0xcdd6f4, 0x9399b2, 0xcba6f7, 0x222233),
            Theme::Custom(index) => match settings.custom_themes.get(index) {
                Some(c) => {
                    let color = |v: [u8; 3]| Color32::from_rgb(v[0], v[1], v[2]);
                    Palette {
                        dark: true,
                        bg: color(c.bg_primary),
                        chrome: color(c.bg_secondary),
                        control: color(c.selection),
                        border: color(c.border),
                        text: color(c.text_primary),
                        muted: color(c.text_secondary),
                        accent: color(c.accent),
                        stripe: color(c.stripe.unwrap_or(c.bg_primary)),
                    }
                }
                None => DARK,
            },
        };
        if let Some([r, g, b]) = settings.stripe_color {
            p.stripe = Color32::from_rgb(r, g, b);
        }
        p
    }

    pub fn apply(&self, ctx: &egui::Context, font_size: f32) {
        let mut visuals = if self.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        visuals.panel_fill = self.bg;
        visuals.window_fill = self.chrome;
        visuals.window_stroke = Stroke::new(1.0_f32, self.border);
        visuals.window_corner_radius = CornerRadius::same(10);
        visuals.menu_corner_radius = CornerRadius::same(8);
        visuals.faint_bg_color = self.stripe;
        visuals.extreme_bg_color = self.bg;
        visuals.override_text_color = Some(self.text);
        visuals.weak_text_color = Some(self.muted);
        visuals.hyperlink_color = self.accent;
        visuals.selection.bg_fill = self.accent.gamma_multiply(if self.dark { 0.28 } else { 0.18 });
        visuals.selection.stroke = Stroke::new(1.0_f32, self.accent);

        let radius = CornerRadius::same(6);
        let hover = blend(self.control, self.text, 0.08);
        let press = blend(self.control, self.text, 0.18);
        let widgets = &mut visuals.widgets;
        for (w, fill, outline) in [
            (&mut widgets.noninteractive, self.chrome, self.border),
            (&mut widgets.inactive, self.control, self.border),
            (&mut widgets.hovered, hover, self.border),
            (&mut widgets.active, press, self.border),
            (&mut widgets.open, hover, self.border),
        ] {
            w.bg_fill = fill;
            w.weak_bg_fill = fill;
            w.bg_stroke = Stroke::new(1.0_f32, outline);
            w.fg_stroke = Stroke::new(1.0_f32, self.text);
            w.corner_radius = radius;
            w.expansion = 0.0;
        }
        // Table cells meet at hairlines, with no other space between them
        let hairline = Stroke::new(1.0_f32, self.border.gamma_multiply(0.6));
        let table = &mut visuals.table;
        table.header_fill = self.chrome;
        table.header_stroke = Stroke::new(1.0_f32, self.border);
        table.column_stroke = hairline;
        table.resize_stroke = Some(hairline);
        table.row_stroke = Stroke::NONE;
        table.outer_stroke = Stroke::NONE;
        table.cell_margin = egui::Margin::ZERO;
        visuals.slider_trailing_fill = true;
        visuals.handle_shape = egui::style::HandleShape::Circle;
        visuals.popup_shadow.color = Color32::from_black_alpha(if self.dark { 90 } else { 40 });
        visuals.window_shadow.color = visuals.popup_shadow.color;

        ctx.all_styles_mut(|style| {
            style.visuals = visuals.clone();
            style.spacing.item_spacing = egui::vec2(8.0, 6.0);
            style.spacing.button_padding = egui::vec2(10.0, 5.0);
            style.spacing.window_margin = egui::Margin::same(14);
            style.spacing.menu_margin = egui::Margin::same(6);
            style.spacing.interact_size.y = crate::gui::widgets::CONTROL_HEIGHT;
            style.spacing.button_padding = egui::vec2(12.0, 5.0);
            for (text_style, font) in style.text_styles.iter_mut() {
                font.size = match text_style {
                    egui::TextStyle::Heading => font_size + 4.0,
                    egui::TextStyle::Small => font_size - 2.0,
                    _ => font_size,
                };
            }
        });
    }
}

/// The appearance of a secondary window's title bar: always the one the main
/// window resolved to, as those do not reliably follow the system themselves.
pub fn palette_theme(dark: bool) -> egui::SystemTheme {
    if dark { egui::SystemTheme::Dark } else { egui::SystemTheme::Light }
}

/// The appearance the main window's title bar should take for a theme.
pub fn window_theme(theme: Theme, dark: bool) -> egui::SystemTheme {
    match theme {
        Theme::System => egui::SystemTheme::SystemDefault,
        _ if dark => egui::SystemTheme::Dark,
        _ => egui::SystemTheme::Light,
    }
}

/// Monospace fonts the settings window can offer, with their files.
pub const MONO_FONTS: [(&str, &str); 3] = [
    ("SF Mono", "/System/Library/Fonts/SFNSMono.ttf"),
    ("Menlo", "/System/Library/Fonts/Menlo.ttc"),
    ("Monaco", "/System/Library/Fonts/Monaco.ttf"),
];

/// A system font's bytes, mapped rather than copied: only the parts that are
/// drawn take up memory, and the system can drop them again.
fn mapped_font(path: &'static str) -> Option<&'static [u8]> {
    static MAPPED: Mutex<Vec<(&str, &'static Mmap)>> = Mutex::new(Vec::new());
    let mut mapped = MAPPED.lock().unwrap();
    if let Some((_, map)) = mapped.iter().find(|(p, _)| *p == path) {
        return Some(map);
    }
    let file = std::fs::File::open(path).ok()?;
    // SAFETY: a system font file is not changed while the app runs
    let map: &'static Mmap = Box::leak(Box::new(unsafe { Mmap::map(&file) }.ok()?));
    mapped.push((path, map));
    Some(map)
}

/// Use the system fonts where they exist; egui's own stay as fallbacks.
pub fn install_fonts(ctx: &egui::Context, mono_name: &str) {
    let mut fonts = FontDefinitions::default();
    let mono = MONO_FONTS
        .iter()
        .find(|(name, _)| *name == mono_name)
        .unwrap_or(&MONO_FONTS[0]);
    for (family, path) in [
        (FontFamily::Proportional, "/System/Library/Fonts/SFNS.ttf"),
        (FontFamily::Monospace, mono.1),
    ] {
        if let Some(bytes) = mapped_font(path) {
            fonts.font_data.insert(path.to_string(), Arc::new(FontData::from_static(bytes)));
            fonts.families.entry(family).or_default().insert(0, path.to_string());
        }
    }
    ctx.set_fonts(fonts);
}
