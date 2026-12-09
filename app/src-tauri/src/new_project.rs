//! Making a new project, as `npx @iridian-dmx/create` does, from the same template.

use std::{fs, io, path::Path};

use tauri::AppHandle;
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

use crate::project;

/// The template's files, by where they go. `npx @iridian-dmx/create` also writes a `tsconfig.json`, but the
/// app writes its own when it opens a project, with the typings that come with it.
const FILES: &[(&str, &str)] = &[
    (
        "iridian.json",
        include_str!("../../../packages/create/template/iridian.json"),
    ),
    (
        "src/main.ts",
        include_str!("../../../packages/create/template/src/main.ts"),
    ),
    (
        "package.json",
        include_str!("../../../packages/create/template/package.json"),
    ),
    (
        ".gitignore",
        include_str!("../../../packages/create/template/gitignore"),
    ),
];

/// The version of the packages that the project asks for: the SDK that comes with the app.
fn version() -> String {
    let manifest = include_str!("../../../packages/sdk/package.json");
    let manifest: serde_json::Value = serde_json::from_str(manifest).expect("it is valid");
    manifest["version"]
        .as_str()
        .expect("it has a version")
        .to_owned()
}

/// Writes a new project into a folder that does not exist yet or is empty.
pub fn create(folder: &Path) -> io::Result<()> {
    if folder.exists() && fs::read_dir(folder)?.next().is_some() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "The folder is not empty. Choose another name, or a folder that is empty.",
        ));
    }
    let file_name = folder
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "my-show".to_owned());
    // As the title bar shows it: my-show is My Show.
    let name = file_name
        .split(['-', '_', ' '])
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut letters = word.chars();
            letters
                .next()
                .map(|first| first.to_uppercase().chain(letters).collect::<String>())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ");
    let package: String = file_name
        .to_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "._-".contains(c) {
                c
            } else {
                '-'
            }
        })
        .collect();
    let version = version();
    for (path, text) in FILES {
        let text = text
            .replace("{{name}}", &name.replace('"', "\\\""))
            .replace("{{package}}", &package)
            .replace("{{version}}", &version);
        let path = folder.join(path);
        fs::create_dir_all(path.parent().expect("it is in the folder"))?;
        fs::write(path, text)?;
    }
    Ok(())
}

/// Asks where the new project goes, makes it and opens it.
pub fn choose(app: &AppHandle) {
    let dialog = app
        .dialog()
        .file()
        .set_title("New Project")
        .set_file_name("my-show");
    let app = app.clone();
    dialog.save_file(move |folder| {
        let Some(Ok(folder)) = folder.map(|folder| folder.into_path()) else {
            return;
        };
        match create(&folder) {
            Ok(()) => project::open(&app, folder),
            Err(error) => show_error(&app, &folder, &error),
        }
    });
}

fn show_error(app: &AppHandle, folder: &Path, error: &io::Error) {
    app.dialog()
        .message(error.to_string())
        .title(format!("Could not make {}", folder.display()))
        .kind(MessageDialogKind::Error)
        .show(|_| {});
}

#[tauri::command]
pub fn new_project(app: AppHandle) {
    choose(&app);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_the_project_of_the_guide() {
        let folder = tempfile::tempdir().unwrap();
        let project = folder.path().join("my-show");
        create(&project).unwrap();
        let manifest = fs::read_to_string(project.join("iridian.json")).unwrap();
        assert!(manifest.contains("\"name\": \"My Show\""), "{manifest}");
        assert!(manifest.contains("127.0.0.1"));
        let main = fs::read_to_string(project.join("src/main.ts")).unwrap();
        assert!(main.contains("from '@iridian-dmx/sdk'"));
        let package = fs::read_to_string(project.join("package.json")).unwrap();
        assert!(package.contains("\"name\": \"my-show\""));
        assert!(package.contains(&format!("\"^{}\"", version())));
        assert!(project.join(".gitignore").is_file());
        assert!(!project.join("tsconfig.json").exists());
    }

    #[test]
    fn a_folder_that_is_not_empty_is_left_alone() {
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join("notes.txt"), "mine").unwrap();
        assert!(create(folder.path()).is_err());
        assert_eq!(
            fs::read_to_string(folder.path().join("notes.txt")).unwrap(),
            "mine"
        );
        assert!(!folder.path().join("iridian.json").exists());
    }
}
