//! The Library panel: fixtures from elsewhere, on their way into the project.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
    time::{Duration, UNIX_EPOCH},
};

use iridian_fixtures::ChannelSpec;
use iridian_import::{
    Import, ImportError, Plan, code,
    ofl::{self, Entry, OflLibrary},
};
use iridian_project::files::Saved;
use iridian_show::lower_priority;
use serde::Serialize;
use tauri::{AppHandle, Manager, ipc};
use tauri_plugin_dialog::DialogExt;
use ureq::{
    Agent,
    tls::{RootCerts, TlsConfig, TlsProvider},
};

use crate::state::State;

/// The library had 3 MB in 2026.
const MAX_DOWNLOAD: u64 = 100_000_000;

/// For all of it. The website can take more than a minute.
const TIMEOUT: Duration = Duration::from_secs(300);

#[derive(Default)]
pub struct Library {
    /// The Open Fixture Library, once it is needed and there is a copy.
    ofl: Mutex<Option<Arc<OflLibrary>>>,
    /// Held while downloading.
    syncing: Mutex<()>,
    /// What is being looked at.
    preview: Mutex<Option<Preview>>,
}

/// A fixture that could be added to the project.
struct Preview {
    /// Not the same for any other.
    id: u64,
    project: PathBuf,
    import: Import,
    plan: Plan,
}

#[derive(Serialize)]
pub struct LibraryView {
    fixtures: Vec<Entry>,
    /// When it was downloaded, in milliseconds since 1970. Nothing if it never was.
    synced: Option<u64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewView {
    id: u64,
    name: String,
    manufacturer: String,
    /// What it is called in code.
    export: String,
    /// Where its code goes, from the project's folder.
    path: String,
    /// Where its 3D model goes, if it has one.
    model: Option<String>,
    origin: Vec<String>,
    /// What could not be converted.
    notes: Vec<String>,
    modes: Vec<ModeView>,
    file: FileState,
    /// What is in the file and what would be, if these differ.
    change: Option<Change>,
    /// Whether it would replace another model.
    replaces_model: bool,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
enum FileState {
    New,
    /// It is in the project already.
    Same,
    Different,
}

#[derive(Serialize)]
struct Change {
    before: String,
    after: String,
}

#[derive(Serialize)]
struct ModeView {
    name: String,
    channels: Vec<ChannelView>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct ChannelView {
    name: String,
    /// What it controls, if that is known.
    attribute: Option<String>,
    /// Whether these are the lower 8 of 16 bits.
    fine: bool,
    /// From 1, if it is for one only.
    cell: Option<usize>,
}

#[derive(Serialize)]
pub struct Added {
    /// Whether somebody else has changed the file, so that nothing was written.
    conflict: bool,
    preview: PreviewView,
}

/// Does something that can take long, without holding up anything else.
async fn work<T: Send + 'static>(
    job: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let run = move || {
        let thread = std::thread::Builder::new().stack_size(8 << 20);
        let thread = thread.spawn(move || {
            lower_priority();
            job()
        });
        let thread = thread.map_err(|e| e.to_string())?;
        // Files can be damaged in ways that nobody has thought of.
        let panicked = |_| Err("Something went wrong in Iridian. Please report this".into());
        thread.join().unwrap_or_else(panicked)
    };
    let result = tauri::async_runtime::spawn_blocking(run).await;
    result.map_err(|e| e.to_string())?
}

/// Nothing that is kept in them can be half-done.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The copy of the Open Fixture Library. It is not in the cache folder, as it is needed offline.
fn copy(app: &AppHandle) -> Result<PathBuf, String> {
    let folder = app.path().app_data_dir().map_err(|e| e.to_string())?;
    Ok(folder.join("open-fixture-library.zip"))
}

fn load(copy: &Path, library: &Library) -> Result<Option<Arc<OflLibrary>>, String> {
    let mut ofl = lock(&library.ofl);
    if ofl.is_none() {
        let zip = match fs::read(copy) {
            Ok(zip) => zip,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(format!("Could not read the Open Fixture Library: {e}")),
        };
        let loaded = OflLibrary::new(zip).map_err(|e| {
            format!("The copy of the Open Fixture Library is damaged: {e}. Download it again")
        })?;
        *ofl = Some(Arc::new(loaded));
    }
    Ok(ofl.clone())
}

fn view(copy: &Path, library: &Library) -> Result<LibraryView, String> {
    let Some(ofl) = load(copy, library)? else {
        return Ok(LibraryView {
            fixtures: vec![],
            synced: None,
        });
    };
    let modified = fs::metadata(copy).and_then(|metadata| metadata.modified());
    let modified = modified
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok());
    Ok(LibraryView {
        fixtures: ofl.entries().to_vec(),
        synced: Some(modified.map_or(0, |time| time.as_millis() as u64)),
    })
}

/// Replaces the copy with a newer one. If that fails, the old one stays.
fn sync(copy: &Path, library: &Library, url: &str) -> Result<(), String> {
    let Ok(_syncing) = library.syncing.try_lock() else {
        return Err("It is being downloaded already".into());
    };
    let failed = |e: String| format!("Could not download the Open Fixture Library: {e}");
    let zip = download(url).map_err(|e| failed(e.to_string()))?;
    let loaded = OflLibrary::new(zip.clone()).map_err(failed)?;
    let save = || {
        if let Some(folder) = copy.parent() {
            fs::create_dir_all(folder)?;
        }
        // So that there is never half of one.
        let temporary = copy.with_extension("tmp");
        fs::write(&temporary, &zip)?;
        fs::rename(temporary, copy)
    };
    save().map_err(|e: io::Error| format!("Could not save the Open Fixture Library: {e}"))?;
    *lock(&library.ofl) = Some(Arc::new(loaded));
    Ok(())
}

fn download(url: &str) -> Result<Vec<u8>, ureq::Error> {
    let tls = TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier);
    let agent = Agent::config_builder()
        .tls_config(tls.build())
        .https_only(url.starts_with("https:"))
        .timeout_global(Some(TIMEOUT))
        .user_agent("Iridian");
    let agent = Agent::new_with_config(agent.build());
    let mut response = agent.get(url).call()?;
    response
        .body_mut()
        .with_config()
        .limit(MAX_DOWNLOAD)
        .read_to_vec()
}

