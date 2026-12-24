use serde::{Deserialize, Serialize};
use std::fs;
use directories::ProjectDirs;

#[derive(PartialEq, Clone, Copy, Serialize, Deserialize, Debug)]
pub enum Theme {
    System,
    Dark,
    Light,
    Monokai,
    Solarized,
    Nord,
    Dracula,
    Catppuccin,
    Custom(usize), // Index into custom_themes
}

impl Theme {
    pub fn builtin_all() -> &'static [Theme] {
        &[
            Theme::System,
            Theme::Dark,
            Theme::Light,
            Theme::Monokai,
            Theme::Solarized,
            Theme::Nord,
            Theme::Dracula,
            Theme::Catppuccin,
        ]
    }

    pub fn name(&self) -> &'static str {
        match self {
            Theme::System => "System",
            Theme::Dark => "Dark",
            Theme::Light => "Light",
            Theme::Monokai => "Monokai",
            Theme::Solarized => "Solarized",
            Theme::Nord => "Nord",
            Theme::Dracula => "Dracula",
            Theme::Catppuccin => "Catppuccin",
            Theme::Custom(_) => "Custom",
        }
    }
}

/// Custom theme definition - can be loaded from JSON files
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CustomTheme {
    pub name: String,
    pub bg_primary: [u8; 3],
    pub bg_secondary: [u8; 3],
    pub text_primary: [u8; 3],
    pub text_secondary: [u8; 3],
    pub accent: [u8; 3],
    pub selection: [u8; 3],
    pub border: [u8; 3],
    #[serde(default)]
    pub stripe: Option<[u8; 3]>,
}

impl Default for CustomTheme {
    fn default() -> Self {
        Self {
            name: "Custom".to_string(),
            bg_primary: [30, 30, 46],
            bg_secondary: [49, 50, 68],
            text_primary: [205, 214, 244],
            text_secondary: [166, 173, 200],
            accent: [203, 166, 247],
            selection: [69, 71, 90],
            border: [88, 91, 112],
            stripe: None,
        }
    }
}

/// Keybinding mode - Standard (GUI) or Vim (modal)
#[derive(PartialEq, Clone, Copy, Serialize, Deserialize, Debug, Default)]
pub enum KeybindingMode {
    #[default]
    Standard,  // Traditional GUI with Ctrl+S, Ctrl+Z, mouse-first
    Vim,       // Modal editing with hjkl, :commands, keyboard-first
}


impl KeybindingMode {
    pub fn name(&self) -> &'static str {
        match self {
            KeybindingMode::Standard => "Standard",
            KeybindingMode::Vim => "Vim",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct KeyCombo {
    pub key: eframe::egui::Key,
    pub modifiers: eframe::egui::Modifiers,
}

impl Default for KeyCombo {
    fn default() -> Self {
        Self {
            key: eframe::egui::Key::Space,
            modifiers: eframe::egui::Modifiers::NONE,
        }
    }
}

impl KeyCombo {
    pub fn matches(&self, input: &eframe::egui::InputState) -> bool {
        input.key_pressed(self.key) && input.modifiers.matches_exact(self.modifiers)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Keymap {
    pub move_up: KeyCombo,
    pub move_down: KeyCombo,
    pub move_left: KeyCombo,
    pub move_right: KeyCombo,
    pub undo: KeyCombo,
    pub redo: KeyCombo,
    pub save: KeyCombo,
    pub toggle_hud: KeyCombo,
}

impl Default for Keymap {
    fn default() -> Self {
        use eframe::egui::{Key, Modifiers};
        Self {
            move_up: KeyCombo { key: Key::ArrowUp, modifiers: Modifiers::NONE },
            move_down: KeyCombo { key: Key::ArrowDown, modifiers: Modifiers::NONE },
            move_left: KeyCombo { key: Key::ArrowLeft, modifiers: Modifiers::NONE },
            move_right: KeyCombo { key: Key::ArrowRight, modifiers: Modifiers::NONE },
            undo: KeyCombo { key: Key::Z, modifiers: Modifiers::COMMAND },
            redo: KeyCombo { key: Key::Y, modifiers: Modifiers::COMMAND },
            save: KeyCombo { key: Key::S, modifiers: Modifiers::COMMAND },
            toggle_hud: KeyCombo { key: Key::B, modifiers: Modifiers::COMMAND },
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Settings {
    pub theme: Theme,
    pub font_size: f32,
    pub row_height: f32,
    pub use_edit_modal: bool,
    #[serde(default)]
    pub auto_beautify_json: bool,
    #[serde(default)]
    pub recent_files: Vec<String>,
    #[serde(default = "default_max_recent")]
    pub max_recent_files: usize,
    #[serde(default)]
    pub stripe_color: Option<[u8; 3]>,
    #[serde(default)]
    pub custom_themes: Vec<CustomTheme>,
    #[serde(default = "default_font")]
    pub font_family: String,
    #[serde(default)]
    pub keybinding_mode: KeybindingMode,
    #[serde(default)]
    pub show_profile_hud: bool,
    #[serde(default = "default_true")]
    pub show_sidebar: bool,
    #[serde(default)]
    pub keymap: Keymap,
}

fn default_true() -> bool {
    true
}

fn default_max_recent() -> usize {
    10
}

fn default_font() -> String {
    "SF Mono".to_string()
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            font_size: 14.0,
            row_height: 28.0,
            use_edit_modal: false,
            auto_beautify_json: false,
            recent_files: Vec::new(),
            max_recent_files: 10,
            stripe_color: None,
            custom_themes: Vec::new(),
            font_family: default_font(),
            keybinding_mode: KeybindingMode::Standard,
            show_profile_hud: false,
            show_sidebar: true,
            keymap: Keymap::default(),
        }
    }
}

fn config_dir() -> Option<std::path::PathBuf> {
    ProjectDirs::from("", "", "Kolom").map(|d| d.config_dir().to_path_buf())
}

impl Settings {
    pub fn load() -> Self {
        let Some(dir) = config_dir() else { return Self::default() };
        let content = fs::read_to_string(dir.join("config.json"));
        let Some(mut settings) = content.ok().and_then(|c| serde_json::from_str::<Self>(&c).ok()) else {
            return Self::default();
        };
        // Older versions offered fonts that were never loaded
        if !Self::available_fonts().contains(&settings.font_family.as_str()) {
            settings.font_family = default_font();
        }
        settings
    }

    pub fn add_recent_file(&mut self, path: &str) {
        // Remove if already exists
        self.recent_files.retain(|p| p != path);
        // Add to front
        self.recent_files.insert(0, path.to_string());
        // Trim to max
        self.recent_files.truncate(self.max_recent_files);
        self.save();
    }

    pub fn save(&self) {
        let Some(dir) = config_dir() else { return };
        let _ = fs::create_dir_all(&dir);
        if let Ok(content) = serde_json::to_string_pretty(self) {
            let _ = fs::write(dir.join("config.json"), content);
        }
    }

    /// Add the themes found in the themes folder
    pub fn load_custom_themes(&mut self) {
        let Some(dir) = config_dir() else { return };
        for entry in fs::read_dir(dir.join("themes")).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "json")
                && let Ok(content) = fs::read_to_string(&path)
                && let Ok(theme) = serde_json::from_str::<CustomTheme>(&content)
                && !self.custom_themes.iter().any(|t| t.name == theme.name)
            {
                self.custom_themes.push(theme);
            }
        }
    }

    /// Monospace fonts for the text view and numbers
    pub fn available_fonts() -> Vec<&'static str> {
        vec!["SF Mono", "Menlo", "Monaco"]
    }
}
