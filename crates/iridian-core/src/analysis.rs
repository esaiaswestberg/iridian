//! What is known of a song: where its bars and sections are, how loud it is, and when there are hits.
//!
//! It is in a file next to the audio, `<name>.analysis.json`, in the format of
//! packages/sdk/analysis.schema.json. Times in it are in seconds from the start of the audio.

use std::{collections::BTreeMap, path::Path};

use serde::{Deserialize, Serialize, de::IgnoredAny};

/// The version of the format that this reads.
pub const VERSION: u32 = 1;

/// One value per character, from 0 to 63: those of `levels` that are text.
pub const ALPHABET: &str = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz-_";

const SLOWEST: f64 = 1.0;
const FASTEST: f64 = 999.0;

/// The path of the analysis of an audio file, both from the project: the same with `.analysis.json` for
/// its extension.
pub fn path_for(audio: &str) -> String {
    let name_start = audio.rfind('/').map_or(0, |slash| slash + 1);
    let stem = match audio[name_start..].rfind('.') {
        Some(dot) if dot > 0 => &audio[..name_start + dot],
        _ => audio,
    };
    format!("{stem}.analysis.json")
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Analysis {
    #[serde(rename = "$schema", default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    pub version: u32,
    /// How long the audio is, in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
    /// What made it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<Provider>,
    /// The audio it was made from, to tell when that changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio: Option<AudioFile>,
    /// Parts of the song with a steady tempo, each with the number of its first bar. An edit that cuts
    /// a bar short starts a new one.
    #[serde(default)]
    pub tempo: Vec<TempoSegment>,
    /// Where beats were heard, if they were looked for.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub beats: Vec<f64>,
    /// Where the first beats of bars were heard, if they were looked for.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub downbeats: Vec<f64>,
    /// In order. Each lasts until the next, and the last until the end.
    #[serde(default)]
    pub sections: Vec<Section>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub levels: Option<Levels>,
    /// Times of hits, by what they are hits of, such as `kick`.
    #[serde(default)]
    pub hits: BTreeMap<String, Vec<f64>>,
    /// Keys that this does not know, which must start with `x-`.
    #[serde(flatten, skip_serializing)]
    pub other: BTreeMap<String, IgnoredAny>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Provider {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

/// How an audio file is now. Hashing a whole file takes a moment, so what was found is kept for as
/// long as the file's size and time of change stay the same.
pub fn fingerprint(path: &Path) -> std::io::Result<AudioFile> {
    use std::{
        io::Read,
        sync::{Mutex, OnceLock},
        time::SystemTime,
    };

    use sha2::{Digest, Sha256};

    type Known = Vec<(std::path::PathBuf, u64, SystemTime, AudioFile)>;
    static KNOWN: OnceLock<Mutex<Known>> = OnceLock::new();
    let metadata = std::fs::metadata(path)?;
    let (bytes, modified) = (metadata.len(), metadata.modified()?);
    let known = KNOWN.get_or_init(Mutex::default);
    let found = known
        .lock()
        .expect("not poisoned")
        .iter()
        .find_map(|(p, b, m, audio)| {
            (p == path && *b == bytes && *m == modified).then(|| audio.clone())
        });
    if let Some(audio) = found {
        return Ok(audio);
    }
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; 1 << 20];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let sha256 = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let audio = AudioFile { bytes, sha256 };
    let mut known = known.lock().expect("not poisoned");
    known.retain(|(p, ..)| p != path);
    if known.len() >= 64 {
        known.remove(0);
    }
    known.push((path.to_owned(), bytes, modified, audio.clone()));
    Ok(audio)
}

/// An audio file, as it was.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AudioFile {
    pub bytes: u64,
    /// Of all of it, in lowercase hexadecimal.
    pub sha256: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TempoSegment {
    /// Where its first bar starts.
    pub at: f64,
    pub bpm: f64,
    /// The number of its first bar.
    pub bar: i64,
    #[serde(default = "four")]
    pub beats_per_bar: u32,
}

const fn four() -> u32 {
    4
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Section {
    /// Where it starts, in seconds. Either this or `bar`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<f64>,
    /// The bar it starts at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bar: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<SectionKind>,
    /// Such as `Verse 2` or `Rap`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// How sure what made it is of the kind, from 0 to 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f64>,
}

/// What a section of a song is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SectionKind {
    Intro,
    Verse,
    PreChorus,
    Chorus,
    Bridge,
    Build,
    Drop,
    Breakdown,
    Outro,
}

impl SectionKind {
    pub const ALL: [Self; 9] = [
        Self::Intro,
        Self::Verse,
        Self::PreChorus,
        Self::Chorus,
        Self::Bridge,
        Self::Build,
        Self::Drop,
        Self::Breakdown,
        Self::Outro,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Intro => "intro",
            Self::Verse => "verse",
            Self::PreChorus => "pre-chorus",
            Self::Chorus => "chorus",
            Self::Bridge => "bridge",
            Self::Build => "build",
            Self::Drop => "drop",
            Self::Breakdown => "breakdown",
            Self::Outro => "outro",
        }
    }

    fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }
}

