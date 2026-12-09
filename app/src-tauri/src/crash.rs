//! Crash reports. They stay on this computer unless the user sends one.

use std::{
    backtrace::Backtrace,
    fs, io,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering::Relaxed},
        mpsc,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// How many are kept.
const MOST: usize = 20;

/// How many panics are reported each time that Iridian runs. Something that fails may do so in every frame.
const MOST_PANICS: u32 = 5;

/// How long the system can take to write its own report.
const SYSTEM_DELAY: Duration = Duration::from_secs(10);

/// Where problems are reported.
const ISSUES: &str = "https://github.com/esaiaswestberg/iridian/issues/new";

pub struct Reports {
    folder: PathBuf,
    /// So that no two have the same name.
    last: Mutex<u64>,
}

/// In milliseconds since 1970.
pub fn now() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0, |now| now.as_millis() as u64)
}

/// A time in UTC, such as `2026-12-08 21:30:05 UTC`.
pub fn time(ms: u64) -> String {
    let seconds = ms / 1000;
    let (hour, minute, second) = (seconds / 3600 % 24, seconds / 60 % 60, seconds % 60);
    // From days to a date, with years that start in March.
    let days = seconds / 86_400 + 719_468;
    let era = days / 146_097;
    let day = days % 146_097;
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let shifted = (5 * day + 2) / 153;
    let month = if shifted < 10 {
        shifted + 3
    } else {
        shifted - 9
    };
    let day = day - (153 * shifted + 2) / 5 + 1;
    let year = year + era * 400 + u64::from(month <= 2);
    format!("{year}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02} UTC")
}

fn output(program: &str, args: &[&str]) -> String {
    let output = Command::new(program).args(args).output();
    let output = output.map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned());
    output.unwrap_or_default()
}

/// What it runs on.
fn about() -> String {
    format!(
        "Iridian {} on macOS {}, {}",
        env!("CARGO_PKG_VERSION"),
        output("/usr/bin/sw_vers", &["-productVersion"]),
        output("/usr/sbin/sysctl", &["-n", "hw.model"]),
    )
}

impl Reports {
    pub fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            last: Mutex::new(0),
        }
    }

    fn write(&self, kind: &str, text: &str) -> io::Result<PathBuf> {
        fs::create_dir_all(&self.folder)?;
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        *last = now().max(*last + 1);
        let path = self.folder.join(format!("{}-{kind}.txt", *last));
        fs::write(&path, text)?;
        let mut reports: Vec<_> = fs::read_dir(&self.folder)?
            .flatten()
            .map(|entry| entry.path())
            .collect();
        // Their names start with when they were written.
        reports.sort();
        for old in reports.iter().rev().skip(MOST) {
            let _ = fs::remove_file(old);
        }
        Ok(path)
    }

    /// Iridian has ended unexpectedly. Returns where the report is.
    pub fn crashed(&self, details: Option<&str>) -> Option<PathBuf> {
        let mut text = format!(
            "Iridian ended unexpectedly.\n\n{}\nNoticed: {}\n",
            about(),
            time(now())
        );
        text += &format!("{}\n", details.unwrap_or("What it was doing is not known."));
        if let Some(panic) = self.last_panic() {
            text += &format!("\nThe last panic:\n\n{panic}\n");
        }
        let path = self.write("crash", &text).ok()?;
        std::thread::spawn({
            let path = path.clone();
            move || {
                std::thread::sleep(SYSTEM_DELAY);
                if let Some(report) = system_report() {
                    let _ = fs::write(&path, format!("{text}\nThe system's report:\n\n{report}"));
                }
            }
        });
        Some(path)
    }

    fn last_panic(&self) -> Option<String> {
        let entries = fs::read_dir(&self.folder).ok()?.flatten();
        let panics = entries
            .map(|entry| entry.path())
            .filter(|path| path.to_string_lossy().ends_with("-panic.txt"));
        fs::read_to_string(panics.max()?).ok()
    }

    /// Reports panics from now on. This never holds up what is sent.
    pub fn watch(self: &Arc<Self>) {
        let (sender, queue) = mpsc::channel::<(String, Backtrace)>();
        let reports = self.clone();
        let write = move |(message, trace): (String, Backtrace)| {
            let text = format!("{}\n{}\n\n{message}\n\n{trace}", about(), time(now()));
            let _ = reports.write("panic", &text);
        };
        std::thread::spawn({
            let write = write.clone();
            move || queue.into_iter().for_each(write)
        });
        let before = std::panic::take_hook();
        let count = AtomicU32::new(0);
        std::panic::set_hook(Box::new(move |info| {
            if count.fetch_add(1, Relaxed) < MOST_PANICS {
                let report = (info.to_string(), Backtrace::force_capture());
                let thread = std::thread::current();
                let name = thread.name().unwrap_or_default();
                match name == "engine" || name.starts_with("output") {
                    true => drop(sender.send(report)),
                    // Here, as this may be the end.
                    false => write(report),
                }
            }
            before(info);
        }));
    }
}

/// What the system says about the last crash, if it was in the last hour.
fn system_report() -> Option<String> {
    let name = std::env::current_exe().ok()?;
    let name = name.file_name()?.to_str()?.to_owned();
    let home = std::env::var_os("HOME")?;
    let folder = Path::new(&home).join("Library/Logs/DiagnosticReports");
    let reports = fs::read_dir(folder).ok()?.flatten().filter(|entry| {
        let file = entry.file_name();
        let file = file.to_string_lossy();
        file.starts_with(&format!("{name}-")) && file.ends_with(".ips")
    });
    let reports =
        reports.filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry)));
    let (written, entry) = reports.max_by_key(|(written, _)| *written)?;
    let recent = written
        .elapsed()
        .is_ok_and(|age| age < Duration::from_secs(3600));
    recent.then(|| fs::read_to_string(entry.path()).ok())?
}

/// Shows a file in the Finder.
pub fn reveal(path: &Path) {
    let _ = Command::new("/usr/bin/open").arg("-R").arg(path).status();
}

/// Opens the page where problems are reported, in the browser. Only what is in `about` is filled in.
pub fn open_issue() {
    let body = format!(
        "{}\n\nWhat happened:\n\n\n(The crash report is shown in the Finder. It has the path of your project. You can attach it if that is fine.)",
        about()
    );
    let encode = |byte: u8| match byte {
        b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' => char::from(byte).to_string(),
        _ => format!("%{byte:02X}"),
    };
    let body: String = body.bytes().map(encode).collect();
    let title = "Iridian%20ended%20unexpectedly";
    let _ = Command::new("/usr/bin/open")
        .arg(format!("{ISSUES}?title={title}&body={body}"))
        .status();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_can_be_read() {
        assert_eq!(time(0), "1970-01-01 00:00:00 UTC");
        assert_eq!(time(951_782_400_000), "2000-02-29 00:00:00 UTC");
        assert_eq!(time(1_796_764_396_339), "2026-12-08 21:13:16 UTC");
    }

    #[test]
    fn only_the_latest_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let reports = Reports::new(dir.path().join("reports"));
        assert_eq!(reports.last_panic(), None);
        for i in 0..MOST + 3 {
            reports.write("panic", &i.to_string()).unwrap();
        }
        let kept = fs::read_dir(dir.path().join("reports")).unwrap().count();
        assert_eq!(kept, MOST);
        assert_eq!(reports.last_panic(), Some((MOST + 2).to_string()));
    }
}
