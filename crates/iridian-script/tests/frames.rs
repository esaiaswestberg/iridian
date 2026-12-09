//! What scripts do after they have loaded.

use std::{
    fs,
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};

use iridian_core::{
    control::{ControlInput, ControlValue, LightColor, Point},
    playback::Moment,
    show::Value,
};
use iridian_fixtures::AttributeValue;
use iridian_script::{
    FRAME_BUDGET, FRAME_LIMIT, FrameUpdate, Input, LOAD_LIMIT, LogEntry, MidiState, OscState,
    OscValue, Script, ScriptOptions, Ticker, TranspileCache,
};

/// A script that has loaded. Time only passes when it is told to.
struct Show {
    _dir: tempfile::TempDir,
    script: Script,
    ticker: Ticker,
    updates: mpsc::Receiver<FrameUpdate>,
    log: Arc<Mutex<Vec<LogEntry>>>,
    frame: u64,
    inputs: u64,
}

impl Show {
    /// Has all the time it needs, as CI can be slow and even freeze for a while.
    fn new(code: &str) -> Self {
        Self::with_limits(code, Duration::from_secs(60), Duration::MAX)
    }

    /// Functions that get stuck are stopped, as they normally are.
    fn impatient(code: &str) -> Self {
        Self::with_limits(code, FRAME_LIMIT, Duration::MAX)
    }

    fn with_limits(code: &str, frame_limit: Duration, frame_budget: Duration) -> Self {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("src")).unwrap();
        let code = format!(
            "import * as sdk from '@iridian-dmx/sdk'; import {{ Dimmer }} from '@iridian-dmx/fixtures-generic'
const {{ computed, fixture, group, onChange, signal, surface }} = sdk
const front = fixture(Dimmer, {{ id: 'front', universe: 1, address: 1 }})
{code}"
        );
        fs::write(dir.path().join("src/main.ts"), code).unwrap();
        let log: Arc<Mutex<Vec<LogEntry>>> = Arc::default();
        let (tx, loaded) = mpsc::channel();
        let options = ScriptOptions {
            project: dir.path().into(),
            entry: "src/main.ts".into(),
            cache: TranspileCache::default(),
            code: None,
            load_limit: LOAD_LIMIT,
            frame_limit,
            frame_budget,
            now: Arc::new(Default::default),
            kept: Arc::new(|_, _| None),
            midi: Arc::new(|_| MidiState::default()),
            osc: Arc::new(|_| None),
            audio: Arc::new(Arc::default),
            log: Arc::new({
                let log = log.clone();
                move |entry| log.lock().unwrap().push(entry)
            }),
        };
        let script = Script::start(options, move |result| drop(tx.send(result))).unwrap();
        let loaded = loaded.recv_timeout(Duration::from_secs(20)).unwrap();
        loaded.unwrap();
        let (tx, updates) = mpsc::channel();
        let ticker = script.run(move |update| drop(tx.send(update)), |_| {});
        Self {
            _dir: dir,
            script,
            ticker,
            updates,
            log,
            frame: 0,
            inputs: 0,
        }
    }

    /// Computes the next frame. There are ten per second.
    fn next(&mut self) -> FrameUpdate {
        self.frame += 1;
        self.ticker.tick(Moment {
            time: Duration::from_millis(self.frame * 100),
            ..Moment::default()
        });
        self.updates.recv_timeout(Duration::from_secs(10)).unwrap()
    }

    fn operate(&mut self, control: usize, input: ControlInput) {
        self.inputs += 1;
        self.script.inbox().push(Input::Control {
            control,
            seq: self.inputs,
            input,
        });
    }

    fn set(&mut self, control: usize, value: ControlValue) {
        self.operate(control, ControlInput::Set { value });
    }

    /// What has been logged since the last time.
    fn logged(&self) -> Vec<String> {
        let log = std::mem::take(&mut *self.log.lock().unwrap());
        log.into_iter().map(|entry| entry.message).collect()
    }
}

