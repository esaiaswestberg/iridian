//! Generates a 50-module TypeScript project registering 1,000 distinct callbacks.

use std::{fmt::Write, fs, path::Path};

pub const MODULES: usize = 50;
pub const CALLBACKS: usize = 1000;

const SDK: &str = r#"
const ops = (globalThis as any).Deno.core.ops
export class Signal<T> { constructor(private current: T) {} get value(): T { return this.current } push(v: T) { this.current = v } }
export const time = new Signal<number>(0)
export const master = new Signal<number>(0)
type Callback = () => number
const callbacks: Callback[] = []
const heavy: (() => { r: number; g: number; b: number })[] = []
export const set = (fn: Callback): void => { callbacks.push(fn) }
export const setColor = (fn: () => { r: number; g: number; b: number }): void => { heavy.push(fn) }
const out = new Float64Array(1000)
const g = globalThis as any
g.out = out
g.callbacks = callbacks
g.push = (t: number, m: number) => { time.push(t); master.push(m) }
g.tickBatch = (t: number, m: number) => {
  g.push(t, m)
  for (let i = 0; i < callbacks.length; i++) { try { out[i] = callbacks[i]!() } catch { /* keep the last value */ } }
}
g.tickOps = (t: number, m: number) => {
  g.push(t, m)
  for (let i = 0; i < callbacks.length; i++) { try { ops.op_set(i, callbacks[i]!()) } catch { /* keep the last value */ } }
}
g.tickAlloc = (t: number, m: number) => {
  g.push(t, m)
  for (let i = 0; i < heavy.length; i++) { const c = heavy[i]!(); out[i] = c.r + c.g + c.b }
}
g.modules = () => g.loaded
"#;

pub fn generate(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join("sdk.ts"), SDK).unwrap();
    let mut main = String::new();
    // main.ts and sdk.ts count towards the total.
    let modules = MODULES - 2;
    for m in 0..modules {
        writeln!(main, "import './part{m}'").unwrap();
        let mut s = String::from("import { master, set, setColor, time } from './sdk'\n");
        if m > 0 {
            writeln!(
                s,
                "import {{ type Look as Previous, gain as before }} from './part{}'",
                m - 1
            )
            .unwrap();
            s.push_str("export const previous: Partial<Previous> = {}\n");
        } else {
            s.push_str("const before: number = 1\n");
        }
        s.push_str(
            "export interface Look { id: string; level: number; tags?: readonly string[] }\n",
        );
        writeln!(s, "export const gain: number = (before + {m}) % 7").unwrap();
        for c in (0..CALLBACKS).filter(|c| c % modules == m) {
            writeln!(
                s,
                "const look{c}: Look = {{ id: 'look{c}', level: {c}, tags: ['wash', 'front'] as const }}\n\
                 set((): number => master.value * {c} + look{c}.level + Math.sin(time.value + {c}) * gain)\n\
                 setColor(() => {{\n  const [r, g, b] = [look{c}.level, 2, 3].map((v: number) => v * master.value) as [number, number, number]\n  return {{ ...{{ r, g, b }}, g: g + {c} }}\n}})\n"
            ).unwrap();
        }
        fs::write(dir.join(format!("part{m}.ts")), s).unwrap();
    }
    fs::write(dir.join("main.ts"), main).unwrap();
}
