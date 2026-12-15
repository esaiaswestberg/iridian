//! Pictures of the 3D view for AI assistants (ADR-0027). The UI draws them, off screen, with the
//! same renderer as the stage panel, and sends them back as PNGs.

use std::{
    collections::HashMap,
    fmt::Write,
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering::SeqCst},
        mpsc::{self, Sender},
    },
    time::Duration,
};

use iridian_core::{ShowGraph, playback::Moment};
use iridian_mcp::{Camera, Render, Span, SpanRequest};
use iridian_show::Sent;
use serde::Serialize;
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager, ipc::Request};

use crate::{inspect::Preview, scene::SceneView, state::State, visual};

/// How long the UI may take to draw. The first time, it may have to load models.
const TIMEOUT: Duration = Duration::from_secs(20);
/// The most pictures in one.
const MOST_TILES: usize = 24;

/// The PNG, or why there is none.
type Drawn = Result<Vec<u8>, String>;

/// Pictures that the UI is drawing, by their ids.
#[derive(Default)]
pub struct Renders {
    next: AtomicU64,
    waiting: Mutex<HashMap<u64, Sender<Drawn>>>,
}

/// What the UI is asked to draw.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct RenderRequest {
    id: u64,
    scene: SceneView,
    /// A preset, a saved camera, or where it is.
    camera: Value,
    /// Of each picture, in pixels.
    width: u32,
    height: u32,
    /// What the lights do in each picture, as frames of the stage view, with what to write on it.
    tiles: Vec<Tile>,
    columns: usize,
}

#[derive(Clone, Serialize)]
struct Tile {
    lights: Vec<f32>,
    label: Option<String>,
}

fn camera(camera: &Camera) -> Value {
    match camera {
        Camera::Named(name) => json!({ "name": name }),
        Camera::At {
            position,
            target,
            fov,
        } => json!({ "position": position, "target": target, "fov": fov }),
    }
}

/// Has the UI draw, and waits for the PNG.
fn draw(
    app: &AppHandle,
    scene: SceneView,
    camera: &Camera,
    (width, height): (u32, u32),
    tiles: Vec<Tile>,
) -> Drawn {
    let renders = app.state::<Renders>();
    let id = renders.next.fetch_add(1, SeqCst);
    let (tx, rx) = mpsc::channel();
    renders.waiting.lock().unwrap().insert(id, tx);
    let columns = (tiles.len() as f64).sqrt().ceil() as usize;
    let request = RenderRequest {
        id,
        scene,
        camera: self::camera(camera),
        width,
        height,
        tiles,
        columns: columns.max(1),
    };
    let sent = app
        .get_webview_window("main")
        .ok_or_else(|| "Iridian's window is not open".to_owned())
        .and_then(|window| window.emit("render", request).map_err(|e| e.to_string()));
    let result = sent.and_then(|()| {
        rx.recv_timeout(TIMEOUT)
            .map_err(|_| "Iridian's window did not draw the picture in time".to_owned())?
    });
    renders.waiting.lock().unwrap().remove(&id);
    result
}

/// A picture of the show now, or offline at a time.
pub fn render(app: &AppHandle, render: Render) -> Result<Vec<u8>, String> {
    let size = (render.width, render.height);
    let Some(at) = &render.at else {
        let (show, sent) = live(app)?;
        let tile = Tile {
            lights: visual::pack(&show, &sent),
            label: None,
        };
        return draw(
            app,
            SceneView::from(&*show),
            &render.camera,
            size,
            vec![tile],
        );
    };
    let (mut preview, position) = start(app, at)?;
    preview.play_until(position)?;
    let (show, sent) = (preview.run.show().clone(), preview.run.sent());
    let tile = Tile {
        lights: visual::pack(&show, &sent),
        label: Some(clock(position)),
    };
    draw(
        app,
        SceneView::from(&*show),
        &render.camera,
        size,
        vec![tile],
    )
}

