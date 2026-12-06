//! Runs a project's code.

use std::{
    io,
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc, Mutex, Once,
        atomic::{AtomicBool, Ordering::SeqCst},
    },
    time::{Duration, Instant},
};

use deno_core::{
    JsRuntime, ModuleSpecifier, OpState, RuntimeOptions, op2,
    v8::{self, IsolateHandle},
};
use tokio::sync::Notify;

use crate::{Location, LogEntry, LogLevel, ScriptError, TranspileCache, builtin, loader::Loader};

/// How long loading may take. Anything that takes longer is stuck.
pub const LOAD_LIMIT: Duration = Duration::from_secs(5);
const HEAP_LIMIT: usize = 256 << 20;
/// Unrolling makes V8 leave out the checks that let some loops be interrupted, such as
/// `for (;;) new Array(1000)`. Nothing could stop them then, until they use up all memory.
const V8_FLAGS: &str = "--no-turboshaft-loop-unrolling";
/// The code parser is recursive, and running out of stack would end the whole app.
const STACK_SIZE: usize = 64 << 20;

pub struct ScriptOptions {
    /// The project's folder.
    pub project: PathBuf,
    /// The module to run, relative to the project.
    pub entry: String,
    pub cache: TranspileCache,
    /// Normally [`LOAD_LIMIT`].
    pub load_limit: Duration,
    /// Receives what is written with `console`.
    pub log: Arc<dyn Fn(LogEntry) + Send + Sync>,
}

/// What came of loading a script.
#[derive(Debug)]
pub struct Loaded {
    pub duration: Duration,
}

type OnLoaded = Box<dyn FnOnce(Result<Loaded, ScriptError>) + Send>;

struct Shared {
    /// Taken by whoever is first to tell how loading went.
    on_loaded: Mutex<Option<OnLoaded>>,
    isolate: Mutex<Option<IsolateHandle>>,
    stopped: AtomicBool,
    out_of_memory: AtomicBool,
    stop: Notify,
}

impl Shared {
    fn report(&self, result: Result<Loaded, ScriptError>) {
        let on_loaded = self.on_loaded.lock().unwrap().take();
        if let Some(on_loaded) = on_loaded {
            on_loaded(result);
        }
    }

    fn terminate(&self) {
        self.stopped.store(true, SeqCst);
        self.stop.notify_one();
        if let Some(isolate) = &*self.isolate.lock().unwrap() {
            isolate.terminate_execution();
        }
    }
}

/// A script on a thread of its own. Stops when dropped.
pub struct Script {
    shared: Arc<Shared>,
}