fn dimmer(update: &FrameUpdate) -> f32 {
    match update.values[0].1.value.clone() {
        Value::Attribute(AttributeValue::Scalar(value)) => value,
        value => panic!("{value:?}"),
    }
}

#[test]
fn signals_can_be_read_written_and_derived() {
    let show = Show::new(
        "let computations = 0
        const a = signal(1), b = signal(2)
        const sum = computed(() => { computations++; return a.value + b.value })
        const text = computed(() => `sum is ${sum.value}`)
        console.log(text.value, text.value, computations)
        a.value = 5
        console.log(text.value, computations)
        a.value = 5
        signal(0).value = 1
        console.log(text.value, computations)
        // It does not depend on what it did not read.
        const either = computed(() => a.value > 3 ? 'big' : b.value)
        console.log(either.value)
        b.value = 1
        console.log(either.value, a.value = 2, either.value)",
    );
    assert_eq!(
        show.logged(),
        [
            "sum is 3 sum is 3 1",
            "sum is 7 2",
            "sum is 7 2",
            "big",
            "big 2 1"
        ]
    );
}

#[test]
fn wrong_uses_of_signals_are_errors() {
    let show = Show::new(
        "const a = signal(1)
        const writes = computed(() => a.value = 2)
        const self: { value: number } = computed(() => self.value + 1)
        const fails = computed(() => { if (a.value === 1) throw new Error('oops'); return a.value })
        const tell = (f: () => unknown) => { try { console.log(f()) } catch (e) { console.log((e as Error).message) } }
        tell(() => writes.value)
        tell(() => self.value)
        tell(() => fails.value)
        tell(() => a.value)
        a.value = 3
        // Nothing is left over from that.
        tell(() => fails.value)
        tell(() => computed('a' as any))
        tell(() => onChange(1 as any, () => {}))
        tell(() => onChange(a, 1 as any))",
    );
    assert_eq!(
        show.logged(),
        [
            "A computed signal must not change other signals",
            "A computed signal depends on itself",
            "oops",
            "1",
            "3",
            "computed() needs a function, not \"a\"",
            "onChange() needs a signal or a function, not 1",
            "This must be a function, not 1",
        ]
    );
}

#[test]
fn handlers_are_called_once_per_frame_with_the_final_value() {
    let mut show = Show::new(
        "const a = signal(1), b = signal(10)
        a.onChange((v, prev) => console.log('a', v, prev))
        onChange(() => a.value + b.value, (v, prev) => console.log('sum', v, prev))
        onChange(() => a.value > 0, (v) => console.log('positive', v))
        const stop = b.onChange(() => console.log('never'))
        stop()
        a.value = 2; a.value = 3; b.value = 20
        console.log('loaded')",
    );
    show.next();
    assert_eq!(show.logged(), ["loaded", "a 3 1", "sum 23 11"]);
    show.next();
    assert_eq!(show.logged(), [""; 0]);
}

#[test]
fn handlers_see_what_other_handlers_change() {
    let mut show = Show::new(
        "const a = signal(0), b = signal(0)
        b.onChange((v) => console.log('b', v, a.value))
        a.onChange((v) => { b.value = v * 2 })
        a.value = 1",
    );
    show.next();
    assert_eq!(show.logged(), ["b 2 1"]);

    let mut show = Show::new(
        "const a = signal(0), b = signal(0)
        onChange(a, (v) => { b.value = v + 1 })
        onChange(b, (v) => { a.value = v + 1 })
        a.value = 1",
    );
    show.next();
    let logged = show.logged();
    assert!(
        logged.len() == 1 && logged[0].contains("without end"),
        "{logged:?}"
    );
}

