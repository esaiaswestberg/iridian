//! Tauri commands and event bridge.

mod layout;

/// Runs the app until its last window closes.
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            layout::load_layout,
            layout::save_layout
        ])
        .run(tauri::generate_context!())
        .expect("failed to run the Tauri app");
}
