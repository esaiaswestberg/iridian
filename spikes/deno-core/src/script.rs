//! One V8 isolate with a TypeScript module loader.

use std::{
    collections::HashMap,
    path::Path,
    rc::Rc,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use deno_core::{
    JsRuntime, ModuleLoadOptions, ModuleLoadReferrer, ModuleLoadResponse, ModuleLoader,
    ModuleSource, ModuleSourceCode, ModuleSpecifier, ModuleType, OpState, ResolutionKind,
    RuntimeOptions, error::ModuleLoaderError, op2, resolve_import, v8,
};
use deno_error::JsErrorBox;

pub const HEAP_LIMIT: usize = 256 << 20;

/// Transpiled output by path, with the source it came from. Survives reloads.
pub type Cache = Arc<Mutex<HashMap<String, (String, String)>>>;

struct Loader {
    cache: Option<Cache>,
}

impl ModuleLoader for Loader {
    fn resolve(
        &self,
        spec: &str,
        referrer: &str,
        _: ResolutionKind,
    ) -> Result<ModuleSpecifier, ModuleLoaderError> {
        let spec = if spec.starts_with('.') && !spec.ends_with(".ts") {
            format!("{spec}.ts")
        } else {
            spec.into()
        };
        resolve_import(&spec, referrer).map_err(JsErrorBox::from_err)
    }

    fn load(
        &self,
        spec: &ModuleSpecifier,
        _: Option<&ModuleLoadReferrer>,
        _: ModuleLoadOptions,
    ) -> ModuleLoadResponse {
        let load = || -> Result<ModuleSource, ModuleLoaderError> {
            let path = spec
                .to_file_path()
                .map_err(|_| JsErrorBox::generic("not a file"))?;
            let source = std::fs::read_to_string(&path).map_err(JsErrorBox::from_err)?;
            let hit = self.cache.as_ref().and_then(|c| {
                c.lock()
                    .unwrap()
                    .get(spec.as_str())
                    .filter(|(s, _)| *s == source)
                    .map(|(_, js)| js.clone())
            });
            let js = match hit {
                Some(js) => js,
                None => {
                    let js = transpile(spec, source.clone())?;
                    if let Some(c) = &self.cache {
                        c.lock()
                            .unwrap()
                            .insert(spec.to_string(), (source, js.clone()));
                    }
                    js
                }
            };
            Ok(ModuleSource::new(
                ModuleType::JavaScript,
                ModuleSourceCode::String(js.into()),
                spec,
                None,
            ))
        };
        ModuleLoadResponse::Sync(load())
    }
}

fn transpile(spec: &ModuleSpecifier, source: String) -> Result<String, JsErrorBox> {
    let parsed = deno_ast::parse_module(deno_ast::ParseParams {
        specifier: spec.clone(),
        text: source.into(),
        media_type: deno_ast::MediaType::TypeScript,
        capture_tokens: false,
        scope_analysis: false,
        maybe_syntax: None,
    })
    .map_err(JsErrorBox::from_err)?;
    let out = parsed
        .transpile(
            &deno_ast::TranspileOptions::default(),
            &deno_ast::TranspileModuleOptions { module_kind: None },
            &deno_ast::EmitOptions {
                source_map: deno_ast::SourceMapOption::Separate,
                ..Default::default()
            },
        )
        .map_err(JsErrorBox::from_err)?;
    Ok(out.into_source().text)
}

pub struct OpValues(pub Vec<f64>);

#[op2(fast)]
fn op_set(state: &mut OpState, #[smi] index: u32, value: f64) {
    state.borrow_mut::<OpValues>().0[index as usize] = value;
}

deno_core::extension!(spike, ops = [op_set]);

#[derive(Debug, Default, Clone, Copy)]
pub struct LoadTimes {
    pub create: Duration,
    pub load: Duration,
    pub evaluate: Duration,
}

pub struct Script {
    pub rt: JsRuntime,
    // Declared after `rt` so that it is dropped last.
    tokio: tokio::runtime::Runtime,
}

impl Script {
    pub fn new(cache: Option<Cache>) -> Self {
        let tokio = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        // deno_core aborts the process if V8 posts a delayed task for an isolate that was created
        // outside a tokio runtime.
        let mut rt = tokio.block_on(async {
            JsRuntime::new(RuntimeOptions {
                module_loader: Some(Rc::new(Loader { cache })),
                extensions: vec![spike::init()],
                create_params: Some(v8::CreateParams::default().heap_limits(0, HEAP_LIMIT)),
                ..Default::default()
            })
        });
        rt.op_state()
            .borrow_mut()
            .put(OpValues(vec![0.0; crate::project::CALLBACKS]));
        let handle = rt.v8_isolate().thread_safe_handle();
        // Stop the script and allow headroom for unwinding, instead of aborting the process.
        rt.add_near_heap_limit_callback(move |current, _| {
            handle.terminate_execution();
            current * 2
        });
        Self { rt, tokio }
    }

    pub fn load(dir: &Path, cache: Option<Cache>) -> Result<(Self, LoadTimes), String> {
        let mut times = LoadTimes::default();
        let t = Instant::now();
        let mut this = Self::new(cache);
        times.create = t.elapsed();
        let main = ModuleSpecifier::from_file_path(dir.join("main.ts")).unwrap();
        let t = Instant::now();
        let id = this
            .tokio
            .block_on(this.rt.load_main_es_module(&main))
            .map_err(|e| e.to_string())?;
        times.load = t.elapsed();
        let t = Instant::now();
        this.tokio.block_on(async {
            let done = this.rt.mod_evaluate(id);
            this.rt
                .run_event_loop(Default::default())
                .await
                .map_err(|e| e.to_string())?;
            done.await.map_err(|e| e.to_string())
        })?;
        times.evaluate = t.elapsed();
        Ok((this, times))
    }

    /// Runs pending microtasks, timers and V8 housekeeping once, without blocking.
    pub fn pump(&mut self) -> Result<(), String> {
        self.tokio.block_on(async {
            // Gives delayed V8 tasks on this runtime a chance to run.
            tokio::task::yield_now().await;
            std::future::poll_fn(|cx| match self.rt.poll_event_loop(cx, Default::default()) {
                std::task::Poll::Ready(Err(e)) => std::task::Poll::Ready(Err(e.to_string())),
                _ => std::task::Poll::Ready(Ok(())),
            })
            .await
        })
    }

    pub fn function(&mut self, name: &'static str) -> v8::Global<v8::Function> {
        let value = self.rt.execute_script("<get>", name).unwrap();
        deno_core::scope!(scope, self.rt);
        let local = v8::Local::new(scope, value);
        let function: v8::Local<v8::Function> = local.try_into().unwrap();
        v8::Global::new(scope, function)
    }

    /// Calls a function with the frame's inputs. Returns false if it threw or was terminated.
    pub fn call(&mut self, f: &v8::Global<v8::Function>, t: f64, m: f64) -> bool {
        deno_core::scope!(scope, self.rt);
        let f = v8::Local::new(scope, f);
        let this = v8::undefined(scope).into();
        let args = [
            v8::Number::new(scope, t).into(),
            v8::Number::new(scope, m).into(),
        ];
        f.call(scope, this, &args).is_some()
    }

    pub fn out_array(&mut self) -> v8::Global<v8::Value> {
        self.rt.execute_script("<out>", "out").unwrap()
    }

    pub fn copy_out(&mut self, array: &v8::Global<v8::Value>, buffer: &mut [u8]) {
        deno_core::scope!(scope, self.rt);
        let local = v8::Local::new(scope, array);
        let view: v8::Local<v8::ArrayBufferView> = local.try_into().unwrap();
        view.copy_contents(buffer);
    }

    /// The expensive alternative: one Rust-to-JS call per callback.
    pub fn call_each(&mut self, callbacks: &v8::Global<v8::Value>, out: &mut [f64]) {
        deno_core::scope!(scope, self.rt);
        let local = v8::Local::new(scope, callbacks);
        let array: v8::Local<v8::Array> = local.try_into().unwrap();
        let this: v8::Local<v8::Value> = v8::undefined(scope).into();
        for (i, slot) in out.iter_mut().enumerate() {
            v8::scope!(let scope, scope);
            let f: v8::Local<v8::Function> = array
                .get_index(scope, i as u32)
                .unwrap()
                .try_into()
                .unwrap();
            if let Some(v) = f.call(scope, this, &[]) {
                *slot = v.number_value(scope).unwrap_or(0.0);
            }
        }
    }
}