impl Script {
    /// Starts loading a script. `on_loaded` is called once, from another thread, unless the script
    /// is dropped first.
    ///
    /// Every load gets a new isolate on a new thread, because isolates that share a thread must be
    /// dropped in the reverse order of their creation.
    pub fn start(
        options: ScriptOptions,
        on_loaded: impl FnOnce(Result<Loaded, ScriptError>) + Send + 'static,
    ) -> io::Result<Self> {
        static PLATFORM: Once = Once::new();
        PLATFORM.call_once(|| {
            v8::V8::set_flags_from_string(V8_FLAGS);
            JsRuntime::init_platform(None)
        });

        let shared = Arc::new(Shared {
            on_loaded: Mutex::new(Some(Box::new(on_loaded))),
            isolate: Mutex::default(),
            stopped: AtomicBool::new(false),
            out_of_memory: AtomicBool::new(false),
            stop: Notify::new(),
        });
        let script = Self {
            shared: shared.clone(),
        };

        let limit = options.load_limit;
        let thread = std::thread::Builder::new()
            .name("script".into())
            .stack_size(STACK_SIZE)
            .spawn({
                let shared = shared.clone();
                move || {
                    let result = catch_unwind(AssertUnwindSafe(|| run(&shared, options)));
                    shared.isolate.lock().unwrap().take();
                    if result.is_err() {
                        shared.report(Err(ScriptError::new("The script engine crashed", None)));
                    }
                }
            })?;

        std::thread::Builder::new()
            .name("script watchdog".into())
            .spawn(move || {
                let deadline = Instant::now() + limit;
                let waiting = || shared.on_loaded.lock().unwrap().is_some();
                while waiting() && !shared.stopped.load(SeqCst) && !thread.is_finished() {
                    if Instant::now() >= deadline {
                        // Reported before the script has stopped, which can take a while.
                        let seconds = limit.as_secs_f64();
                        shared.report(Err(ScriptError::new(
                            format!(
                                "Loading took more than {seconds} s. Is there an endless loop?"
                            ),
                            None,
                        )));
                        shared.terminate();
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
            })?;
        Ok(script)
    }
}

impl Drop for Script {
    /// Does not wait, as a script can take seconds to stop if it is inside a long native call.
    fn drop(&mut self) {
        self.shared.on_loaded.lock().unwrap().take();
        self.shared.terminate();
    }
}

/// What ops need to know.
struct Context {
    project: PathBuf,
    log: Arc<dyn Fn(LogEntry) + Send + Sync>,
}

#[op2(fast)]
fn op_log(
    state: &mut OpState,
    #[string] level: &str,
    #[string] message: String,
    #[string] url: &str,
    #[smi] line: u32,
    #[smi] column: u32,
) {
    let context = state.borrow::<Context>();
    let level = match level {
        "debug" => LogLevel::Debug,
        "warn" => LogLevel::Warn,
        "error" => LogLevel::Error,
        _ => LogLevel::Info,
    };
    (context.log)(LogEntry {
        level,
        message,
        location: Location::from_url(&context.project, url, line.into(), column.into()),
    });
}

deno_core::extension!(iridian, ops = [op_log]);

/// Runs a script from loading until it is stopped.
fn run(shared: &Arc<Shared>, options: ScriptOptions) {
    let tokio = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(tokio) => tokio,
        Err(e) => {
            let message = format!("Could not start the script: {e}");
            return shared.report(Err(ScriptError::new(message, None)));
        }
    };
    // All of it, because deno_core aborts the process if V8 posts a delayed task for an isolate that
    // was created outside a tokio runtime.
    tokio.block_on(async {
        let started = Instant::now();
        let project = match options.project.canonicalize() {
            Ok(project) => project,
            Err(e) => {
                let message = format!("{}: {e}", options.project.display());
                return shared.report(Err(ScriptError::new(message, None)));
            }
        };
        let loader = Loader::new(&project, options.cache);
        let mut runtime = create(shared, &project, loader.clone(), options.log.clone());
        let result = tokio::select! {
            result = load(&mut runtime, &project, &options.entry, &loader) => result,
            // After being terminated, V8 may never say so.
            () = shared.stop.notified() => Err(ScriptError::new("The script was stopped", None)),
        };
        if shared.out_of_memory.load(SeqCst) {
            let limit = HEAP_LIMIT >> 20;
            let message = format!("The script used more than {limit} MB of memory");
            return shared.report(Err(ScriptError::new(message, None)));
        }
        let failed = result.is_err();
        shared.report(result.map(|()| Loaded {
            duration: started.elapsed(),
        }));
        if !failed && !shared.stopped.load(SeqCst) {
            shared.stop.notified().await;
        }
    });
}

fn create(
    shared: &Arc<Shared>,
    project: &Path,
    loader: Rc<Loader>,
    log: Arc<dyn Fn(LogEntry) + Send + Sync>,
) -> JsRuntime {
    let mut runtime = JsRuntime::new(RuntimeOptions {
        module_loader: Some(loader),
        extensions: vec![iridian::init()],
        create_params: Some(v8::CreateParams::default().heap_limits(0, HEAP_LIMIT)),
        ..Default::default()
    });
    runtime.op_state().borrow_mut().put(Context {
        project: project.into(),
        log,
    });
    let isolate = runtime.v8_isolate().thread_safe_handle();
    *shared.isolate.lock().unwrap() = Some(isolate.clone());
    if shared.stopped.load(SeqCst) {
        isolate.terminate_execution();
    }
    let shared = shared.clone();
    runtime.add_near_heap_limit_callback(move |current, _| {
        shared.out_of_memory.store(true, SeqCst);
        shared.stop.notify_one();
        isolate.terminate_execution();
        // Room for unwinding. V8 ends the process if it hits a limit that is not raised.
        current * 2
    });
    runtime
}

async fn load(
    runtime: &mut JsRuntime,
    project: &Path,
    entry: &str,
    loader: &Loader,
) -> Result<(), ScriptError> {
    let entry_path = project.join(entry);
    if !entry_path.is_file() {
        let message = format!("Cannot find {entry}, which iridian.json names as the entry");
        return Err(ScriptError::new(message, None));
    }
    let sdk = ModuleSpecifier::parse(builtin::SDK).expect("a valid URL");
    let entry = ModuleSpecifier::from_file_path(&entry_path)
        .map_err(|()| ScriptError::new(format!("Not a path: {entry}"), None))?;

    let js = |error: Box<deno_core::error::JsError>| ScriptError::from_js(project, &error);
    runtime
        .execute_script("iridian:bootstrap", include_str!("bootstrap.js"))
        .map_err(js)?;
    evaluate(runtime, project, &sdk, loader).await?;
    runtime
        .execute_script("iridian:lockdown", include_str!("lockdown.js"))
        .map_err(js)?;
    evaluate(runtime, project, &entry, loader).await
}

async fn evaluate(
    runtime: &mut JsRuntime,
    project: &Path,
    module: &ModuleSpecifier,
    loader: &Loader,
) -> Result<(), ScriptError> {
    let result = async {
        let id = if module.scheme() == builtin::SCHEME {
            runtime.load_side_es_module(module).await?
        } else {
            runtime.load_main_es_module(module).await?
        };
        let evaluated = runtime.mod_evaluate(id);
        runtime.run_event_loop(Default::default()).await?;
        evaluated.await
    }
    .await;
    result.map_err(|error| {
        let error = ScriptError::from_core(project, &error);
        match loader.take_problem() {
            // It knows where the import is, while V8 only knows of the failure.
            Some(problem) if error.message.contains(&problem.message) => problem,
            _ => error,
        }
    })
}
