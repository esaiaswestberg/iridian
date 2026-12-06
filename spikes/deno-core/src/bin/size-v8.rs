//! The smallest program that runs V8, to measure what it adds to the binary.

use deno_core::{JsRuntime, RuntimeOptions};

fn main() {
    let tokio = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    tokio.block_on(async {
        let mut rt = JsRuntime::new(RuntimeOptions::default());
        rt.execute_script(
            "<size>",
            "let s = 0; for (let i = 0; i < 1e7; i++) s += i; s",
        )
        .unwrap();
    });
    println!("ok");
}
