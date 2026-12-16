// Runs before any other code, to set up what scripts can use.
;(() => {
  'use strict'
  const { ops } = globalThis.Deno.core

  // Calls can go through a lot of the SDK.
  Error.stackTraceLimit = 30

  /** The place in the project that called Iridian, as [url, line, column]. */
  const caller = () => place ?? locate(new Error().stack)
  /** That place, if it is already known. Finding out takes longer than most of what is called. */
  let place
  const locate = (stack) => {
    const match =
      typeof stack === 'string' && /\(?(file:\/\/\/[^\n]*?):(\d+):(\d+)\)?(?:\n|$)/.exec(stack)
    return match ? [match[1], Number(match[2]), Number(match[3])] : ['', 0, 0]
  }

  const MAX_DEPTH = 4
  const MAX_ITEMS = 100
  const MAX_STRING = 10_000

  const cut = (text) =>
    text.length > MAX_STRING ? `${text.slice(0, MAX_STRING)}… (${text.length} characters)` : text

  /** Formats a value for the log. */
  const inspect = (value, depth, parents) => {
    switch (typeof value) {
      case 'string':
        return depth === 0 ? cut(value) : JSON.stringify(cut(value))
      case 'bigint':
        return `${value}n`
      case 'function':
        return `[Function${value.name ? `: ${value.name}` : ''}]`
      case 'object':
        break
      default:
        return Object.is(value, -0) ? '-0' : String(value)
    }
    if (value === null) return 'null'
    if (value instanceof Error) {
      const stack = String(value.stack ?? value)
      return stack.replace(/\n\s+at (?:\S+ \()?iridian:[^\n]*/g, '')
    }
    if (value instanceof Date)
      return Number.isNaN(value.getTime()) ? 'Invalid Date' : value.toISOString()
    if (value instanceof RegExp) return String(value)
    if (parents.includes(value)) return '[Circular]'
    const name = value.constructor?.name
    const prefix = name && name !== 'Object' && name !== 'Array' ? `${name} ` : ''
    if (depth >= MAX_DEPTH) return Array.isArray(value) ? '[Array]' : `[${name || 'Object'}]`

    const inner = (item) => inspect(item, depth + 1, [...parents, value])
    let items
    let total
    let [open, close] = ['{ ', ' }']
    if (Array.isArray(value) || (ArrayBuffer.isView(value) && !(value instanceof DataView))) {
      total = value.length
      items = Array.from({ length: Math.min(total, MAX_ITEMS) }, (_, i) => inner(value[i]))
      ;[open, close] = ['[', ']']
    } else if (value instanceof Map) {
      total = value.size
      items = [...value.entries().take(MAX_ITEMS)].map(([k, v]) => `${inner(k)} => ${inner(v)}`)
    } else if (value instanceof Set) {
      total = value.size
      items = [...value.values().take(MAX_ITEMS)].map(inner)
    } else {
      const keys = Object.keys(value)
      total = keys.length
      items = keys.slice(0, MAX_ITEMS).map((key) => {
        const shown = /^[\w$]+$/.test(key) ? key : JSON.stringify(key)
        return `${shown}: ${inner(value[key])}`
      })
    }
    if (total > items.length) items.push(`… ${total - items.length} more`)
    return items.length === 0
      ? `${prefix}${open}${close}`.replace('  ', '')
      : `${prefix}${open}${items.join(', ')}${close}`
  }

  const format = (args) =>
    args
      .map((arg) => {
        try {
          return inspect(arg, 0, [])
        } catch {
          return '[unprintable]'
        }
      })
      .join(' ')

  const write =
    (level) =>
    (...args) =>
      ops.op_log(level, format(args), ...caller())
  const nothing = () => {}
  const console = {
    debug: write('debug'),
    log: write('info'),
    info: write('info'),
    dir: (value) => write('info')(value),
    table: write('info'),
    warn: write('warn'),
    error: write('error'),
    trace: (...args) => write('info')(...args, new Error('Trace')),
    assert: (condition, ...args) => {
      if (!condition) write('error')('Assertion failed', ...args)
    },
  }
  for (const name of ['clear', 'count', 'countReset', 'group', 'groupCollapsed', 'groupEnd']) {
    console[name] = nothing
  }
  for (const name of ['time', 'timeEnd', 'timeLog']) console[name] = nothing
  Object.defineProperty(globalThis, 'console', {
    value: console,
    writable: true,
    configurable: true,
  })

  // The SDK picks this up while it loads. It is gone by the time that project code runs.
  // The types are in packages/sdk/src/bridge.ts.
  globalThis.__iridian = {
    defineFixture: (json) => ops.op_define_fixture(json, caller()[0]),
    declareFixture: (id, definition, patch) =>
      ops.op_declare_fixture(id, definition, patch, ...caller()),
    declareGroup: (name) => ops.op_declare_group(name, ...caller()),
    addToGroup: (group, fixture) => ops.op_add_to_group(group, fixture),
    declareLayer: (layer) => ops.op_declare_layer(layer, ...caller()),
    declareEffect: (effect) => ops.op_declare_effect(effect, ...caller()),
    declareCueStack: (stack) => ops.op_declare_cue_stack(stack, ...caller()),
    addCue: (stack, timing, releases, actions) => ops.op_add_cue(stack, timing, releases, actions),
    declareEvent: (event) => ops.op_declare_event(event, ...caller()),
    setEvent: (event, actions) => ops.op_set_event(event, actions),
    declareStage: (element) => ops.op_declare_stage(element, ...caller()),
    declareTrack: (track) => ops.op_declare_track(track, ...caller()),
    declareSong: (track) => ops.op_declare_song(track, ...caller()),
    declareMarker: (name, time) => ops.op_declare_marker(name, time, ...caller()),
    declareTempoMap: (map) => ops.op_declare_tempo_map(map, ...caller()),
    declareTransport: (transport) => ops.op_declare_transport(transport),
    declareSurface: (name, columns, rows, color) =>
      ops.op_declare_surface(name, columns, rows, color, ...caller()),
    declareControl: (control) => ops.op_declare_control(control, ...caller()),
    controlValue: (control) => ops.op_control_value(control),
    setControl: (control, value) => ops.op_set_control(control, value),
    declareMidi: (name) => ops.op_declare_midi(name, ...caller()),
    hearAudio: () => ops.op_hear_audio(),
    declareOsc: (address) => ops.op_declare_osc(address),
    takeInputs: () => ops.op_take_inputs(),
    target: (target) => ops.op_target(target, ...caller()),
    owner: (owner) => ops.op_owner(owner),
    attributeTarget: (owner, fixture, cell, attribute) =>
      ops.op_attribute_target(owner, fixture, cell, attribute, ...caller()),
    fromHere: (run) => {
      const before = place
      place = caller()
      try {
        run()
      } finally {
        place = before
      }
    },
    setValue: (target, a, b = NaN) => ops.op_set_value(target, a, b),
    setColor: (target, r, g, b) => ops.op_set_color(target, r, g, b),
    setEmitter: (target, emitter, level) => ops.op_set_emitter(target, emitter, level),
    generator: (json) => ops.op_generator(json),
    setGenerator: (target, generator, index, count) =>
      ops.op_set_generator(target, generator, index, count),
    release: (target, at, fade) => ops.op_release(target, at, fade),
    output: (target) => ops.op_output(target),
    onFrame: (callback) => ops.op_on_frame(callback),
    setFunction: (target) => ops.op_set_function(target, ...caller()),
    callback: (what) => ops.op_callback(what, ...caller()),
    forget: (callback) => ops.op_forget(callback),
    begin: (target) => {
      // It is still known if what was running had to be stopped.
      place = undefined
      ops.op_begin(target)
    },
    functionFailed: (target, error) => {
      let [message, stack] = ['Something was thrown that cannot be shown', '']
      try {
        // Both can be anything, as can what happens when they are read.
        message = error instanceof Error ? `${error}` : format([error])
        stack = error instanceof Error ? error.stack : ''
      } catch {
        // Then that is all there is to say.
      }
      ops.op_function_failed(target, cut(message), ...locate(stack))
    },
    now: () => ops.op_now(),
    command: (command) => ops.op_command(command),
    inspect: (value) => inspect(value, 1, []),
  }
})()
