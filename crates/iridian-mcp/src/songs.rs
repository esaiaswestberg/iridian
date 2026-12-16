//! Songs and their analyses, as the tools give them: small enough to read, for the part asked about.

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::Duration,
};

use iridian_core::analysis::{self, Analysis, BarLine};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::files::ProjectPath;

/// What can be asked for. `beats` are left out unless they are asked for, as bars say the same.
pub const FEATURES: [&str; 6] = ["tempo", "bars", "sections", "levels", "hits", "beats"];

/// The most values of a level that are given, over the part asked about.
const MAX_LEVEL_VALUES: f64 = 400.0;

/// The extensions of audio that Iridian plays.
pub const AUDIO: [&str; 8] = ["wav", "flac", "mp3", "ogg", "m4a", "aac", "aif", "aiff"];

/// The largest audio file that is imported.
const MAX_AUDIO_BYTES: u64 = 1 << 30;

/// A time in a song: seconds from its start, or the start of a bar.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum SongTime {
    Seconds(f64),
    Bar { bar: f64 },
}

impl SongTime {
    pub fn seconds(&self, analysis: &Analysis) -> Result<f64, String> {
        match self {
            Self::Seconds(seconds) => Ok(*seconds),
            Self::Bar { bar } => analysis
                .bar_time(*bar, 1.0)
                .ok_or_else(|| "It has no tempo, so it has no bars".into()),
        }
    }
}

/// The song and the path of its analysis, from either.
pub fn song_and_analysis(file: &ProjectPath) -> (String, String) {
    let path = file.as_str();
    match path.strip_suffix(".analysis.json") {
        // The song's extension is not known from its analysis.
        Some(stem) => (stem.to_owned(), path.to_owned()),
        None => (path.to_owned(), analysis::path_for(path)),
    }
}

/// The song of an analysis, if there is one: the audio with the same name.
pub fn find_song(project: &Path, stem: &str) -> Option<String> {
    AUDIO
        .iter()
        .map(|extension| format!("{stem}.{extension}"))
        .find(|song| project.join(song).is_file())
}

/// Reads and checks an analysis of the project.
pub fn read(project: &Path, path: &str) -> Result<Analysis, String> {
    let text = match fs::read_to_string(project.join(path)) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(format!(
                "There is no analysis {path}. Make one with analyze_audio"
            ));
        }
        Err(e) => return Err(format!("{path} could not be read: {e}")),
    };
    let analysis: Analysis =
        serde_json::from_str(&text).map_err(|e| format!("{path} is not an analysis: {e}"))?;
    analysis.check().map_err(|e| format!("{path}: {e}"))?;
    Ok(analysis)
}

/// Whether the song changed since it was analysed. Nothing if that is not known.
pub fn stale(project: &Path, song: &str, analysis: &Analysis) -> Option<bool> {
    let was = analysis.audio.as_ref()?;
    let now = analysis::fingerprint(&project.join(song)).ok()?;
    Some(now != *was)
}

