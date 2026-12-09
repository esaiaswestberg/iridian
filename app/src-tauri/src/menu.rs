//! The menu bar.

use std::sync::atomic::Ordering::Relaxed;

use tauri::{
    AppHandle, Emitter, Manager, Wry,
    menu::{
        AboutMetadata, CheckMenuItemBuilder, Menu, MenuBuilder, MenuEvent, MenuItemBuilder,
        SubmenuBuilder,
    },
};

use crate::{appearance, lock, new_project, panic, project, state::State};

const RECENT: &str = "recent:";

/// Makes the menu show the current state.
pub fn update(app: &AppHandle) {
    if let Err(error) = build(app).and_then(|menu| app.set_menu(menu)) {
        eprintln!("Could not update the menu: {error}");
    }
}

fn build(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let state = app.state::<State>();
    let is_open = state.open.lock().unwrap().is_some();

    let mut recent = SubmenuBuilder::new(app, "Open Recent");
    // Not locked while building, which waits for the main thread, where others may lock it.
    let projects = state.recent.lock().unwrap().projects().to_vec();
    for (i, path) in projects.iter().enumerate() {
        recent = recent.text(format!("{RECENT}{i}"), path.display().to_string());
    }
    let clear = MenuItemBuilder::with_id("clear-recent", "Clear Menu")
        .enabled(!projects.is_empty())
        .build(app)?;
    let recent = recent.separator().item(&clear).build()?;

    let app_menu = SubmenuBuilder::new(app, "Iridian")
        .about(Some(AboutMetadata::default()))
        .separator()
        .item(
            &MenuItemBuilder::with_id("settings", "Settings…")
                .accelerator("CmdOrCtrl+,")
                .build(app)?,
        )
        .separator()
        .services()
        .separator()
        .hide()
        .hide_others()
        .show_all()
        .separator()
        .quit()
        .build()?;
    let file = SubmenuBuilder::new(app, "File")
        .item(
            &MenuItemBuilder::with_id("new", "New Project…")
                .accelerator("CmdOrCtrl+N")
                .build(app)?,
        )
        .item(
            &MenuItemBuilder::with_id("open", "Open Project…")
                .accelerator("CmdOrCtrl+O")
                .build(app)?,
        )
        .item(&recent)
        .separator()
        .item(
            &MenuItemBuilder::with_id("close", "Close Project")
                .enabled(is_open)
                .build(app)?,
        )
        .build()?;
    let edit = SubmenuBuilder::new(app, "Edit")
        .undo()
        .redo()
        .separator()
        .cut()
        .copy()
        .paste()
        .select_all()
        .build()?;
    // In the menu so that the shortcuts work even if the UI is stuck.
    let output = SubmenuBuilder::new(app, "Output")
        .item(
            &CheckMenuItemBuilder::with_id("blackout", "Blackout")
                .accelerator("CmdOrCtrl+B")
                .checked(state.blackout())
                .enabled(is_open)
                .build(app)?,
        )
        .item(
            &MenuItemBuilder::with_id("release-all", "Release All")
                .accelerator("CmdOrCtrl+Shift+R")
                .enabled(is_open)
                .build(app)?,
        )
        .item(
            &CheckMenuItemBuilder::with_id("outputs-enabled", "Output Enabled")
                .accelerator("CmdOrCtrl+Shift+E")
                .checked(state.outputs_enabled.load(Relaxed))
                .build(app)?,
        )
        .build()?;
    let show = SubmenuBuilder::new(app, "Show")
        .item(
            &CheckMenuItemBuilder::with_id("lock", "Show Lock")
                .accelerator("CmdOrCtrl+L")
                .checked(state.locked())
                .enabled(is_open)
                .build(app)?,
        )
        .item(
            &MenuItemBuilder::with_id("apply", "Apply Changes")
                .accelerator("CmdOrCtrl+Shift+L")
                .enabled(state.locked())
                .build(app)?,
        )
        .build()?;
    let low_light = state.settings.get().theme == appearance::Theme::LowLight;
    let view = SubmenuBuilder::new(app, "View")
        .item(
            &CheckMenuItemBuilder::with_id("low-light", "Low-Light Theme")
                .checked(low_light)
                .build(app)?,
        )
        .separator()
        .item(
            &MenuItemBuilder::with_id("zoom-reset", "Actual Size")
                .accelerator("CmdOrCtrl+0")
                .build(app)?,
        )
        .item(
            &MenuItemBuilder::with_id("zoom-in", "Larger")
                .accelerator("CmdOrCtrl+=")
                .build(app)?,
        )
        .item(
            &MenuItemBuilder::with_id("zoom-out", "Smaller")
                .accelerator("CmdOrCtrl+-")
                .build(app)?,
        )
        .build()?;
    let window = SubmenuBuilder::new(app, "Window")
        .minimize()
        .maximize()
        .fullscreen()
        .build()?;
    MenuBuilder::new(app)
        .items(&[&app_menu, &file, &edit, &view, &show, &output, &window])
        .build()
}

pub fn on_event(app: &AppHandle, event: MenuEvent) {
    match event.id().as_ref() {
        "new" => new_project::choose(app),
        "open" => project::choose(app),
        "settings" => drop(app.emit("settings", ())),
        "close" => project::close(app),
        "blackout" => {
            panic::toggle_blackout(&app.state::<State>());
        }
        "release-all" => panic::release_all(app.state::<State>()),
        "outputs-enabled" => {
            panic::toggle_outputs(&app.state::<State>());
        }
        "lock" => {
            let locked = app.state::<State>().locked();
            lock::set_locked(app.clone(), !locked);
            // The system has ticked it, but it may not be locked yet, or stay so.
            update(app);
        }
        "apply" => lock::apply_changes(app.state::<State>()),
        "low-light" => appearance::toggle_low_light(app),
        "zoom-in" => appearance::zoom(app, true),
        "zoom-out" => appearance::zoom(app, false),
        "zoom-reset" => appearance::reset_zoom(app),
        "clear-recent" => project::clear_recent(app),
        id => {
            let index = id
                .strip_prefix(RECENT)
                .and_then(|i| i.parse::<usize>().ok());
            let Some(index) = index else { return };
            let state = app.state::<State>();
            let path = state.recent.lock().unwrap().projects().get(index).cloned();
            if let Some(path) = path {
                project::open(app, path);
            }
        }
    }
}