#[test]
fn everything_in_a_frame_sees_the_same_values() {
    // The first function changes what the others read.
    let mut show = Show::new(
        "const second = fixture(Dimmer, { id: 'second', universe: 1, address: 2 })
        const third = fixture(Dimmer, { id: 'third', universe: 1, address: 3 })
        const a = signal(0)
        const twice = computed(() => a.value * 2)
        front.dimmer.set(() => { a.value += 0.1; return a.value })
        second.dimmer.set(() => twice.value / 2)
        third.dimmer.set(a)",
    );
    let mut last = -1.0;
    for _ in 0..5 {
        let update = show.next();
        let values: Vec<_> = update
            .values
            .iter()
            .map(|(_, value)| value.clone())
            .collect();
        assert!(
            values.len() == 3 && values.iter().all(|v| *v == values[0]),
            "{values:?}"
        );
        assert!(dimmer(&update) > last);
        last = dimmer(&update);
    }
}

#[test]
fn handlers_run_before_functions() {
    let mut show = Show::new(
        "const a = signal(0.5), b = signal(0)
        a.onChange((v) => { b.value = v })
        front.dimmer.set(() => b.value)
        a.value = 0.75",
    );
    assert_eq!(dimmer(&show.next()), 0.75);
}

#[test]
fn a_handler_that_throws_or_hangs_does_not_affect_others() {
    let mut show = Show::impatient(
        "const a = signal(0)
        a.onChange((v) => { if (v === 1) throw new Error('oops') })
        a.onChange((v) => { if (v === 2) for (;;) {} })
        a.onChange((v) => { console.log('third', v) })
        const slow = computed(() => { if (a.value === 3) for (;;) {} return 1 })
        slow.onChange(() => {})
        front.dimmer.set(() => { a.value += 1; return 0 })",
    );
    // More than it counts up to, as frames that are interrupted do not count.
    for _ in 0..8 {
        show.next();
    }
    let logged = show.logged();
    let third: Vec<_> = logged.iter().filter(|l| l.starts_with("third")).collect();
    assert_eq!(
        third[..4],
        ["third 1", "third 2", "third 3", "third 4"],
        "{logged:?}"
    );
    let others: Vec<_> = logged.iter().filter(|l| !l.starts_with("third")).collect();
    let hung = "This took more than 250 ms, so it was stopped: an onChange handler. It is not called again until the code changes";
    assert_eq!(
        others,
        ["Error: oops. This is in an onChange handler", hung, hung]
    );
}

#[test]
fn timers_follow_the_time_of_frames() {
    let mut show = Show::new(
        "const log = (what: string) => () => console.log(what)
        setTimeout(log('500'), 500)
        setTimeout(log('b'), 200)
        setTimeout(log('a'), 100)
        setTimeout(log('next'))
        const never = setTimeout(log('never'), 100)
        clearTimeout(never)
        clearTimeout(undefined)
        clearTimeout(12345)
        let n = 0
        const id = setInterval(() => {
            console.log('every 250')
            if (++n === 3) clearInterval(id)
        }, 250)
        setTimeout(() => setTimeout(log('nested')), 600)",
    );
    let expected = [
        (2, "a"),
        (3, "b"),
        (4, "every 250"),
        (6, "500"),
        (6, "every 250"),
        (8, "nested"),
        (9, "every 250"),
    ];
    // Delays count from the first frame, which is also the first chance to call anything.
    show.next();
    assert_eq!(show.logged(), ["next"]);
    for frame in 2..15 {
        show.next();
        let now = expected.iter().filter(|(at, _)| *at == frame);
        let now: Vec<_> = now.map(|(_, what)| *what).collect();
        assert_eq!(show.logged(), now, "frame {frame}");
    }
}

#[test]
fn intervals_do_not_catch_up() {
    let mut show = Show::new("setInterval(() => console.log('tick'), 10)");
    show.next();
    show.logged();
    show.frame += 100;
    show.next();
    assert_eq!(show.logged(), ["tick"]);
    show.next();
    assert_eq!(show.logged(), ["tick"]);
}

