//! Opens a project like the app does, with its outputs, and reports how long the engine takes for each frame.
//!
//! ```sh
//! cargo run --release -p iridian-show --example run -- benchmarks/256-universes 60
//! ```

use std::{path::PathBuf, sync::Arc, time::Duration};

use iridian_show::{Log, Session};

fn main() {
    let mut arguments = std::env::args().skip(1);
    let project = PathBuf::from(arguments.next().expect("expected a project"));
    let seconds = arguments.next().map_or(60.0, |s| s.parse().unwrap());
    let log = Arc::new(Log::default());
    let session = Session::open(&project.canonicalize().unwrap(), log.clone()).unwrap();
    std::thread::sleep(Duration::from_secs_f64(seconds));
    for record in log.since(0) {
        println!("{:?}: {}", record.level, record.message);
    }
    println!("{:#?}", session.engine_stats());
    println!("The code takes {:?} per frame", session.script().frame_time);
    for output in session.outputs() {
        println!("{output:?}");
    }
}
