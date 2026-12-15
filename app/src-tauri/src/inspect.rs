//! What AI assistants see of the show: values, what runs, DMX and problems (ADR-0027).

use std::{
    path::Path,
    sync::{Arc, Mutex},
};

use iridian_core::{
    Problem, ShowGraph, UniverseId,
    playback::Moment,
    show::part_name,
    transport::{TempoSource, TimeInput},
};
use iridian_fixtures::Attribute;
use iridian_mcp::{Diagnostics, LogEntry, Universe};
use iridian_script::{KeptValues, LogLevel};
use iridian_show::{LogRecord, LogSource, Sent, Session, offline::Offline};
use serde_json::{Map, Value, json};

use crate::programmer::ValueView;

/// How many records get_diagnostics returns if not asked for those since one.
const RECENT_RECORDS: usize = 50;

/// What is said about a state worked out offline.
const OFFLINE: &str = "Worked out offline from the code on disk, as if the transport had been sent to this time in the app, with controls as they are now. Nothing was sent. What at() functions do besides telling cue stacks, effects, the tempo or the transport what to do is not replayed on a seek, here as in the app.";

/// A time as the model gives it.
pub fn time(value: &Value, show: &ShowGraph) -> Result<f64, String> {
    let input: TimeInput = serde_json::from_value(value.clone()).map_err(|_| {
        format!("{value} is not a time. Give seconds, a timecode such as \"00:01:30:00\", {{\"bar\": 17, \"beat\": 1}} or {{\"marker\": \"chorus\"}}")
    })?;
    input.resolve(&show.time)
}