#[test]
fn timers_that_fail_do_not_affect_others() {
    let mut show = Show::impatient(
        "setTimeout(() => { throw new Error('oops') })
        setInterval(() => { for (;;) {} })
        setTimeout(() => console.log('fine'))
        const tell = (f: () => unknown) => { try { f() } catch (e) { console.log((e as Error).message) } }
        tell(() => setTimeout('code' as any))
        tell(() => setTimeout(() => {}, '1' as any))",
    );
    for _ in 0..3 {
        show.next();
    }
    assert_eq!(
        show.logged(),
        [
            "This must be a function, not \"code\"",
            "The delay of setTimeout must be a number, not \"1\"",
            "Error: oops. This is in a setTimeout function",
            "This took more than 250 ms, so it was stopped: a setInterval function. It is not called again until the code changes",
            "fine",
        ]
    );
}

#[test]
fn promises_can_wait_for_timers() {
    let mut show = Show::new(
        "const wait = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms))
        const run = async () => { await wait(200); front.dimmer.set(0.5); await wait(200); console.log('done') }
        void run()",
    );
    let mut lit = 0;
    for frame in 1..=10 {
        let update = show.next();
        if lit == 0 && !update.values.is_empty() {
            assert_eq!(dimmer(&update), 0.5);
            lit = frame;
        }
    }
    assert_eq!(lit, 3);
    assert_eq!(show.logged(), ["done"]);
}

#[test]
fn frames_that_take_too_long_are_warned_about() {
    let is_expected = |LogEntry {
                           message, location, ..
                       }: &LogEntry| {
        message.starts_with("The code takes ")
            && message.contains(" ms per frame, which is more than 5.0 ms. ")
            && message.ends_with(" ms of that is for the function that sets the dimmer of 'second'")
            && location.as_ref().is_some_and(|location| location.line == 7)
    };
    // CI can be so slow that something else takes the longest, but hardly every time.
    let mut others = Vec::new();
    while others.len() < 5 {
        let warning = warning_about_slow_frames();
        if is_expected(&warning) {
            return;
        }
        others.push(warning);
    }
    panic!("{others:?}");
}

/// The only one there is.
fn warning_about_slow_frames() -> LogEntry {
    let mut show = Show::with_limits(
        "const second = fixture(Dimmer, { id: 'second', universe: 1, address: 2 })
        const work = (ms: number) => { const end = Date.now() + ms; while (Date.now() < end) {} }
        front.dimmer.set(() => { work(1); return 0 })
        second.dimmer.set(() => { work(50); return 0 })",
        Duration::from_secs(60),
        FRAME_BUDGET,
    );
    show.next();
    // Once may be for any reason.
    show.next();
    assert_eq!(show.logged(), [""; 0]);
    for _ in 0..10 {
        show.next();
    }
    let mut log = std::mem::take(&mut *show.log.lock().unwrap());
    assert_eq!(log.len(), 1, "{log:?}");
    log.remove(0)
}

#[test]
fn typed_arrays_that_are_no_longer_used_do_not_count() {
    let mut show =
        Show::new("front.dimmer.set(() => { new Float64Array(8 << 20).fill(1); return 1 })");
    for _ in 0..20 {
        show.next();
    }
    assert_eq!(show.logged(), [""; 0]);
}

fn number(value: f64) -> ControlValue {
    ControlValue::Number(value)
}

#[test]
fn faders_drive_fixtures() {
    let mut show = Show::new(
        "const main = surface('Main')
        const master = main.fader('Master', { at: [0, 0], default: 0.5 })
        const speed = main.fader('Speed', { at: [1, 0], range: [60, 180] })
        const turns = main.encoder('Turns', { at: [2, 0], range: null })
        front.dimmer.set(master)
        master.onChange((v, prev) => console.log('master', v, prev, speed.value))
        console.log(master.value, speed.value, turns.value, master.label, speed.range)",
    );
    assert_eq!(dimmer(&show.next()), 0.5);
    assert_eq!(show.logged(), ["0.5 60 0 Master [60, 180]"]);
    // Both at once, so handlers see both.
    show.set(0, number(0.25));
    show.set(1, number(100.0));
    let update = show.next();
    assert_eq!(dimmer(&update), 0.25);
    assert_eq!(update.controls, [(0, number(0.25)), (1, number(100.0))]);
    assert_eq!(update.last_input, 2);
    assert_eq!(show.logged(), ["master 0.25 0.5 100"]);
    // It was not changed again.
    assert_eq!(show.next().controls, []);
}