/// What get_analysis gives: the features asked for, between `from` and `to`, in seconds of the song.
pub fn report(
    analysis: &Analysis,
    from: Option<f64>,
    to: Option<f64>,
    features: &[String],
) -> Result<Map<String, Value>, String> {
    for feature in features {
        if !FEATURES.contains(&feature.as_str()) {
            return Err(format!(
                "There is no feature '{feature}'. There are {}",
                FEATURES.join(", ")
            ));
        }
    }
    let wanted = |name: &str| {
        if features.is_empty() {
            name != "beats"
        } else {
            features.iter().any(|f| f == name)
        }
    };
    let end = analysis.end().unwrap_or_else(|| {
        let last = analysis.tempo.last().map_or(0.0, |segment| segment.at);
        last + 60.0
    });
    let from = from.unwrap_or(0.0).max(0.0);
    let to = to.unwrap_or(end).min(end);
    if to <= from {
        return Err(format!(
            "from ({from:.3} s) must be before to ({to:.3} s), and before the end of the song ({end:.3} s)"
        ));
    }
    let within = |time: f64| (from - 1e-6..to).contains(&time);
    let bars = analysis.bars(end);
    let mut out = Map::new();
    out.insert("from".into(), json!(round(from)));
    out.insert("to".into(), json!(round(to)));
    if wanted("tempo") {
        out.insert(
            "tempo".into(),
            serde_json::to_value(&analysis.tempo).unwrap_or_default(),
        );
    }
    if wanted("bars") {
        let shown: Vec<Value> = bars
            .iter()
            .filter(|line| within(line.time))
            .map(|line| json!([line.bar, round(line.time)]))
            .collect();
        out.insert("bars".into(), json!(shown));
    }
    if wanted("sections") {
        let sections: Vec<Value> = analysis
            .sections()
            .iter()
            .filter(|placed| placed.start < to && placed.end.is_none_or(|end| end > from))
            .map(|placed| {
                let mut section = Map::new();
                section.insert("label".into(), json!(placed.label()));
                if let Some(name) = &placed.section.name {
                    section.insert("name".into(), json!(name));
                }
                if let Some(kind) = placed.section.kind {
                    section.insert("kind".into(), json!(kind.name()));
                }
                if let Some(confidence) = placed.section.confidence {
                    section.insert("confidence".into(), json!(confidence));
                }
                section.insert("start".into(), json!(round(placed.start)));
                if let Some(end) = placed.end {
                    section.insert("end".into(), json!(round(end)));
                }
                if let Some(bar) = placed.section.bar.or_else(|| bar_at(&bars, placed.start)) {
                    section.insert("bar".into(), json!(bar));
                }
                Value::Object(section)
            })
            .collect();
        out.insert("sections".into(), json!(sections));
    }
    if wanted("levels")
        && let Some(levels) = &analysis.levels
    {
        let rate = (MAX_LEVEL_VALUES / (to - from)).min(levels.rate);
        // Each value is the mean of those it stands for.
        let curves: Map<String, Value> = levels
            .curves
            .iter()
            .map(|(name, curve)| {
                let values = curve.values();
                let count = ((to - from) * rate).floor() as usize;
                let shown: Vec<Value> = (0..count)
                    .map(|i| {
                        let start = from + i as f64 / rate;
                        let first = (start * levels.rate) as usize;
                        let last = (((start + 1.0 / rate) * levels.rate) as usize).max(first + 1);
                        let part = &values[first.min(values.len())..last.min(values.len())];
                        let mean = part.iter().map(|v| f64::from(*v)).sum::<f64>()
                            / part.len().max(1) as f64;
                        json!((mean * 100.0).round() / 100.0)
                    })
                    .collect();
                (name.clone(), json!(shown))
            })
            .collect();
        out.insert(
            "levels".into(),
            json!({ "rate": round(rate), "curves": curves }),
        );
    }
    if wanted("hits") {
        let hits: Map<String, Value> = analysis
            .hits
            .iter()
            .map(|(name, times)| {
                let shown: Vec<f64> = times
                    .iter()
                    .copied()
                    .filter(|t| within(*t))
                    .map(round)
                    .collect();
                (name.clone(), json!(shown))
            })
            .collect();
        out.insert("hits".into(), json!(hits));
    }
    if wanted("beats") {
        let beats: Vec<f64> = analysis
            .beats
            .iter()
            .copied()
            .filter(|t| within(*t))
            .map(round)
            .collect();
        out.insert("beats".into(), json!(beats));
    }
    Ok(out)
}

/// The bar that starts at a time, if one does.
fn bar_at(bars: &[BarLine], time: f64) -> Option<f64> {
    let line = bars.iter().find(|line| (line.time - time).abs() < 0.05)?;
    Some(line.bar as f64)
}

/// To a millisecond.
fn round(time: f64) -> f64 {
    (time * 1000.0).round() / 1000.0
}

/// What was found, in a few lines, for analyze_audio.
pub fn summary(analysis: &Analysis) -> String {
    let mut text = String::new();
    let tempo: Vec<String> = analysis
        .tempo
        .iter()
        .map(|segment| {
            format!(
                "{} BPM from bar {} at {:.3} s",
                segment.bpm, segment.bar, segment.at
            )
        })
        .collect();
    match tempo.is_empty() {
        true => text.push_str("No tempo was found.\n"),
        false => text.push_str(&format!("Tempo: {}.\n", tempo.join("; then "))),
    }
    if let Some(end) = analysis.end() {
        let bars = analysis.bars(end);
        if let (Some(first), Some(last)) = (bars.first(), bars.last()) {
            text.push_str(&format!(
                "Bars {} to {}, over {end:.1} s.\n",
                first.bar, last.bar
            ));
        }
    }
    let end = analysis.end().unwrap_or(f64::MAX);
    let bars = analysis.bars(end.min(1e6));
    let sections: Vec<String> = analysis
        .sections()
        .iter()
        .map(|placed| {
            let bar = placed.section.bar.or_else(|| bar_at(&bars, placed.start));
            let at = match bar {
                Some(bar) => format!("bar {bar}"),
                None => format!("{:.2} s", placed.start),
            };
            match placed.section.confidence {
                Some(confidence) => format!("{} at {at} ({confidence})", placed.label()),
                None => format!("{} at {at}", placed.label()),
            }
        })
        .collect();
    if !sections.is_empty() {
        text.push_str(&format!("Sections: {}.\n", sections.join(", ")));
    }
    let hits: Vec<String> = analysis
        .hits
        .iter()
        .map(|(name, times)| format!("{} {name}", times.len()))
        .collect();
    if !hits.is_empty() {
        text.push_str(&format!("Hits: {}.\n", hits.join(", ")));
    }
    if let Some(levels) = &analysis.levels {
        let names: Vec<&str> = levels.curves.keys().map(String::as_str).collect();
        text.push_str(&format!("Levels: {}.\n", names.join(", ")));
    }
    text
}