/// How loud parts of the song are, from 0 to 1.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Levels {
    /// Values per second.
    pub rate: f64,
    /// By name, such as `mix`, `vocals` or `low`.
    pub curves: BTreeMap<String, Curve>,
}

/// Values from 0 to 1, either as numbers or as one character of [`ALPHABET`] each.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(untagged)]
pub enum Curve {
    Text(String),
    Values(Vec<f64>),
}

impl Curve {
    /// As text, one character a value. Values are clamped to 0 to 1.
    pub fn encode(values: &[f64]) -> Self {
        let alphabet = ALPHABET.as_bytes();
        let character = |v: &f64| alphabet[(v.clamp(0.0, 1.0) * 63.0).round() as usize] as char;
        Self::Text(values.iter().map(character).collect())
    }

    pub fn values(&self) -> Vec<f32> {
        match self {
            Self::Text(text) => text
                .bytes()
                .map(|c| ALPHABET.bytes().position(|a| a == c).unwrap_or(0) as f32 / 63.0)
                .collect(),
            Self::Values(values) => values.iter().map(|v| *v as f32).collect(),
        }
    }
}

/// A section, where it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed<'a> {
    pub section: &'a Section,
    /// In seconds.
    pub start: f64,
    /// Nothing for the last, if the duration is not known.
    pub end: Option<f64>,
}

impl Placed<'_> {
    /// Such as `chorus 2 (Hook)`.
    pub fn label(&self) -> String {
        match (&self.section.name, self.section.kind) {
            (Some(name), Some(kind)) if !name.eq_ignore_ascii_case(kind.name()) => {
                format!("{name} ({})", kind.name())
            }
            (Some(name), _) => name.clone(),
            (None, Some(kind)) => kind.name().into(),
            (None, None) => "?".into(),
        }
    }
}

/// A bar, where it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BarLine {
    pub bar: i64,
    /// In seconds.
    pub time: f64,
}