/// Pictures of a section, worked out offline, and what runs at each of their times.
pub fn render_span(app: &AppHandle, span: SpanRequest) -> Result<Span, String> {
    let (mut preview, from) = start(app, &span.from)?;
    let to = crate::inspect::time(&span.to, preview.run.show())?;
    if to <= from {
        return Err("The end of the section must be after its start".into());
    }
    let count = ((to - from) / span.every).floor() as usize + 1;
    if count > MOST_TILES {
        return Err(format!(
            "That would be {count} pictures, and there can be at most {MOST_TILES}. Make every longer, or the section shorter"
        ));
    }
    let mut tiles = Vec::new();
    let mut summary = String::new();
    for i in 0..count {
        let time = from + i as f64 * span.every;
        preview.play_until(time)?;
        let (show, sent) = (preview.run.show().clone(), preview.run.sent());
        tiles.push(Tile {
            lights: visual::pack(&show, &sent),
            label: Some(clock(time)),
        });
        let _ = writeln!(summary, "{}: {}", clock(time), runs(&preview.run.moment()));
    }
    let errors = preview.errors.lock().unwrap().clone();
    if !errors.is_empty() {
        let _ = writeln!(summary, "The code logged errors:\n{}", errors.join("\n"));
    }
    summary.push_str("Worked out offline from the code on disk, as if the transport had been sent to the start and played from there, with controls as they are now. Nothing was sent.");
    let scene = SceneView::from(&**preview.run.show());
    let image = draw(app, scene, &span.camera, (span.width, span.height), tiles)?;
    Ok(Span { image, summary })
}

fn live(app: &AppHandle) -> Result<(std::sync::Arc<ShowGraph>, std::sync::Arc<Sent>), String> {
    let state = app.state::<State>();
    let open = state.open.lock().unwrap();
    let open = open.as_ref().ok_or("No project is open")?;
    Ok(open.session.sent())
}

fn start(app: &AppHandle, at: &Value) -> Result<(Preview, f64), String> {
    let (project, kept, moment) = {
        let state = app.state::<State>();
        let open = state.open.lock().unwrap();
        let session = &open.as_ref().ok_or("No project is open")?.session;
        (
            session.project().to_owned(),
            session.kept_values(),
            session.playback(),
        )
    };
    Preview::start(&project, kept, &moment, at)
}

/// A time as minutes and seconds, to the tenth.
fn clock(seconds: f64) -> String {
    let tenths = (seconds * 10.0).round() as u64;
    format!("{}:{:02}.{}", tenths / 600, tenths / 10 % 60, tenths % 10)
}

/// Where cue stacks are and what effects run.
fn runs(moment: &Moment) -> String {
    let mut parts = Vec::new();
    for stack in &moment.playback.stacks {
        if let Some(cue) = &stack.current {
            let fading = match stack.progress < 1.0 {
                true => format!(", fading {:.0}%", stack.progress * 100.0),
                false => String::new(),
            };
            parts.push(format!("{} at {cue}{fading}", stack.name));
        }
    }
    let effects = moment.playback.effects.iter();
    let effects: Vec<_> = effects
        .filter(|effect| !effect.hidden && effect.running)
        .map(|effect| effect.name.to_string())
        .collect();
    if !effects.is_empty() {
        parts.push(format!("effects {}", effects.join(", ")));
    }
    match parts.is_empty() {
        true => "nothing runs".into(),
        false => parts.join("; "),
    }
}

/// The UI has drawn a picture. The body is the PNG, with the id in a header; or, with an error
/// header, the error.
#[tauri::command]
pub fn rendered(renders: tauri::State<Renders>, request: Request) {
    let header = |name: &str| {
        let value = request.headers().get(name)?;
        value.to_str().ok().map(str::to_owned)
    };
    let Some(id) = header("render-id").and_then(|id| id.parse().ok()) else {
        return;
    };
    let tauri::ipc::InvokeBody::Raw(body) = request.body() else {
        return;
    };
    let result = match header("render-error") {
        Some(_) => Err(String::from_utf8_lossy(body).into_owned()),
        None => Ok(body.clone()),
    };
    if let Some(waiting) = renders.waiting.lock().unwrap().remove(&id) {
        let _ = waiting.send(result);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_short() {
        assert_eq!(clock(0.0), "0:00.0");
        assert_eq!(clock(83.46), "1:23.5");
        assert_eq!(clock(600.0), "10:00.0");
    }
}
