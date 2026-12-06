//! Hosts the WebView benchmarks: streams data to the page and prints what it reports.

use std::time::{Duration, Instant};

use tauri::{
    AppHandle, Manager,
    ipc::{Channel, InvokeResponseBody},
};

/// Sends binary frames at a fixed rate, the way the engine would.
#[tauri::command(async)]
fn stream(channel: Channel<InvokeResponseBody>, bytes: usize, hz: f64, seconds: f64) {
    let start = Instant::now();
    for frame in 0..(hz * seconds) as u32 {
        let deadline = start + Duration::from_secs_f64(1.0 / hz) * frame;
        std::thread::sleep(deadline.saturating_duration_since(Instant::now()));
        let data = (0..bytes / 4)
            .flat_map(|i| (0.5 + 0.5 * (frame as f32 * 0.1 + i as f32 * 0.3).sin()).to_le_bytes())
            .collect();
        if channel.send(InvokeResponseBody::Raw(data)).is_err() {
            return;
        }
    }
}

#[tauri::command]
fn report(line: &str) {
    println!("{line}");
}

#[tauri::command]
fn finish(app: AppHandle) {
    app.exit(0);
}

fn main() {
    let mut app = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![stream, report, finish])
        .setup(|app| {
            let window = app.get_webview_window("main").unwrap();
            let ns_window = window.ns_window()? as *mut objc2::runtime::AnyObject;
            // canJoinAllSpaces | stationary | fullScreenAuxiliary: macOS throttles hidden windows,
            // so the window has to float above full-screen apps too.
            let behavior: usize = 1 | 1 << 4 | 1 << 8;
            // SAFETY: `ns_window` is a live NSWindow, and setup runs on the main thread.
            unsafe {
                let _: () = objc2::msg_send![ns_window, setCollectionBehavior: behavior];
                let _: () = objc2::msg_send![ns_window, orderFrontRegardless];
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("failed to build the spike");
    app.set_activation_policy(tauri::ActivationPolicy::Accessory);
    app.run(|_, _| {});
}