/// Problems, as text.
fn problems(problems: &[Problem]) -> String {
    let lines = problems.iter().map(|problem| match &problem.location {
        Some(location) => format!("{location}: {}", problem.message),
        None => problem.message.clone(),
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// The project run offline, as the session is now, that has played up to a time.
pub struct Preview {
    pub run: Offline,
    /// Errors the code logged.
    pub errors: Arc<Mutex<Vec<String>>>,
}

impl Preview {
    /// Starts the project offline, and goes to `from`, which it gives in seconds.
    pub fn start(
        project: &Path,
        kept: Arc<KeptValues>,
        moment: &Moment,
        from: &Value,
    ) -> Result<(Self, f64), String> {
        let errors = Arc::new(Mutex::new(Vec::new()));
        let log = {
            let errors = errors.clone();
            move |entry: iridian_script::LogEntry| {
                if entry.level >= LogLevel::Error {
                    let message = match entry.location {
                        Some(location) => format!("{location}: {}", entry.message),
                        None => entry.message,
                    };
                    errors.lock().unwrap().push(message);
                }
            }
        };
        let fail = |found: Vec<Problem>| {
            format!(
                "The code on disk could not be run offline:\n{}",
                problems(&found)
            )
        };
        let mut run = Offline::start(project, kept, log).map_err(fail)?;
        let from = time(from, run.show())?;
        // A tempo map says the tempo itself.
        let bpm = (moment.tempo_source != TempoSource::Timeline).then_some(moment.bpm);
        run.play_from(from, bpm).map_err(fail)?;
        Ok((Self { run, errors }, from))
    }

    /// Plays on until a time, in seconds.
    pub fn play_until(&mut self, position: f64) -> Result<(), String> {
        let fail = |found: Vec<Problem>| problems(&found);
        self.run.play_until(position).map(drop).map_err(fail)
    }
}

/// The state of the show now.
pub fn state(session: &Session, fixtures: &[String]) -> Result<Value, String> {
    let (show, sent) = session.sent();
    state_of(&show, &sent, &session.playback(), fixtures)
}

/// The state of the show at a time, worked out offline.
pub fn state_at(
    project: &Path,
    kept: Arc<KeptValues>,
    moment: &Moment,
    fixtures: &[String],
    at: &Value,
) -> Result<Value, String> {
    let (mut preview, position) = Preview::start(project, kept, moment, at)?;
    preview.play_until(position)?;
    let sent = preview.run.sent();
    let show = preview.run.show().clone();
    let mut state = state_of(&show, &sent, &preview.run.moment(), fixtures)?;
    state["note"] = OFFLINE.into();
    let errors = preview.errors.lock().unwrap();
    if !errors.is_empty() {
        state["errors"] = json!(*errors);
    }
    Ok(state)
}

/// What fixtures a list of names is for: ids of fixtures, or names of groups or tags.
fn chosen(show: &ShowGraph, names: &[String]) -> Result<Vec<bool>, String> {
    if names.is_empty() {
        return Ok(vec![true; show.fixtures.len()]);
    }
    let mut chosen = vec![false; show.fixtures.len()];
    for name in names {
        let group = show.groups.iter().find(|group| &group.name == name);
        let mut found = false;
        for (i, fixture) in show.fixtures.iter().enumerate() {
            let in_group = group.is_some_and(|group| {
                group.members.iter().any(|member| {
                    member == &*fixture.id || member.starts_with(&format!("{}.", fixture.id))
                })
            });
            if &*fixture.id == name || fixture.tags.contains(name) || in_group {
                chosen[i] = true;
                found = true;
            }
        }
        if !found {
            return Err(format!(
                "There is no fixture, group or tag {name}. get_fixtures lists the fixtures"
            ));
        }
    }
    Ok(chosen)
}

pub fn state_of(
    show: &ShowGraph,
    sent: &Sent,
    moment: &Moment,
    fixtures: &[String],
) -> Result<Value, String> {
    let chosen = chosen(show, fixtures)?;
    let mut listed = Vec::new();
    for (fixture, _) in show.fixtures.iter().zip(&chosen).filter(|(_, c)| **c) {
        let values = sent
            .attributes
            .get(fixture.first_part..fixture.first_part + fixture.parts.len());
        let mut parts = Map::new();
        for (i, part) in fixture.parts.iter().enumerate() {
            let set = values.and_then(|values| values.get(i));
            let mut attributes = Map::new();
            for attribute in Attribute::ALL {
                let value = set
                    .and_then(|set| set.get(attribute))
                    .or(part.initial.get(attribute));
                let view = value.and_then(|value| ValueView::of(fixture, attribute, value));
                if let Some(view) = view {
                    let view = serde_json::to_value(view).unwrap_or_default();
                    attributes.insert(attribute.name().into(), view);
                }
            }
            if !attributes.is_empty() {
                parts.insert(part_name(&fixture.id, part.cell), attributes.into());
            }
        }
        listed.push(json!({ "id": fixture.id.to_string(), "values": parts }));
    }
    let playback = &moment.playback;
    let effects: Vec<Value> = playback
        .effects
        .iter()
        .filter(|effect| !effect.hidden && (effect.running || effect.level > 0.0))
        .map(|effect| json!({ "name": &*effect.name, "running": effect.running, "level": effect.level }))
        .collect();
    let stacks: Vec<Value> = playback
        .stacks
        .iter()
        .map(|stack| {
            json!({
                "name": &*stack.name,
                "current": stack.current.as_deref(),
                "next": stack.next.as_deref(),
                "fadeProgress": stack.progress,
            })
        })
        .collect();
    let transport = &moment.transport;
    Ok(json!({
        "transport": {
            "position": transport.position,
            "timecode": transport.timecode().to_string(),
            "playing": transport.playing,
            "source": transport.source,
            "looped": transport.looped,
        },
        "tempo": { "bpm": (moment.bpm * 10.0).round() / 10.0, "beat": moment.beat, "source": moment.tempo_source },
        "blackout": sent.blackout,
        "effects": effects,
        "cueStacks": stacks,
        "fixtures": listed,
        "about": "Values are after layers are merged and the grand master, before DMX. Dimmers and colours are from 0 to 1, angles in degrees, strobe in hertz. Effects that do not run are left out.",
    }))
}

/// A universe as it is sent now.
pub fn dmx(session: &Session, number: u16) -> Result<Universe, String> {
    let id = UniverseId::new(number.into()).map_err(|e| e.to_string())?;
    let frame = session.frame();
    let values = frame
        .universe(id)
        .map(|universe| universe.slots.to_vec())
        .unwrap_or_else(|| vec![0; 512]);
    let show = session.show();
    let mut owners = Vec::new();
    for fixture in show
        .fixtures
        .iter()
        .filter(|fixture| fixture.universe == id)
    {
        for (i, channel) in fixture.channels.iter().enumerate() {
            let what = match channel.attribute {
                Some(attribute) => format!("{} {attribute}", fixture.id),
                None => format!("{} {}", fixture.id, channel.name),
            };
            owners.push((usize::from(fixture.address) + i, what));
        }
    }
    Ok(Universe { values, owners })
}

fn level(level: LogLevel) -> &'static str {
    match level {
        LogLevel::Debug => "debug",
        LogLevel::Info => "info",
        LogLevel::Warn => "warn",
        LogLevel::Error => "error",
    }
}

fn entry(record: LogRecord) -> LogEntry {
    LogEntry {
        number: record.number,
        level: level(record.level).into(),
        source: match record.source {
            LogSource::Script => "script",
            _ => "iridian",
        }
        .into(),
        message: record.message,
        location: record.location.map(|location| location.to_string()),
    }
}

/// What is wrong, and what was logged after a record.
pub fn diagnostics(session: &Session, log: &iridian_show::Log, since: Option<u64>) -> Diagnostics {
    let mut records = log.since(since.unwrap_or(0));
    if since.is_none() {
        records.drain(..records.len().saturating_sub(RECENT_RECORDS));
    }
    let type_errors = session.type_errors();
    let type_errors = type_errors.iter().map(|problem| match &problem.location {
        Some(location) => format!("{location}: {}", problem.message),
        None => problem.message.clone(),
    });
    let checked = session.type_checks();
    Diagnostics {
        script: crate::ai::script_state(session.script().state).into(),
        type_errors: type_errors.collect(),
        types_checked: checked.is_none_or(|(requested, done)| done >= requested),
        records: records.into_iter().map(entry).collect(),
        last: log.last(),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use iridian_show::Log;

    use super::*;
    use crate::fixtures::tests::open;

    const RIG: &str =
        "import { cue, cueStack, fixture, group, at, transport } from '@iridian-dmx/sdk'
import { ledBar, MovingSpot, RgbwPar } from '@iridian-dmx/fixtures-generic'
const par = fixture(RgbwPar, { id: 'par', patch: '1.1', mode: '5ch', tags: ['front'] })
const spot = fixture(MovingSpot, { id: 'spot', patch: '2.11' })
const bar = fixture(ledBar(2), { id: 'bar', patch: '1.101', mode: 'rgb' })
group('pixels', [bar.cells[1]])
const song = cueStack('Song', { cues: [cue('A', { fade: 2 }, () => par.dimmer.set(1))] })
at(2, () => song.goTo('A'))
spot.dimmer.set(0.5)";

    /// Waits until the state is right.
    #[track_caller]
    fn wait(session: &Session, fixtures: &[&str], is_right: impl Fn(&Value) -> bool) -> Value {
        let fixtures: Vec<String> = fixtures.iter().map(|f| f.to_string()).collect();
        let mut found = Value::Null;
        for _ in 0..500 {
            found = state(session, &fixtures).unwrap();
            if is_right(&found) {
                return found;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("{found:#}");
    }

    #[test]
    fn the_state_has_values_and_what_runs() {
        let (dir, session) = open(RIG);
        let found = wait(&session, &[], |state| {
            state["fixtures"][1]["values"]["spot"]["dimmer"] == 0.5
        });
        let ids: Vec<_> = found["fixtures"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| &f["id"])
            .collect();
        assert_eq!(ids, ["par", "spot", "bar"]);
        // What nothing sets is as the fixture starts.
        assert_eq!(found["fixtures"][1]["values"]["spot"]["pan"], 0.0);
        assert_eq!(found["cueStacks"][0]["name"], "Song");
        assert_eq!(found["transport"]["playing"], false);

        let found = wait(&session, &["front", "pixels"], |_| true);
        let ids: Vec<_> = found["fixtures"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| &f["id"])
            .collect();
        assert_eq!(ids, ["par", "bar"]);
        let error = state(&session, &["nothing".into()]).unwrap_err();
        assert!(
            error.contains("no fixture, group or tag nothing"),
            "{error}"
        );

        // Half way through the fade of the cue that the timeline goes to at 2 seconds.
        let at = state_at(
            dir.path(),
            session.kept_values(),
            &session.playback(),
            &[],
            &json!(3),
        )
        .unwrap();
        assert_eq!(at["cueStacks"][0]["current"], "A", "{at:#}");
        let dimmer = at["fixtures"][0]["values"]["par"]["dimmer"]
            .as_f64()
            .unwrap();
        assert!((dimmer - 0.5).abs() < 0.05, "{dimmer}");
        assert!(at["note"].as_str().unwrap().contains("offline"));
        // Nothing of that is sent.
        assert_eq!(
            state(&session, &[]).unwrap()["cueStacks"][0]["current"],
            Value::Null
        );
        let error = state_at(
            dir.path(),
            session.kept_values(),
            &session.playback(),
            &[],
            &json!("soon"),
        );
        assert!(error.unwrap_err().contains("is not a time"));
    }

    #[test]
    fn channels_say_whose_they_are() {
        let (_dir, session) = open(RIG);
        let mut universe = dmx(&session, 1).unwrap();
        for _ in 0..500 {
            if universe.values[0] > 0 || dmx(&session, 1).unwrap().owners.len() > 5 {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
            universe = dmx(&session, 1).unwrap();
        }
        assert_eq!(universe.values.len(), 512);
        let owners: Vec<_> = universe
            .owners
            .iter()
            .map(|(channel, what)| format!("{channel} {what}"))
            .collect();
        assert!(owners[0].starts_with("1 par "), "{owners:?}");
        assert!(
            owners.iter().any(|owner| owner.starts_with("101 bar ")),
            "{owners:?}"
        );
        // The spot is in another universe.
        assert!(
            !owners.iter().any(|owner| owner.contains("spot")),
            "{owners:?}"
        );
        assert!(dmx(&session, 0).is_err());
    }

    #[test]
    fn the_log_is_read_from_where_it_was_left() {
        let (_dir, session) = open(RIG);
        let log = Log::new();
        for i in 0..60 {
            log.write(LogLevel::Info, format!("record {i}"));
        }
        let found = diagnostics(&session, &log, None);
        assert_eq!(found.records.len(), RECENT_RECORDS);
        assert_eq!(found.last, 60);
        assert_eq!(found.records.last().unwrap().message, "record 59");
        let found = diagnostics(&session, &log, Some(58));
        let numbers: Vec<_> = found.records.iter().map(|r| r.number).collect();
        assert_eq!(numbers, [59, 60]);
        assert_eq!(found.records[0].level, "info");
        assert_eq!(found.records[0].source, "iridian");
        assert_eq!(found.script, "running");
        assert!(diagnostics(&session, &log, Some(60)).records.is_empty());
    }
}
