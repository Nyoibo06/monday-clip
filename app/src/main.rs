#![windows_subsystem = "windows"]
mod apps; mod chime; mod share; mod log; mod trim; mod editor; mod daemon; mod update; mod audio; mod gameaudio; mod buffer; mod encoder; mod engine; mod frames; mod sound; mod thumbs; mod toast; mod ui;
pub use engine::{Control, Latest, Settings};
pub type Res<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;
fn main() -> eframe::Result {
    std::panic::set_hook(Box::new(|p| log::add(&format!("crash: {p}"))));
    // "--ui" is the window; without it we are the tray recorder
    if std::env::args().any(|a| a == "--ui") { return ui::run(); }
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|a| a == "--update") {
        return ui::update_popup(args.get(2).cloned().unwrap_or_default());
    }
    if !daemon::run() { return ui::run(); }
    Ok(())
}