#[derive(Deserialize, JsonSchema)]
pub struct ImportAudio {
    /// An absolute path of an audio file on this Mac, or an http or https URL to download it from.
    pub source: String,
    /// Where it goes in the project, such as `assets/song.wav`. `assets/` and its own name if left
    /// out.
    pub to: Option<String>,
}

/// Where an imported file goes in the project, checked: audio, and not there yet.
pub fn destination(project: &Path, source: &str, to: Option<&str>) -> Result<ProjectPath, String> {
    let to = match to {
        Some(to) => to.to_owned(),
        None => {
            let without_query = source.split(['?', '#']).next().unwrap_or(source);
            let name = without_query.rsplit('/').next().unwrap_or_default();
            let name = percent_decoded(name);
            if name.is_empty() {
                return Err(format!(
                    "The name of the file is not known from '{source}'. Say where it goes with to"
                ));
            }
            format!("assets/{name}")
        }
    };
    let file = ProjectPath::parse(&to)?;
    file.check_writable()?;
    let extension = file
        .as_str()
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase());
    if !extension.is_some_and(|e| AUDIO.contains(&e.as_str())) {
        return Err(format!(
            "{file} is not audio that Iridian plays: it would end in .{}",
            AUDIO.join(", .")
        ));
    }
    if project.join(file.as_str()).exists() {
        return Err(format!(
            "There is a file {file} already. Choose another name with to"
        ));
    }
    Ok(file)
}