#[test]
fn code_can_move_controls() {
    let mut show = Show::new(
        "const main = surface('Main')
        const a = main.fader('A', { at: [0, 0] })
        const b = main.fader('B', { at: [1, 0] })
        a.onChange((v) => { b.value = v * 10 })
        b.value = 0.5
        const tell = (f: () => unknown) => { try { f() } catch (e) { console.log((e as Error).message) } }
        tell(() => { a.value = 'x' as any })
        tell(() => { a.value = NaN })
        console.log(a.value, b.value)",
    );
    assert_eq!(
        show.logged(),
        [
            "The value of 'A' on surface 'Main' must be a number, not \"x\"",
            "The value of 'A' on surface 'Main' must be a number, not NaN",
            "0 0.5"
        ]
    );
    assert_eq!(show.next().controls, []);
    show.set(0, number(0.02));
    let update = show.next();
    assert_eq!(update.controls, [(0, number(0.02)), (1, number(0.2))]);
    // Values stay in range.
    show.set(0, number(0.7));
    assert_eq!(show.next().controls, [(0, number(0.7)), (1, number(1.0))]);
}

#[test]
fn nonsense_faders_are_errors() {
    let show = Show::new(
        "const main = surface('Main')
        const tell = (f: () => unknown) => { try { f() } catch (e) { console.log((e as Error).message) } }
        tell(() => main.fader('A', { at: [0, 0], range: [1, 0] }))
        tell(() => main.fader('A', { at: [0, 0], range: [0, 1], default: 2 }))
        tell(() => main.fader('A', { at: [0, 0], step: 0 }))
        tell(() => main.encoder('A', { at: [0, 0], range: [0, Infinity] }))
        tell(() => (main as any).fader('A'))
        setTimeout(() => tell(() => main.fader('A', { at: [0, 0] })))",
    );
    let mut show = show;
    show.next();
    assert_eq!(
        show.logged(),
        [
            "The range of 'A' on surface 'Main' must go from a lower to a higher number, not from 1 to 0",
            "The default of 'A' on surface 'Main' must be from 0 to 1, not 2",
            "The step of 'A' on surface 'Main' must be more than 0, not 0",
            "The range of 'A' on surface 'Main' must go from a lower to a higher number, not from 0 to Infinity",
            "'A' on surface 'Main' needs options that say where it is, such as { at: [0, 0] }",
            "'A' comes too late. Add controls while the code loads",
        ]
    );
}

fn press(pressed: bool) -> ControlInput {
    ControlInput::Press { pressed }
}

#[test]
fn buttons_flash_toggle_and_trigger() {
    let mut show = Show::new(
        "const main = surface('Main')
        const flash = main.button('Flash', { at: [0, 0] })
        const toggle = main.button('Toggle', { at: [1, 0], mode: 'toggle', default: true })
        const trigger = main.button('Trigger', { at: [2, 0], mode: 'trigger' })
        for (const button of [flash, toggle, trigger]) {
            // Both see what all buttons have been changed to.
            const tell = (what: string) => console.log(button.label, what, flash.value, toggle.value)
            button.onPress(() => tell('pressed'))
            button.onRelease(() => tell('released'))
        }
        trigger.onPress(() => { throw new Error('Oh no') })
        const stop = trigger.onPress(() => console.log('only once'))
        trigger.onPress(() => stop())
        flash.onChange((on) => console.log('changed', on))
        front.dimmer.set(() => flash.value ? 1 : 0)",
    );
    let bool = ControlValue::Bool;
    for control in [2, 0, 1] {
        show.operate(control, press(true));
    }
    let update = show.next();
    assert_eq!(dimmer(&update), 1.0);
    assert_eq!(update.controls, [(0, bool(true)), (1, bool(false))]);
    assert_eq!(
        show.logged()[..2],
        [
            "Trigger pressed true false",
            "Error: Oh no. This is in an onPress handler"
        ],
        "handlers are independent"
    );
    for control in [2, 0, 1] {
        show.operate(control, press(false));
    }
    let update = show.next();
    assert_eq!(dimmer(&update), 0.0);
    assert_eq!(update.controls, [(0, bool(false)), (1, bool(false))]);
    show.operate(2, press(true));
    show.next();
    assert!(!show.logged().contains(&"only once".to_string()));
    // A tap that is shorter than a frame is not missed.
    show.operate(0, press(true));
    show.operate(0, press(false));
    let update = show.next();
    assert_eq!((dimmer(&update), update.last_input), (1.0, 8));
    let update = show.next();
    assert_eq!((dimmer(&update), update.last_input), (0.0, 9));
    assert_eq!(
        show.logged(),
        [
            "Flash pressed true false",
            "changed true",
            "Flash released false false",
            "changed false"
        ]
    );
}