fn project(state: &State) -> Result<PathBuf, String> {
    match &*state.open.lock().unwrap() {
        Some(open) => Ok(open.session.project().to_owned()),
        None => Err("No project is open".into()),
    }
}

/// Has a look at what adding something to the open project would do.
fn preview(state: &State, import: Result<Import, ImportError>) -> Result<PreviewView, String> {
    let import = import.map_err(|e| e.to_string())?;
    let preview = Preview::new(project(state)?, import)?;
    let view = preview.view();
    *lock(&state.library.preview) = Some(preview);
    Ok(view)
}

impl Preview {
    fn new(project: PathBuf, import: Import) -> Result<Self, String> {
        static LAST_ID: AtomicU64 = AtomicU64::new(0);
        Ok(Self {
            id: LAST_ID.fetch_add(1, Relaxed) + 1,
            plan: Plan::new(&project, &import).map_err(|e| e.to_string())?,
            project,
            import,
        })
    }

    /// Adds it to the project. Then, or if there was a conflict, it is another preview.
    fn add(&self) -> Result<(bool, Self), String> {
        let saved = self.plan.write(&self.project);
        let saved = saved.map_err(|e| format!("Could not save {}: {e}", self.plan.path))?;
        let next = Self::new(self.project.clone(), self.import.clone())?;
        Ok((saved == Saved::Conflict, next))
    }

    fn view(&self) -> PreviewView {
        let Self {
            id, import, plan, ..
        } = self;
        let definition = &import.definition;
        let modes = definition.modes.iter();
        let modes = modes.map(|(name, channels)| ModeView {
            name: name.clone(),
            channels: views(channels),
        });
        PreviewView {
            id: *id,
            name: definition.name.clone(),
            manufacturer: definition.manufacturer.clone(),
            export: code::export_name(&definition.name),
            path: plan.path.clone(),
            model: plan.model_path().map(Into::into),
            origin: import.origin.clone(),
            notes: import.notes.clone(),
            modes: modes.collect(),
            file: match (&plan.before, plan.overwrites()) {
                (_, true) => FileState::Different,
                (None, _) => FileState::New,
                (Some(_), false) => FileState::Same,
            },
            change: plan
                .before
                .clone()
                .filter(|before| *before != plan.after)
                .map(|before| Change {
                    before,
                    after: plan.after.clone(),
                }),
            replaces_model: plan.overwrites_model(),
        }
    }
}