fn percent_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        match (
            bytes[i],
            bytes.get(i + 1).and_then(|b| hex(*b)),
            bytes.get(i + 2).and_then(|b| hex(*b)),
        ) {
            (b'%', Some(high), Some(low)) => {
                out.push((high * 16 + low) as u8);
                i += 3;
            }
            (byte, ..) => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Where a new file of the project is written: its folder is made, and must be inside the project.
fn place(project: &Path, file: &ProjectPath) -> Result<PathBuf, String> {
    let path = project.join(file.as_str());
    let folder = path.parent().unwrap_or(project);
    fs::create_dir_all(folder)
        .map_err(|e| format!("The folder of {file} could not be made: {e}"))?;
    let inside = match (folder.canonicalize(), project.canonicalize()) {
        (Ok(folder), Ok(project)) => folder.starts_with(project),
        _ => false,
    };
    if !inside {
        return Err(format!("{file} is not inside the project"));
    }
    Ok(path)
}

/// Copies a file of this Mac into the project. Returns its size.
pub fn copy(project: &Path, source: &str, file: &ProjectPath) -> Result<u64, String> {
    let from = Path::new(source);
    if !from.is_absolute() {
        return Err(format!(
            "'{source}' is not an absolute path or an http or https URL"
        ));
    }
    let metadata = fs::metadata(from).map_err(|e| format!("'{source}' could not be read: {e}"))?;
    if !metadata.is_file() {
        return Err(format!("'{source}' is not a file"));
    }
    if metadata.len() > MAX_AUDIO_BYTES {
        return Err(format!("'{source}' is larger than 1 GB"));
    }
    let to = place(project, file)?;
    let partial = to.with_extension("partial");
    fs::copy(from, &partial)
        .and_then(|_| fs::rename(&partial, &to))
        .map_err(|e| {
            let _ = fs::remove_file(&partial);
            format!("'{source}' could not be copied to {file}: {e}")
        })?;
    Ok(metadata.len())
}

/// Downloads a file into the project. Returns its size.
pub async fn download(project: &Path, url: &str, file: &ProjectPath) -> Result<u64, String> {
    crate::bridge::install_crypto();
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(600))
        .build()
        .map_err(|e| e.to_string())?;
    let mut response = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("{url} could not be downloaded: {e}"))?;
    if !response.status().is_success() {
        return Err(format!(
            "{url} could not be downloaded: {}",
            response.status()
        ));
    }
    if response
        .content_length()
        .is_some_and(|n| n > MAX_AUDIO_BYTES)
    {
        return Err(format!("{url} is larger than 1 GB"));
    }
    let to = place(project, file)?;
    let partial = to.with_extension("partial");
    let result = async {
        let mut out = fs::File::create(&partial).map_err(|e| e.to_string())?;
        let mut size = 0u64;
        while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
            size += chunk.len() as u64;
            if size > MAX_AUDIO_BYTES {
                return Err("it is larger than 1 GB".to_string());
            }
            out.write_all(&chunk).map_err(|e| e.to_string())?;
        }
        out.flush().map_err(|e| e.to_string())?;
        fs::rename(&partial, &to).map_err(|e| e.to_string())?;
        Ok(size)
    }
    .await;
    result.map_err(|e| {
        let _ = fs::remove_file(&partial);
        format!("{url} could not be downloaded: {e}")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn analysis() -> Analysis {
        let analysis = r#"{
            "version": 1,
            "duration": 16,
            "tempo": [{ "at": 0, "bpm": 120, "bar": 1 }],
            "sections": [
                { "bar": 1, "kind": "intro", "confidence": 0.5 },
                { "bar": 5, "kind": "chorus", "name": "Hook" }
            ],
            "levels": { "rate": 2, "curves": { "mix": "0000000000000000______________________________" } },
            "hits": { "kick": [0, 0.5, 8, 8.5, 12] },
            "beats": [0, 0.5, 1]
        }"#;
        serde_json::from_str(analysis).unwrap()
    }

    #[test]
    fn a_part_of_a_song_is_given() {
        let analysis = analysis();
        let from = SongTime::Bar { bar: 5.0 }.seconds(&analysis).unwrap();
        let found = report(&analysis, Some(from), Some(12.0), &[]).unwrap();
        assert_eq!(found["from"], 8.0);
        assert_eq!(found["bars"], json!([[5, 8.0], [6, 10.0]]));
        assert_eq!(found["sections"][0]["label"], "Hook (chorus)");
        assert_eq!(found["sections"][0]["bar"], 5.0);
        assert_eq!(found["hits"]["kick"], json!([8.0, 8.5]));
        assert_eq!(found["levels"]["curves"]["mix"][0], 1.0);
        assert!(found.get("beats").is_none(), "beats only when asked for");
        let only = report(&analysis, None, None, &["beats".into()]).unwrap();
        assert_eq!(only["beats"], json!([0.0, 0.5, 1.0]));
        assert!(only.get("sections").is_none());
        assert!(report(&analysis, None, None, &["drums".into()]).is_err());
        assert!(report(&analysis, Some(12.0), Some(8.0), &[]).is_err());
    }

    #[test]
    fn levels_are_few_over_a_whole_song() {
        let mut analysis = analysis();
        analysis.duration = Some(4000.0);
        let found = report(&analysis, None, None, &["levels".into()]).unwrap();
        let values = found["levels"]["curves"]["mix"].as_array().unwrap().len();
        assert!(values <= 400, "{values}");
    }

    #[test]
    fn the_summary_says_what_was_found() {
        let text = summary(&analysis());
        assert!(
            text.contains("Tempo: 120 BPM from bar 1 at 0.000 s."),
            "{text}"
        );
        assert!(text.contains("Bars 1 to 8"), "{text}");
        assert!(
            text.contains("intro at bar 1 (0.5), Hook (chorus) at bar 5"),
            "{text}"
        );
        assert!(text.contains("Hits: 5 kick."), "{text}");
    }

    #[test]
    fn imported_audio_goes_in_assets() {
        let dir = tempfile::tempdir().unwrap();
        let file = destination(dir.path(), "https://x.test/a/My%20Song.mp3?dl=1", None).unwrap();
        assert_eq!(file.as_str(), "assets/My Song.mp3");
        assert!(destination(dir.path(), "/Users/me/notes.txt", None).is_err());
        assert!(destination(dir.path(), "/a/b.wav", Some("../b.wav")).is_err());
        assert!(destination(dir.path(), "/a/b.wav", Some(".git/b.wav")).is_err());
        let source = dir.path().join("song.wav");
        fs::write(&source, b"RIFF").unwrap();
        let file = destination(dir.path(), source.to_str().unwrap(), None).unwrap();
        assert_eq!(
            copy(dir.path(), source.to_str().unwrap(), &file).unwrap(),
            4
        );
        assert!(dir.path().join("assets/song.wav").is_file());
        assert!(destination(dir.path(), source.to_str().unwrap(), None).is_err());
        assert!(copy(dir.path(), "song.wav", &file).is_err());
    }

    #[test]
    fn a_song_or_its_analysis_can_be_named() {
        let song = ProjectPath::parse("assets/a.wav").unwrap();
        assert_eq!(
            song_and_analysis(&song),
            ("assets/a.wav".into(), "assets/a.analysis.json".into())
        );
        let analysis = ProjectPath::parse("assets/a.analysis.json").unwrap();
        assert_eq!(song_and_analysis(&analysis).1, "assets/a.analysis.json");
    }
}