#[test]
fn code_can_press_buttons() {
    let mut show = Show::new(
        "const main = surface('Main')
        const flash = main.button('Flash', { at: [0, 0] })
        const toggle = main.button('Toggle', { at: [1, 0], mode: 'toggle' })
        const trigger = main.button('Trigger', { at: [2, 0], mode: 'trigger' })
        trigger.onPress(() => { flash.press(); toggle.press() })
        trigger.onRelease(() => { flash.release(); toggle.release(); toggle.value = false })
        flash.onPress(() => console.log('flash'))
        front.dimmer.set(() => (flash.value ? 0.5 : 0) + (toggle.value ? 0.25 : 0))
        const tell = (f: () => unknown) => { try { f() } catch (e) { console.log((e as Error).message) } }
        tell(() => { toggle.value = 1 as any })
        tell(() => main.button('X', { at: [0, 0], mode: 'x' as any }))
        tell(() => trigger.onPress(5 as any))",
    );
    assert_eq!(
        show.logged(),
        [
            "The value of 'Toggle' on surface 'Main' must be true or false, not 1",
            "The mode of 'X' on surface 'Main' must be 'flash', 'toggle' or 'trigger', not \"x\"",
            "This must be a function, not 5"
        ]
    );
    show.operate(2, press(true));
    assert_eq!(dimmer(&show.next()), 0.75);
    assert_eq!(show.logged(), ["flash"]);
    show.operate(2, press(false));
    assert_eq!(dimmer(&show.next()), 0.0);
}

