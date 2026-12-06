//! The menu bar.

use tauri::{
    AppHandle, Manager, Wry,
    menu::{AboutMetadata, Menu, MenuBuilder, MenuEvent, MenuItemBuilder, SubmenuBuilder},
};

use crate::{project, state::State};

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
    let recent_state = state.recent.lock().unwrap();
    for (i, path) in recent_state.projects().iter().enumerate() {
        recent = recent.text(format!("{RECENT}{i}"), path.display().to_string());
    }
    let clear = MenuItemBuilder::with_id("clear-recent", "Clear Menu")
        .enabled(!recent_state.projects().is_empty())
        .build(app)?;
    drop(recent_state);
    let recent = recent.separator().item(&clear).build()?;

    let app_menu = SubmenuBuilder::new(app, "Iridian")
        .about(Some(AboutMetadata::default()))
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
    let window = SubmenuBuilder::new(app, "Window")
        .minimize()
        .maximize()
        .fullscreen()
        .build()?;
    MenuBuilder::new(app)
        .items(&[&app_menu, &file, &edit, &window])
        .build()
}

pub fn on_event(app: &AppHandle, event: MenuEvent) {
    match event.id().as_ref() {
        "open" => project::choose(app),
        "close" => project::close(app),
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
