#[cfg(not(target_os = "macos"))]
compile_error!("Kolom only runs on macOS");

pub mod backend;
pub mod gui;

use clap::Parser;
use std::path::PathBuf;
use anyhow::Result;

#[derive(Parser, Debug)]
#[command(version, about, long_about = None)]
struct Args {
    /// Path to the CSV file to open
    #[arg(short, long)]
    file: Option<PathBuf>,
}

fn main() -> Result<()> {
    let args = Args::parse();
    
    let mut native_options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([800.0, 600.0])
            // The toolbar doubles as the title bar
            .with_fullsize_content_view(true)
            // Lets the sidebar show the system blur behind it
            .with_transparent(true)
            .with_titlebar_shown(false)
            .with_title_shown(false)
            // Leave the Dock icon to the app bundle: setting one here keeps a
            // second full-size copy of it in memory
            .with_icon(eframe::egui::IconData::default()),
        ..Default::default()
    };
    
    // The default menu's Quit item exits without asking about unsaved changes.
    // Without it Cmd+Q reaches the app, which can ask.
    use winit::platform::macos::EventLoopBuilderExtMacOS;
    native_options.event_loop_builder = Some(Box::new(|builder| {
        builder.with_default_menu(false);
    }));
    
    crate::gui::finder::install();

    eframe::run_native(
        "Kolom",
        native_options,
        Box::new(move |cc| Ok(Box::new(crate::gui::app::GuiApp::new(cc, args.file)))),
    ).map_err(|e| anyhow::anyhow!("Eframe error: {}", e))?;

    Ok(())
}