#[test]
fn areas_colours_and_options_have_values() {
    let mut show = Show::new(
        "const main = surface('Main')
        const pos = main.xy('Pos', { at: [0, 0], x: [-180, 180], y: [0, 90] })
        const tint = main.colorPicker('Tint', { at: [1, 0] })
        const pick = main.select('Pick', { at: [2, 0], options: ['a', 'b', 'c'] })
        const state = () => console.log(pos.value, tint.value.blue, tint.value.emitters, pick.value)
        state()
        for (const control of [pos, tint, pick] as any[]) control.onChange(() => state())
        pos.value = { x: 0, y: 45 }
        tint.value = '#fff'
        main.button('Set', { at: [3, 0] }).onPress(() => {
            pos.value = { x: 500, y: 1 }
            tint.value = sdk.color('red').with({ uv: 1 })
            pick.value = 'c'
        })
        const tell = (f: () => unknown) => { try { f() } catch (e) { console.log((e as Error).message) } }
        tell(() => { pos.value = 5 as any })
        tell(() => { pos.value = { x: 1 } as any })
        tell(() => { tint.value = 'gravy' as any })
        tell(() => { pick.value = 'd' as any })
        tell(() => main.select('X', { at: [0, 0], options: [] }))
        tell(() => main.select('X', { at: [0, 0], options: ['a', 'a'] }))
        tell(() => main.select('X', { at: [0, 0], options: ['a'], default: 'b' as any }))
        tell(() => main.xy('X', { at: [0, 0], default: { x: 2, y: 0 } }))",
    );
    assert_eq!(
        show.logged(),
        [
            "{ x: 0, y: 45 } 1 {} a",
            "The value of 'Pos' on surface 'Main' must be like { x: 0, y: 0 }, not 5",
            "The y of 'Pos' on surface 'Main' must be a number, not undefined",
            "A colour must be a name such as 'red' or a code such as '#ff8800', not \"gravy\"",
            "The value of 'Pick' on surface 'Main' must be one of its options, not \"d\"",
            "The options of 'X' on surface 'Main' must be texts, such as ['a', 'b'], not []",
            "'X' on surface 'Main' has the same option twice",
            "The default of 'X' on surface 'Main' must be one of its options, not \"b\"",
            "The default of 'X' on surface 'Main' (x) must be from 0 to 1, not 2",
        ]
    );
    // Setting them to what they were is no change.
    assert_eq!(show.next().controls, []);
    show.set(0, ControlValue::Point(Point { x: 1.0, y: 2.0 }));
    show.set(2, ControlValue::Text("b".into()));
    show.next();
    assert_eq!(show.logged(), ["{ x: 1, y: 2 } 1 {} b"; 2]);
    let blue = LightColor {
        blue: 0.5,
        ..LightColor::default()
    };
    show.set(1, ControlValue::Color(blue.clone()));
    let update = show.next();
    assert_eq!(update.controls, [(1, ControlValue::Color(blue))]);
    assert_eq!(show.logged(), ["{ x: 1, y: 2 } 0.5 {} b"]);
    show.operate(3, press(true));
    let red = LightColor {
        red: 1.0,
        emitters: [("uv".into(), 1.0)].into(),
        ..LightColor::default()
    };
    assert_eq!(
        show.next().controls[..3],
        [
            (0, ControlValue::Point(Point { x: 180.0, y: 1.0 })),
            (1, ControlValue::Color(red)),
            (2, ControlValue::Text("c".into())),
        ]
    );
}

#[test]
fn midi_devices_are_signals_and_events() {
    let mut show = Show::new(
        "const { midi } = sdk
const pad = midi('Pad')
console.log(pad === midi('Pad'), pad.cc(1, 2) === pad.cc(1, 2), pad.cc(1, 2).value, pad.pitchBend(3).value)
const other = midi('Other')
pad.note(2, 60).onPress((v) => console.log('press', v))
pad.note(2, 60).onRelease(() => console.log('release'))
pad.onMessage(({ data, ...message }) => console.log(message))
other.cc(1, 2).onChange((v) => console.log('other', v))
pad.connected.onChange((v) => console.log('connected', v))
front.dimmer.set(pad.cc(1, 2))",
    );
    assert_eq!(show.logged(), ["true true 0 0.5"]);
    let send = |show: &Show, device, data: &[u8], again| {
        let data = data.to_vec();
        show.script.inbox().push(Input::Midi {
            device,
            data,
            again,
            seq: 0,
        });
    };
    let connect = |show: &Show, connected| {
        show.script.inbox().push(Input::MidiConnected {
            device: 0,
            connected,
        });
    };

    send(&show, 0, &[0xB0, 2, 127], false);
    send(&show, 1, &[0xB0, 2, 0], false);
    let update = show.next();
    assert_eq!(dimmer(&update), 1.0);
    assert_eq!(
        show.logged(),
        ["{ type: \"cc\", channel: 1, controller: 2, value: 127 }"]
    );
    send(&show, 1, &[0xB0, 2, 127], true);
    show.next();
    assert_eq!(show.logged(), ["other 1"]);

    // However short a tap is, it is noticed in two frames.
    send(&show, 0, &[0x91, 60, 127], false);
    send(&show, 0, &[0x91, 60, 0], false);
    show.next();
    let pressed = [
        "press 1",
        "{ type: \"noteOn\", channel: 2, note: 60, velocity: 127 }",
    ];
    assert_eq!(show.logged(), pressed);
    show.next();
    let released = [
        "release",
        "{ type: \"noteOff\", channel: 2, note: 60, velocity: 0 }",
    ];
    assert_eq!(show.logged(), released);

    // What has happened before the code was loaded is no event.
    send(&show, 0, &[0x91, 60, 127], true);
    show.next();
    assert!(show.logged().is_empty());
    // What is held when it is unplugged is let go of.
    connect(&show, true);
    show.next();
    assert_eq!(show.logged(), ["connected true"]);
    connect(&show, false);
    show.next();
    assert_eq!(show.logged(), ["release", "connected false"]);

    for message in [
        &[0xE0, 0, 64][..],
        &[0xC0, 5],
        &[0xD0, 6],
        &[0xA0, 7, 8],
        &[0xF0, 1, 0xF7],
        &[0xFA],
    ] {
        send(&show, 0, message, false);
    }
    show.next();
    let others = [
        "{ type: \"pitchBend\", channel: 1, value: 8192 }",
        "{ type: \"programChange\", channel: 1, program: 5 }",
        "{ type: \"aftertouch\", channel: 1, value: 6 }",
        "{ type: \"noteAftertouch\", channel: 1, note: 7, value: 8 }",
        "{ type: \"sysex\" }",
        "{ type: \"other\" }",
    ];
    assert_eq!(show.logged(), others);
}