impl Analysis {
    /// Says what is wrong, if anything. Each message stands on its own, such as `sections[2] has
    /// neither a kind nor a name`.
    pub fn check(&self) -> Result<(), String> {
        if self.version > VERSION {
            return Err(format!(
                "It is in version {} of the format, which this version of Iridian does not know. Update Iridian",
                self.version
            ));
        }
        if self.version != VERSION {
            return Err(format!(
                "There is no version {} of the format",
                self.version
            ));
        }
        if let Some(key) = self.other.keys().find(|key| !key.starts_with("x-")) {
            return Err(format!(
                "There is no '{key}' in the format. Keys of your own must start with 'x-'"
            ));
        }
        if let Some(duration) = self.duration
            && !(duration.is_finite() && duration > 0.0)
        {
            return Err(format!("duration must be more than 0, not {duration}"));
        }
        let mut previous: Option<&TempoSegment> = None;
        for (i, segment) in self.tempo.iter().enumerate() {
            let at = format!("tempo[{i}]");
            if !segment.at.is_finite() {
                return Err(format!("{at}.at must be a time in seconds"));
            }
            if !(SLOWEST..=FASTEST).contains(&segment.bpm) {
                return Err(format!(
                    "{at}.bpm must be from {SLOWEST} to {FASTEST}, not {}",
                    segment.bpm
                ));
            }
            if !(1..=32).contains(&segment.beats_per_bar) {
                return Err(format!(
                    "{at}.beatsPerBar must be from 1 to 32, not {}",
                    segment.beats_per_bar
                ));
            }
            if let Some(previous) = previous {
                if segment.at <= previous.at {
                    return Err(format!("{at} must start after the one before it"));
                }
                if segment.bar <= previous.bar {
                    return Err(format!(
                        "{at}.bar must be after the bar of the one before it, {}",
                        previous.bar
                    ));
                }
            }
            previous = Some(segment);
        }
        for (name, times) in [("beats", &self.beats), ("downbeats", &self.downbeats)] {
            check_times(name, times)?;
        }
        let mut last_start = f64::NEG_INFINITY;
        for (i, section) in self.sections.iter().enumerate() {
            let at = format!("sections[{i}]");
            if section.kind.is_none() && section.name.as_deref().is_none_or(str::is_empty) {
                return Err(format!("{at} has neither a kind nor a name"));
            }
            if let Some(confidence) = section.confidence
                && !(0.0..=1.0).contains(&confidence)
            {
                return Err(format!(
                    "{at}.confidence must be from 0 to 1, not {confidence}"
                ));
            }
            let start = match (section.at, section.bar) {
                (Some(_), Some(_)) => {
                    return Err(format!("{at} has both 'at' and 'bar': give one"));
                }
                (None, None) => return Err(format!("{at} needs 'at' or 'bar'")),
                (Some(time), None) if time.is_finite() => time,
                (Some(_), None) => return Err(format!("{at}.at must be a time in seconds")),
                (None, Some(bar)) => self.bar_time(bar, 1.0).ok_or_else(|| {
                    format!("{at} starts at a bar, so the analysis needs a tempo")
                })?,
            };
            if start <= last_start {
                return Err(format!("{at} must start after the section before it"));
            }
            last_start = start;
        }
        if let Some(levels) = &self.levels {
            if !(levels.rate.is_finite() && levels.rate > 0.0) {
                return Err(format!(
                    "levels.rate must be more than 0, not {}",
                    levels.rate
                ));
            }
            for (name, curve) in &levels.curves {
                match curve {
                    Curve::Text(text) => {
                        if let Some(c) = text.chars().find(|c| !ALPHABET.contains(*c)) {
                            return Err(format!(
                                "levels.curves.{name} has '{c}', which is not one of {ALPHABET}"
                            ));
                        }
                    }
                    Curve::Values(values) => {
                        if let Some(v) = values.iter().find(|v| !(0.0..=1.0).contains(*v)) {
                            return Err(format!(
                                "levels.curves.{name} has {v}, but levels go from 0 to 1"
                            ));
                        }
                    }
                }
            }
        }
        for (name, times) in &self.hits {
            check_times(&format!("hits.{name}"), times)?;
        }
        Ok(())
    }

    /// When a beat of a bar is, if there is a tempo. Bars before the first are counted back from it.
    pub fn bar_time(&self, bar: f64, beat: f64) -> Option<f64> {
        let index = self
            .tempo
            .partition_point(|segment| segment.bar as f64 <= bar);
        let segment = self.tempo.get(index.saturating_sub(1))?;
        let beats = (bar - segment.bar as f64) * f64::from(segment.beats_per_bar) + beat - 1.0;
        Some(segment.at + beats * 60.0 / segment.bpm)
    }

