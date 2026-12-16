//! Tauri commands and event bridge.

mod activity;
mod ai;
mod analysis;
mod appearance;
mod code;
mod crash;
mod dmx;
mod editor;
mod files;
mod fixtures;
mod inspect;
mod language_server;
mod layout;
mod library;
mod lock;
mod menu;
mod models;
mod new_project;
mod outputs;
mod panic;
mod playback;
mod programmer;
mod project;
mod rdm;
mod recent;
mod recovery;
mod render;
mod scene;
mod settings;
mod shortcuts;
mod stage;
mod state;
mod status;
mod surfaces;
mod timeline;
mod updates;
mod visual;

use std::{path::PathBuf, sync::Arc};

use crash::Reports;
use iridian_script::LogLevel;
use iridian_show::TypeChecker;
use recent::Recent;
use recovery::Keeper;
use settings::Store;
use state::State;
use tauri::{Manager, RunEvent};

/// Runs the app until its last window closes. Opens the project given as an argument, if any.
pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .on_web_content_process_terminate(|webview| {
            // What the window shows has crashed. The show has not.
            let state = webview.state::<State>();
            let message = "The window crashed, and was loaded again";
            state.log.write(LogLevel::Error, message);
            let _ = webview.reload();
        })
        .invoke_handler(tauri::generate_handler![
            ai::ai_config,
            analysis::analyse_audio,
            analysis::stop_analysis,
            ai::new_ai_token,
            ai::set_ai_integration,
            ai::set_ai_port,
            ai::set_unsaved_files,
            appearance::set_scale,
            appearance::set_theme,
            code::project_files,
            code::read_file,
            code::write_file,
            dmx::channel_owner,
            dmx::unwatch_universe,
            dmx::watch_universe,
            editor::open_location,
            fixtures::fixture_values,
            language_server::send_to_language_server,
            language_server::start_language_server,
            language_server::stop_language_server,
            layout::load_layout,
            layout::save_layout,
            library::add_fixture,
            library::choose_fixture_file,
            library::library,
            library::preview_fixture_file,
            library::preview_library_fixture,
            library::sync_library,
            lock::apply_changes,
            lock::pending_changes,
            lock::set_locked,
            outputs::edit_output,
            outputs::set_output_enabled,
            panic::release_all,
            panic::set_blackout,
            panic::set_outputs_enabled,
            models::model,
            playback::play,
            programmer::clear_programmer,
            programmer::part_values,
            programmer::program,
            programmer::programmer_code,
            new_project::new_project,
            project::choose_project,
            project::open_project,
            rdm::rdm,
            rdm::rdm_code,
            rdm::search_rdm,
            rdm::tell_rdm,
            recovery::dismiss_recovery,
            recovery::report_crash,
            recovery::restore,
            recovery::show_crash_report,
            shortcuts::choose_shortcut,
            shortcuts::set_shortcut,
            stage::load_stage,
            stage::save_stage,
            state::connect,
            surfaces::operate_controls,
            surfaces::watch_surfaces,
            timeline::waveform,
            render::rendered,
            visual::lights_shown,
            visual::unwatch_lights,
            visual::watch_lights,
            updates::dismiss_update,
            updates::install_update,
            updates::set_check_updates,
        ])
        .on_menu_event(menu::on_event)
        .setup(|app| {
            let folder = app.path().app_config_dir()?;
            let reports = Arc::new(Reports::new(folder.join("crash-reports")));
            reports.watch();
            let wanted = std::env::args_os().nth(1).map(PathBuf::from);
            let (keeper, crashed) = Keeper::start(folder.clone(), &reports, wanted.as_deref());
            let settings = Store::load(folder.join("settings.json"));
            let recent = Recent::load(folder.join("recent.json"));
            let type_checker = TypeChecker::find(&app.path().resource_dir()?);
            let can_update = updates::can_update(app.handle());
            app.manage(render::Renders::default());
            app.manage(analysis::Analyses::default());
            app.manage(State::new(
                recent,
                type_checker,
                keeper,
                settings,
                can_update,
            ));
            let app = app.handle();
            menu::update(app);
            appearance::update(app);
            state::start_updates(app.clone());
            dmx::start(app.clone());
            surfaces::start(app.clone());
            visual::start(app.clone());
            recovery::start_saving(app.clone());
            updates::start(app.clone());
            ai::apply(app);
            // After an update, the project that was open.
            let wanted = wanted.or_else(|| updates::project_to_reopen(&folder));
            match (crashed, wanted) {
                (Some(saved), _) => project::restore(app, saved),
                (None, Some(path)) => project::open(app, path),
                (None, None) => {}
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("failed to start the Tauri app");
    app.run(|app, event| {
        if let RunEvent::Exit = event {
            // Outputs say goodbye when they stop, so that receivers do not have to time out.
            let state = app.state::<State>();
            state.open.lock().unwrap().take();
            state.recovery.closed();
            state.language_server.lock().unwrap().take();
            state.ai.stop();
        }
    });
}