#[test]
fn osc_messages_are_signals_and_events() {
    let mut show = Show::new(
        "const { osc } = sdk
osc('/level').onChange((v) => console.log('level', v))
for (const pattern of ['/cue/*/go', '/cue/?', '/cue/{one,two}', '/cue/[a-c]x', '/cue/[!a]y', '/cue/1.5']) {
  osc.on(pattern, ({ address, args }) => console.log(pattern, address, args))
}
front.dimmer.set(osc('/level'))",
    );
    let send = |show: &Show, address: &str, args: &[OscValue], again| {
        show.script.inbox().push(Input::Osc {
            address: address.into(),
            message: OscState {
                args: args.to_vec(),
                from: "127.0.0.1:1".into(),
            },
            again,
            seq: 0,
        });
    };
    let number = |n: f64| [OscValue::Number(n)];
    send(&show, "/level", &number(0.5), false);
    assert_eq!(dimmer(&show.next()), 0.5);
    assert_eq!(show.logged(), ["level 0.5"]);
    send(&show, "/level", &[OscValue::Bool(true)], true);
    send(&show, "/level", &[OscValue::Text("x".into())], false);
    send(&show, "/level", &number(f64::NAN), false);
    send(&show, "/level", &number(f64::INFINITY), false);
    assert_eq!(dimmer(&show.next()), 1.0);
    show.logged();
    // However short a tap is, it is noticed in two frames.
    send(&show, "/level", &number(0.0), false);
    send(&show, "/level", &number(1.0), false);
    assert_eq!(dimmer(&show.next()), 0.0);
    assert_eq!(dimmer(&show.next()), 1.0);
    show.logged();

    for (address, pattern) in [
        ("/cue/12/go", "/cue/*/go"),
        ("/cue//go", "/cue/*/go"),
        ("/cue/7", "/cue/?"),
        ("/cue/two", "/cue/{one,two}"),
        ("/cue/bx", "/cue/[a-c]x"),
        ("/cue/by", "/cue/[!a]y"),
        ("/cue/1.5", "/cue/1.5"),
    ] {
        send(&show, address, &number(1.0), false);
        show.next();
        assert_eq!(show.logged(), [format!("{pattern} {address} [1]")]);
    }
    for address in [
        "/cue/1/2/go",
        "/cue/three",
        "/cue/dx",
        "/cue/ay",
        "/cue/1x5",
        "/x/cue/7",
    ] {
        send(&show, address, &[], false);
    }
    show.next();
    assert_eq!(show.logged(), [""; 0]);
}
