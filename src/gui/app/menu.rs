//! Commands, and the macOS menu bar that offers them.

use eframe::egui;

use super::ViewMode;

#[derive(Clone, PartialEq, Debug)]
pub enum Command {
    About,
    Settings,
    Quit,
    New,
    Open,
    OpenPath(std::path::PathBuf),
    ClearRecent,
    /// Close the focused window, or else the current file
    Close,
    CloseFile(usize),
    Show(usize),
    Save,
    SaveAs,
    Export,
    Undo,
    Redo,
    ToggleSidebar,
    View(ViewMode),
    ToggleProfile,
    Find,
    AddRow,
    DeleteRows,
}

pub use mac::MenuBar;

mod mac {
    use std::sync::mpsc::{Receiver, channel};

    use muda::accelerator::{Accelerator, Code, Modifiers};
    use muda::{IsMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};

    use super::*;

    const RECENT: &str = "recent:";

    pub struct MenuBar {
        _menu: Menu,
        recent: Submenu,
        shown_recent: Vec<String>,
        events: Receiver<String>,
    }

    fn item(id: &str, text: &str, key: Option<(Modifiers, Code)>) -> MenuItem {
        MenuItem::with_id(id, text, true, key.map(|(m, c)| Accelerator::new(m, c)))
    }

    fn submenu(title: &str, items: &[&dyn IsMenuItem]) -> Submenu {
        Submenu::with_items(title, true, items).expect("static menu is valid")
    }

    impl MenuBar {
        /// Must run on the main thread once the application object exists.
        pub fn install(ctx: &egui::Context) -> Self {
            let cmd = Modifiers::META;
            let shift = Modifiers::META | Modifiers::SHIFT;
            let control = Modifiers::META | Modifiers::CONTROL;
            let line = PredefinedMenuItem::separator;

            let app = submenu("Kolom", &[
                &item("about", "About Kolom", None),
                &line(),
                &item("settings", "Settings…", Some((cmd, Code::Comma))),
                &line(),
                &PredefinedMenuItem::services(None),
                &line(),
                &PredefinedMenuItem::hide(None),
                &PredefinedMenuItem::hide_others(None),
                &PredefinedMenuItem::show_all(None),
                &line(),
                // Not the system Quit item: that one exits without asking about unsaved files
                &item("quit", "Quit Kolom", Some((cmd, Code::KeyQ))),
            ]);
            let recent = Submenu::new("Open Recent", true);
            let file = submenu("File", &[
                &item("new", "New", Some((cmd, Code::KeyN))),
                &item("open", "Open…", Some((cmd, Code::KeyO))),
                &recent,
                &line(),
                &item("close", "Close", Some((cmd, Code::KeyW))),
                &item("save", "Save", Some((cmd, Code::KeyS))),
                &item("save_as", "Save As…", Some((shift, Code::KeyS))),
                &item("export", "Export as JSON…", Some((shift, Code::KeyE))),
            ]);
            let edit = submenu("Edit", &[
                &item("undo", "Undo", Some((cmd, Code::KeyZ))),
                &item("redo", "Redo", Some((shift, Code::KeyZ))),
                &line(),
                &item("find", "Find", Some((cmd, Code::KeyF))),
                &line(),
                // No key equivalents here: they would be taken from text fields
                &item("add_row", "Add Row", None),
                &item("delete_rows", "Delete Rows", None),
            ]);
            let view = submenu("View", &[
                &item("sidebar", "Toggle Sidebar", Some((control, Code::KeyS))),
                &line(),
                &item("table", "Table", Some((cmd, Code::Digit1))),
                &item("text", "Text", Some((cmd, Code::Digit2))),
                &item("graph", "Graph", Some((cmd, Code::Digit3))),
                &line(),
                &item("profile", "Column Profile", Some((cmd, Code::KeyB))),
                &line(),
                &PredefinedMenuItem::fullscreen(None),
            ]);
            let window = submenu("Window", &[
                &PredefinedMenuItem::minimize(None),
                &PredefinedMenuItem::maximize(Some("Zoom")),
            ]);

            let menu = Menu::with_items(&[&app, &file, &edit, &view, &window]).expect("static menu is valid");
            menu.init_for_nsapp();
            window.set_as_windows_menu_for_nsapp();

            let (sender, events) = channel();
            let ctx = ctx.clone();
            MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: MenuEvent| {
                let _ = sender.send(event.id.0.clone());
                ctx.request_repaint();
            })));
            Self { _menu: menu, recent, shown_recent: Vec::new(), events }
        }

        pub fn set_recent(&mut self, files: &[String]) {
            if self.shown_recent == files {
                return;
            }
            while self.recent.remove_at(0).is_some() {}
            for path in files {
                let name = super::super::file_name(path);
                let _ = self.recent.append(&item(&format!("{RECENT}{path}"), &name, None));
            }
            let _ = self.recent.append(&PredefinedMenuItem::separator());
            let clear = MenuItem::with_id("clear_recent", "Clear Menu", !files.is_empty(), None);
            let _ = self.recent.append(&clear);
            self.shown_recent = files.to_vec();
        }

        pub fn commands(&self) -> Vec<Command> {
            self.events
                .try_iter()
                .filter_map(|id| {
                    if let Some(path) = id.strip_prefix(RECENT) {
                        return Some(Command::OpenPath(path.into()));
                    }
                    Some(match id.as_str() {
                        "about" => Command::About,
                        "clear_recent" => Command::ClearRecent,
                        "settings" => Command::Settings,
                        "quit" => Command::Quit,
                        "new" => Command::New,
                        "open" => Command::Open,
                        "close" => Command::Close,
                        "save" => Command::Save,
                        "save_as" => Command::SaveAs,
                        "export" => Command::Export,
                        "undo" => Command::Undo,
                        "redo" => Command::Redo,
                        "sidebar" => Command::ToggleSidebar,
                        "table" => Command::View(ViewMode::Table),
                        "text" => Command::View(ViewMode::Text),
                        "graph" => Command::View(ViewMode::Graph),
                        "profile" => Command::ToggleProfile,
                        "find" => Command::Find,
                        "add_row" => Command::AddRow,
                        "delete_rows" => Command::DeleteRows,
                        _ => return None,
                    })
                })
                .collect()
        }
    }
}