fn views(channels: &[ChannelSpec]) -> Vec<ChannelView> {
    let coarse = |name: &str| {
        let mut channels = channels.iter();
        channels.find(|channel| channel.fine.as_deref() == Some(name))
    };
    let view = |channel: &ChannelSpec| {
        let coarse = coarse(&channel.name);
        let main = coarse.unwrap_or(channel);
        ChannelView {
            name: channel.name.clone(),
            attribute: main.attribute.map(|attribute| attribute.to_string()),
            fine: coarse.is_some(),
            cell: main.cell.map(|cell| cell + 1),
        }
    };
    channels.iter().map(view).collect()
}

/// What there is in the copy of the Open Fixture Library.
#[tauri::command]
pub async fn library(app: AppHandle) -> Result<LibraryView, String> {
    work(move || view(&copy(&app)?, &app.state::<State>().library)).await
}

/// Downloads the Open Fixture Library.
#[tauri::command]
pub async fn sync_library(app: AppHandle) -> Result<LibraryView, String> {
    work(move || {
        let (copy, state) = (copy(&app)?, app.state::<State>());
        sync(&copy, &state.library, ofl::URL)?;
        view(&copy, &state.library)
    })
    .await
}

#[tauri::command]
pub async fn preview_library_fixture(app: AppHandle, key: String) -> Result<PreviewView, String> {
    work(move || {
        let state = app.state::<State>();
        let ofl = load(&copy(&app)?, &state.library)?;
        let ofl = ofl.ok_or("The Open Fixture Library has not been downloaded")?;
        preview(&state, ofl.import(&key))
    })
    .await
}

/// Asks the user for a file. Nothing if they do not choose one.
#[tauri::command]
pub async fn choose_fixture_file(app: AppHandle) -> Result<Option<PreviewView>, String> {
    work(move || {
        let mut dialog = app
            .dialog()
            .file()
            .set_title("Import Fixture")
            .add_filter("Fixtures (GDTF, QLC+, OFL)", &["gdtf", "qxf", "json"]);
        if let Some(window) = app.get_webview_window("main") {
            dialog = dialog.set_parent(&window);
        }
        let Some(file) = dialog.blocking_pick_file() else {
            return Ok(None);
        };
        let file = file.into_path().map_err(|e| e.to_string())?;
        preview(&app.state::<State>(), Import::read(&file)).map(Some)
    })
    .await
}

/// For a file that was dropped onto the panel. The request is its content.
#[tauri::command]
pub async fn preview_fixture_file(
    app: AppHandle,
    request: ipc::Request<'_>,
) -> Result<PreviewView, String> {
    let ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("There is no file".into());
    };
    let extension = request.headers().get("extension");
    let extension = extension.and_then(|value| value.to_str().ok());
    let (bytes, extension) = (bytes.clone(), extension.unwrap_or_default().to_owned());
    work(move || {
        preview(
            &app.state::<State>(),
            Import::from_bytes(&extension, &bytes),
        )
    })
    .await
}

/// Adds what is being looked at to the project.
#[tauri::command]
pub async fn add_fixture(app: AppHandle, id: u64) -> Result<Added, String> {
    work(move || {
        let state = app.state::<State>();
        let mut current = lock(&state.library.preview);
        let preview = current.as_ref().filter(|preview| preview.id == id);
        let preview = preview.ok_or("Something else is being looked at")?;
        if project(&state)? != preview.project {
            return Err("Another project has been opened since".into());
        }
        let (conflict, next) = preview.add()?;
        let view = next.view();
        *current = Some(next);
        Ok(Added {
            conflict,
            preview: view,
        })
    })
    .await
}