    /// How long it is: its duration, or else up to the last thing in it.
    pub fn end(&self) -> Option<f64> {
        if self.duration.is_some() {
            return self.duration;
        }
        let levels = self.levels.as_ref().map(|levels| {
            let longest = levels
                .curves
                .values()
                .map(|curve| curve.values().len())
                .max();
            longest.unwrap_or(0) as f64 / levels.rate
        });
        let times = self.beats.iter().chain(&self.downbeats);
        let times = times.chain(self.hits.values().flatten()).copied();
        let last = times.chain(levels).fold(f64::NAN, f64::max);
        last.is_finite().then_some(last)
    }

    /// All sections, where they are. Assumes that [`Self::check`] found nothing wrong.
    pub fn sections(&self) -> Vec<Placed<'_>> {
        let starts: Vec<f64> = self
            .sections
            .iter()
            .map(|section| match (section.at, section.bar) {
                (Some(time), _) => time,
                (None, Some(bar)) => self.bar_time(bar, 1.0).unwrap_or(0.0),
                (None, None) => 0.0,
            })
            .collect();
        let end = self.end();
        (0..starts.len())
            .map(|i| Placed {
                section: &self.sections[i],
                start: starts[i],
                end: starts.get(i + 1).copied().or(end),
            })
            .collect()
    }

    /// The `nth` section (from 1) whose name is `name`, or if none is, whose kind is.
    pub fn section(&self, name: &str, nth: u32) -> Result<Placed<'_>, String> {
        let sections = self.sections();
        let named = |placed: &&Placed| placed.section.name.as_deref() == Some(name);
        let by_name = sections.iter().any(|placed| named(&placed));
        let kind = SectionKind::parse(name);
        let names: Vec<String> = sections.iter().map(Placed::label).collect();
        let known = if names.is_empty() {
            "It has no sections".to_string()
        } else {
            format!("It has {}", names.join(", "))
        };
        if !by_name && kind.is_none() {
            let kinds: Vec<&str> = SectionKind::ALL.iter().map(|kind| kind.name()).collect();
            return Err(format!(
                "There is no section named '{name}', and it is not a kind of section ({}). {known}",
                kinds.join(", ")
            ));
        }
        let matching: Vec<&Placed> = sections
            .iter()
            .filter(|placed| {
                if by_name {
                    named(placed)
                } else {
                    placed.section.kind == kind
                }
            })
            .collect();
        let found = (nth as usize).checked_sub(1).and_then(|i| matching.get(i));
        match found {
            Some(placed) => Ok((*placed).clone()),
            None if matching.is_empty() => Err(format!("There is no {name} in it. {known}")),
            None => {
                let what = if by_name { "named" } else { "of the kind" };
                Err(format!(
                    "There is no section {nth} {what} '{name}': there are {}",
                    matching.len()
                ))
            }
        }
    }

    /// The first beat of every bar, up to its end.
    pub fn bars(&self, end: f64) -> Vec<BarLine> {
        let mut lines = Vec::new();
        for (i, segment) in self.tempo.iter().enumerate() {
            let until = self.tempo.get(i + 1).map_or(end, |next| next.at);
            let length = f64::from(segment.beats_per_bar) * 60.0 / segment.bpm;
            let first = if i == 0 {
                // Bars before the first one that is known, back to the start.
                -(segment.at / length).floor()
            } else {
                0.0
            };
            let mut n = first;
            loop {
                let time = segment.at + n * length;
                // Up to the next segment, which may cut the last of these bars short, or the end.
                if time >= until - 1e-6 || lines.len() > 100_000 {
                    break;
                }
                lines.push(BarLine {
                    bar: segment.bar + n as i64,
                    time,
                });
                n += 1.0;
            }
        }
        lines
    }
}

fn check_times(name: &str, times: &[f64]) -> Result<(), String> {
    if let Some(time) = times.iter().find(|time| !time.is_finite()) {
        return Err(format!("{name} has {time}, which is not a time"));
    }
    if times.windows(2).any(|pair| pair[1] < pair[0]) {
        return Err(format!("{name} must be in order"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn analysis(tempo: &[(f64, f64, i64)]) -> Analysis {
        Analysis {
            schema: None,
            version: VERSION,
            duration: Some(240.0),
            provider: None,
            audio: None,
            tempo: tempo
                .iter()
                .map(|&(at, bpm, bar)| TempoSegment {
                    at,
                    bpm,
                    bar,
                    beats_per_bar: 4,
                })
                .collect(),
            beats: Vec::new(),
            downbeats: Vec::new(),
            sections: Vec::new(),
            levels: None,
            hits: BTreeMap::new(),
            other: BTreeMap::new(),
        }
    }

    fn section(
        at: Option<f64>,
        bar: Option<f64>,
        kind: Option<SectionKind>,
        name: Option<&str>,
    ) -> Section {
        Section {
            at,
            bar,
            kind,
            name: name.map(Into::into),
            confidence: None,
        }
    }

    #[test]
    fn paths_end_in_analysis_json() {
        assert_eq!(path_for("assets/song.flac"), "assets/song.analysis.json");
        assert_eq!(path_for("a.b/song"), "a.b/song.analysis.json");
        assert_eq!(path_for("assets/.hidden"), "assets/.hidden.analysis.json");
        assert_eq!(path_for("song.v2.mp3"), "song.v2.analysis.json");
    }

    #[test]
    fn bars_follow_edits() {
        // As "Undefeated": a bar is cut short before bar 79.
        let song = analysis(&[(0.967, 92.994, 1), (200.795, 93.035, 79)]);
        let bar = 240.0 / 92.994;
        assert!((song.bar_time(2.0, 1.0).unwrap() - (0.967 + bar)).abs() < 1e-9);
        assert!(
            (song.bar_time(78.0, 3.0).unwrap() - (0.967 + 77.0 * bar + 2.0 * 60.0 / 92.994)).abs()
                < 1e-9
        );
        assert_eq!(song.bar_time(79.0, 1.0), Some(200.795));
        assert!((song.bar_time(80.0, 1.0).unwrap() - (200.795 + 240.0 / 93.035)).abs() < 1e-9);
        // Before the first bar, from the first segment.
        assert!((song.bar_time(0.0, 4.0).unwrap() - (0.967 - 60.0 / 92.994)).abs() < 1e-9);
        assert_eq!(analysis(&[]).bar_time(1.0, 1.0), None);

        let lines = song.bars(240.0);
        assert_eq!(lines.first().map(|line| line.bar), Some(1));
        let before = lines
            .iter()
            .take_while(|line| line.time < 200.795)
            .last()
            .unwrap();
        // Bar 78 is cut short: the next line is bar 79, where the second segment starts.
        assert_eq!(before.bar, 78);
        let after = lines.iter().find(|line| line.time >= 200.795).unwrap();
        assert_eq!((after.bar, after.time), (79, 200.795));
        // A song that starts with an upbeat has a bar 0.
        let upbeat = analysis(&[(1.5, 120.0, 1)]);
        assert_eq!(upbeat.bars(10.0)[0], BarLine { bar: 1, time: 1.5 });
        let late = analysis(&[(2.5, 120.0, 1)]);
        assert_eq!(late.bars(10.0)[0], BarLine { bar: 0, time: 0.5 });
    }

    #[test]
    fn sections_are_found_by_name_or_kind() {
        let mut song = analysis(&[(0.0, 120.0, 1)]);
        song.sections = vec![
            section(Some(0.0), None, Some(SectionKind::Intro), None),
            section(None, Some(9.0), Some(SectionKind::Chorus), None),
            section(None, Some(17.0), Some(SectionKind::Verse), Some("Rap")),
            section(
                None,
                Some(25.0),
                Some(SectionKind::Chorus),
                Some("Last chorus"),
            ),
        ];
        song.check().unwrap();
        let chorus = song.section("chorus", 2).unwrap();
        assert_eq!((chorus.start, chorus.end), (48.0, Some(240.0)));
        assert_eq!(chorus.label(), "Last chorus (chorus)");
        assert_eq!(song.section("Rap", 1).unwrap().start, 32.0);
        assert_eq!(song.section("chorus", 1).unwrap().end, Some(32.0));
        let error = song.section("outro", 1).unwrap_err();
        assert_eq!(
            error,
            "There is no outro in it. It has intro, chorus, Rap (verse), Last chorus (chorus)"
        );
        let error = song.section("chorus", 3).unwrap_err();
        assert_eq!(
            error,
            "There is no section 3 of the kind 'chorus': there are 2"
        );
        let error = song.section("hook", 1).unwrap_err();
        assert!(
            error.starts_with("There is no section named 'hook'"),
            "{error}"
        );
        assert!(
            error.ends_with("It has intro, chorus, Rap (verse), Last chorus (chorus)"),
            "{error}"
        );
    }

    #[test]
    fn mistakes_are_explained() {
        let check = |change: &dyn Fn(&mut Analysis)| {
            let mut song = analysis(&[(0.0, 120.0, 1)]);
            change(&mut song);
            song.check().err()
        };
        assert_eq!(check(&|_| {}), None);
        assert!(
            check(&|song| song.version = 2)
                .unwrap()
                .contains("Update Iridian")
        );
        assert_eq!(
            check(&|song| song.tempo.push(TempoSegment {
                at: 10.0,
                bpm: 120.0,
                bar: 1,
                beats_per_bar: 4
            })),
            Some("tempo[1].bar must be after the bar of the one before it, 1".into())
        );
        assert_eq!(
            check(&|song| song.sections.push(section(None, None, None, Some("A")))),
            Some("sections[0] needs 'at' or 'bar'".into())
        );
        assert_eq!(
            check(&|song| song.sections.push(section(Some(1.0), None, None, None))),
            Some("sections[0] has neither a kind nor a name".into())
        );
        assert_eq!(
            check(&|song| {
                song.sections
                    .push(section(None, Some(3.0), None, Some("B")));
                song.sections
                    .push(section(Some(1.0), None, None, Some("A")));
            }),
            Some("sections[1] must start after the section before it".into())
        );
        assert_eq!(
            check(&|song| song
                .hits
                .insert("kick".into(), vec![2.0, 1.0])
                .map(drop)
                .unwrap_or(())),
            Some("hits.kick must be in order".into())
        );
        assert_eq!(
            check(&|song| {
                song.levels = Some(Levels {
                    rate: 25.0,
                    curves: BTreeMap::from([("mix".into(), Curve::Text("0z*".into()))]),
                });
            }),
            Some(format!(
                "levels.curves.mix has '*', which is not one of {ALPHABET}"
            ))
        );
        assert_eq!(
            check(&|song| {
                song.other.insert("chords".into(), IgnoredAny);
            }),
            Some(
                "There is no 'chords' in the format. Keys of your own must start with 'x-'".into()
            )
        );
        assert_eq!(
            check(&|song| {
                song.other.insert("x-chords".into(), IgnoredAny);
            }),
            None
        );
    }

    #[test]
    fn curves_are_decoded() {
        assert_eq!(
            Curve::Text("0_W".into()).values(),
            vec![0.0, 1.0, 32.0 / 63.0]
        );
        assert_eq!(Curve::Values(vec![0.5]).values(), vec![0.5]);
    }
}

#[cfg(test)]
mod format {
    use std::sync::Arc;

    use super::*;
    use crate::transport::{SongPlace, SongTimes, TimeInput, TimeMap};

    #[test]
    fn a_file_is_read() {
        let text = r#"{
            "$schema": "https://example.com/analysis.schema.json",
            "version": 1,
            "duration": 64,
            "provider": { "name": "by hand" },
            "tempo": [{ "at": 0, "bpm": 120, "bar": 1 }],
            "sections": [
                { "bar": 1, "kind": "intro" },
                { "bar": 9, "kind": "verse", "confidence": 0.8 },
                { "at": 32, "kind": "chorus", "name": "Hook" }
            ],
            "levels": { "rate": 2, "curves": { "mix": "0W_", "low": [0, 0.5, 1] } },
            "hits": { "kick": [16, 16.5] },
            "x-mine": { "anything": true }
        }"#;
        let analysis: Analysis = serde_json::from_str(text).unwrap();
        analysis.check().unwrap();
        assert_eq!(analysis.section("verse", 1).unwrap().start, 16.0);
        assert_eq!(analysis.section("Hook", 1).unwrap().end, Some(64.0));
        assert_eq!(
            analysis.levels.unwrap().curves["low"].values(),
            vec![0.0, 0.5, 1.0]
        );
        let wrong = r#"{ "version": 1, "sections": [{ "bar": 1, "kind": "hook" }] }"#;
        let error = serde_json::from_str::<Analysis>(wrong)
            .unwrap_err()
            .to_string();
        assert!(
            error.starts_with("unknown variant `hook`, expected one of `intro`"),
            "{error}"
        );
    }

    #[test]
    fn points_in_songs_are_resolved() {
        let time = |json: &str| serde_json::from_str::<TimeInput>(json).unwrap();
        assert_eq!(
            time(r#"{ "song": "a.wav", "bar": 17, "beat": 2 }"#),
            TimeInput::Song {
                song: "a.wav".into(),
                place: SongPlace::Bar {
                    bar: 17.0,
                    beat: Some(2.0)
                }
            }
        );
        assert_eq!(
            time(r#"{ "bar": 17 }"#),
            TimeInput::Bar {
                bar: 17.0,
                beat: None
            }
        );
        assert_eq!(
            time(r#"{ "section": "chorus", "nth": 2 }"#),
            TimeInput::Section {
                section: "chorus".into(),
                nth: Some(2),
                end: None
            }
        );

        let mut analysis: Analysis = serde_json::from_str(
            r#"{ "version": 1, "duration": 64, "tempo": [{ "at": 1, "bpm": 120, "bar": 1 }],
                 "sections": [{ "at": 0, "kind": "intro" }, { "bar": 9, "kind": "chorus" }] }"#,
        )
        .unwrap();
        analysis.check().unwrap();
        let mut map = TimeMap::default();
        map.songs.push(SongTimes {
            file: "a.wav".into(),
            start: 100.0,
            analysis: Ok(Arc::new(analysis.clone())),
        });
        let resolve = |json: &str, map: &TimeMap| time(json).resolve(map);
        assert_eq!(
            resolve(r#"{ "song": "a.wav", "bar": 2, "beat": 3 }"#, &map),
            Ok(104.0)
        );
        assert_eq!(
            resolve(r#"{ "song": "a.wav", "at": 1.5 }"#, &map),
            Ok(101.5)
        );
        assert_eq!(
            resolve(r#"{ "song": "a.wav", "section": "chorus" }"#, &map),
            Ok(117.0)
        );
        assert_eq!(
            resolve(
                r#"{ "song": "a.wav", "section": "intro", "end": true }"#,
                &map
            ),
            Ok(117.0)
        );
        assert_eq!(
            resolve(
                r#"{ "song": "a.wav", "section": "chorus", "end": true }"#,
                &map
            ),
            Ok(164.0)
        );
        assert_eq!(
            resolve(r#"{ "song": "b.wav", "bar": 1 }"#, &map),
            Err("'b.wav' is not on the timeline. Put it there with song('b.wav')".into())
        );
        assert!(
            resolve(r#"{ "section": "chorus" }"#, &map)
                .unwrap_err()
                .starts_with("section('chorus') is in a song")
        );
        map.songs[0].analysis = Err("There is no analysis of 'a.wav'".into());
        assert_eq!(
            resolve(r#"{ "song": "a.wav", "at": 1 }"#, &map),
            Err("There is no analysis of 'a.wav'".into())
        );
        analysis.duration = None;
        map.songs[0].analysis = Ok(Arc::new(analysis));
        assert_eq!(
            resolve(
                r#"{ "song": "a.wav", "section": "chorus", "end": true }"#,
                &map
            ),
            Err("The last section of 'a.wav' has no end, as its analysis has no duration".into())
        );
    }

    #[test]
    fn audio_is_known_by_its_bytes() {
        let dir = std::env::temp_dir().join(format!("iridian-fingerprint-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.wav");
        std::fs::write(&path, b"abc").unwrap();
        let audio = fingerprint(&path).unwrap();
        assert_eq!(audio.bytes, 3);
        assert_eq!(
            audio.sha256,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        std::fs::write(&path, b"abcd").unwrap();
        assert_eq!(fingerprint(&path).unwrap().bytes, 4);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// packages/sdk/analysis.schema.json is written by hand, and has to match.
    #[test]
    fn the_published_schema_has_the_same_keys() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../packages/sdk/analysis.schema.json"
        );
        let schema: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let keys = |value: &serde_json::Value| -> Vec<String> {
            let mut keys: Vec<_> = value["properties"]
                .as_object()
                .unwrap()
                .keys()
                .cloned()
                .collect();
            keys.sort();
            keys
        };
        let full = Analysis {
            schema: Some(String::new()),
            version: VERSION,
            duration: Some(1.0),
            provider: Some(Provider {
                name: String::new(),
                version: Some(String::new()),
            }),
            audio: Some(AudioFile {
                bytes: 1,
                sha256: String::new(),
            }),
            tempo: vec![TempoSegment {
                at: 0.0,
                bpm: 60.0,
                bar: 1,
                beats_per_bar: 4,
            }],
            beats: vec![0.0],
            downbeats: vec![0.0],
            sections: vec![Section {
                at: Some(0.0),
                bar: Some(1.0),
                kind: Some(SectionKind::Intro),
                name: Some(String::new()),
                confidence: Some(1.0),
            }],
            levels: Some(Levels {
                rate: 1.0,
                curves: BTreeMap::new(),
            }),
            hits: BTreeMap::new(),
            other: BTreeMap::new(),
        };
        let written = serde_json::to_value(&full).unwrap();
        let own = |value: &serde_json::Value| -> Vec<String> {
            let mut keys: Vec<_> = value.as_object().unwrap().keys().cloned().collect();
            keys.sort();
            keys
        };
        let properties = &schema["properties"];
        assert_eq!(keys(&schema), own(&written));
        assert_eq!(keys(&properties["provider"]), own(&written["provider"]));
        assert_eq!(keys(&properties["audio"]), own(&written["audio"]));
        assert_eq!(
            keys(&properties["tempo"]["items"]),
            own(&written["tempo"][0])
        );
        assert_eq!(
            keys(&properties["sections"]["items"]),
            own(&written["sections"][0])
        );
        assert_eq!(keys(&properties["levels"]), own(&written["levels"]));
        let kinds = &properties["sections"]["items"]["properties"]["kind"]["enum"];
        let names: Vec<_> = SectionKind::ALL.iter().map(|kind| kind.name()).collect();
        assert_eq!(kinds, &serde_json::json!(names));
        assert_eq!(properties["version"]["const"], VERSION);
    }
}