#[cfg(test)]
mod tests {
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };

    use super::*;

    fn import(name: &str, model: &str) -> Import {
        let json = format!(
            r#"{{ "name": "{name}", "manufacturer": "Acme", "shape": "par", "physical": {{ {model} }},
            "modes": {{ "2ch": [
                {{ "name": "Pan", "attribute": "pan", "fine": "Pan fine", "cell": null }},
                {{ "name": "Pan fine" }}, {{ "name": "Odd" }}
            ] }} }}"#
        );
        Import::from_bytes("json", json.as_bytes()).unwrap()
    }

    #[test]
    fn adding_shows_what_it_would_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().canonicalize().unwrap();
        let preview = || Preview::new(project.clone(), import("Spot", "")).unwrap();
        let first = preview();
        let view = first.view();
        assert_eq!(view.file, FileState::New);
        assert_eq!(
            (&*view.path, &*view.export),
            ("fixtures/json/acme/spot.ts", "Spot")
        );
        let channel = |name: &str, attribute: Option<&str>, fine| ChannelView {
            name: name.into(),
            attribute: attribute.map(Into::into),
            fine,
            cell: None,
        };
        assert_eq!(
            view.modes[0].channels,
            [
                channel("Pan", Some("pan"), false),
                channel("Pan fine", Some("pan"), true),
                channel("Odd", None, false),
            ]
        );
        assert!(!dir.path().join("fixtures").exists());

        let (conflict, next) = first.add().unwrap();
        assert!(!conflict);
        assert_eq!(next.view().file, FileState::Same);
        assert!(next.view().change.is_none());

        // Whoever looks at it sees an edit, and one that comes in between is not lost.
        let file = project.join("fixtures/json/acme/spot.ts");
        fs::write(&file, "mine").unwrap();
        let (conflict, next) = next.add().unwrap();
        assert!(!conflict);
        assert_eq!(fs::read_to_string(&file).unwrap(), "mine");
        assert_eq!(next.view().file, FileState::Different);
        assert_eq!(next.view().change.unwrap().before, "mine");
        fs::write(&file, "later").unwrap();
        let (conflict, next) = next.add().unwrap();
        assert!(conflict);
        assert_eq!(fs::read_to_string(&file).unwrap(), "later");
        let (conflict, next) = next.add().unwrap();
        assert!(!conflict);
        assert_eq!(next.view().file, FileState::Same);
    }

    /// Answers a request, and says where.
    fn serve(answer: Vec<u8>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut [0; 4096]);
            let _ = stream.write_all(&answer);
        });
        url
    }

    /// With one fixture, uncompressed.
    fn zip() -> Vec<u8> {
        let name = b"acme/spot.json";
        let json = br#"{ "name": "Spot", "modes": [{ "name": "1ch", "channels": [null] }] }"#;
        let sizes = [json.len() as u32, json.len() as u32].map(u32::to_le_bytes);
        let common = [&[0; 16][..], &sizes.concat(), &[name.len() as u8, 0, 0, 0]].concat();
        let start = [b"PK\x03\x04", &common[2..], name, &json[..]].concat();
        let entry = [b"PK\x01\x02", &common[..], &[0; 14], name].concat();
        let length = (start.len() as u32).to_le_bytes();
        let end = [
            b"PK\x05\x06",
            &[0; 6][..],
            &[1, 0],
            &[0; 4],
            &length,
            &[0; 2],
        ]
        .concat();
        [start, entry, end].concat()
    }

    #[test]
    fn a_download_that_fails_keeps_the_old_copy() {
        let dir = tempfile::tempdir().unwrap();
        let copy = dir.path().join("new/ofl.zip");
        let library = Library::default();
        assert_eq!(view(&copy, &library).unwrap().synced, None);
        let ok = |body: &[u8]| {
            let head = format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\n\r\n", body.len());
            [head.as_bytes(), body].concat()
        };
        sync(&copy, &library, &serve(ok(&zip()))).unwrap();
        assert_eq!(view(&copy, &library).unwrap().fixtures[0].key, "acme/spot");

        let half = ok(&zip());
        let offline = {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            format!("http://{}/", listener.local_addr().unwrap())
        };
        for url in [
            serve(ok(b"<html>Please log in to the hotel's network</html>")),
            serve(b"HTTP/1.1 500 Oops\r\ncontent-length: 0\r\n\r\n".to_vec()),
            serve(half[..half.len() - 10].to_vec()),
            offline,
        ] {
            let error = sync(&copy, &library, &url).unwrap_err();
            assert!(error.starts_with("Could not download"), "{error}");
        }
        assert_eq!(fs::read(&copy).unwrap(), zip());
        // After starting again, too, and with a network or without.
        let library = Library::default();
        let view = view(&copy, &library).unwrap();
        assert_eq!(view.fixtures.len(), 1);
        assert!(view.synced.is_some());
        assert!(
            load(&copy, &library)
                .unwrap()
                .unwrap()
                .import("acme/spot")
                .is_ok()
        );

        fs::write(&copy, "damaged").unwrap();
        assert!(load(&copy, &Library::default()).is_err());
    }
}
