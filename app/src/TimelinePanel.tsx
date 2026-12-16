import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import {
  type AnalysisProgress,
  analyseAudio,
  onAnalysis,
  play,
  stopAnalysis,
  type Song,
  type Timeline,
  type TimelineEvent,
  type Track,
  useCore,
  usePlayback,
  useTimeline,
  type Waveform,
  waveform,
} from './core'
import type { Location } from './core'
import { openLocation } from './editor/location'

const LANE = 22
const RULER = 24
const TRACK = 56
/** In pixels per second. */
const MAX_SCALE = 400
/** The widest the browser can show, in pixels. */
const MAX_WIDTH = 10_000_000
/** How wide a letter of a label is, roughly. */
const LETTER = 7

/** The part of the timeline that can be seen. */
interface View {
  /** In pixels, from the start. */
  left: number
  width: number
  /** In pixels per second. */
  scale: number
}

/** The audio, events, markers and tempo map of the show. */
export function TimelinePanel() {
  const timeline = useTimeline()
  const waveforms = useWaveforms(timeline)
  const scroller = useRef<HTMLDivElement>(null)
  const [{ left, width }, setScroll] = useState({ left: 0, width: 0 })
  // Nothing as long as all of it is to be seen.
  const [chosenScale, setScale] = useState<number>()
  const [following, setFollowing] = useState(true)
  // What to show again at the same place, once the scale has changed.
  const anchor = useRef<{ time: number; x: number }>(undefined)
  // In minutes, as it would change all the time otherwise.
  const minutes = usePlayback((playback) => Math.ceil(playback.transport.position / 60))

  const [first, last] = extent(timeline, waveforms)
  const fitting = Math.min(MAX_SCALE, (width * 0.94) / Math.max(last - first, 1))
  const end = Math.max(last, minutes * 60) + Math.max(last - first, 10) * 0.2
  const scale = Math.min(chosenScale ?? (fitting || 1), MAX_WIDTH / end)
  const view = { left, width, scale }

  useLayoutEffect(() => {
    const element = scroller.current
    if (!element) return
    const update = () => setScroll({ left: element.scrollLeft, width: element.clientWidth })
    update()
    const observer = new ResizeObserver(update)
    observer.observe(element)
    return () => observer.disconnect()
  }, [])

  useLayoutEffect(() => {
    const element = scroller.current
    if (!element) return
    if (chosenScale === undefined) element.scrollLeft = first * scale - width * 0.03
    else if (anchor.current) element.scrollLeft = anchor.current.time * scale - anchor.current.x
    anchor.current = undefined
  }, [chosenScale, first, scale, width])

  /** Around a place, in pixels from the left of what can be seen. */
  function zoom(factor: number, x = width / 2) {
    const wanted = Math.max(Math.min(scale * factor, MAX_SCALE), Math.min(fitting, scale))
    anchor.current = { time: (left + x) / scale, x }
    setScale(wanted)
  }

  // React's own listener could not keep the page from scrolling.
  const onWheel = useRef<(event: WheelEvent) => void>(undefined)
  useEffect(() => {
    onWheel.current = (event) => {
      if (!event.ctrlKey && !event.metaKey) return
      event.preventDefault()
      const x = event.clientX - (scroller.current?.getBoundingClientRect().left ?? 0)
      zoom(Math.exp(-event.deltaY / 200), x)
    }
  })
  useEffect(() => {
    const element = scroller.current
    const listener = (event: WheelEvent) => onWheel.current?.(event)
    element?.addEventListener('wheel', listener, { passive: false })
    return () => element?.removeEventListener('wheel', listener)
  }, [])

  const lanes = useMemo(() => arrange(timeline.events, scale), [timeline, scale])
  const tempoTop = RULER
  const markersTop = tempoTop + (timeline.tempo.changes.length > 0 ? LANE : 0)
  const tracksTop = markersTop + (timeline.markers.length > 0 ? LANE : 0)
  const trackTops = timeline.tracks.reduce<number[]>(
    (tops, track, i) => [...tops, tops[i]! + trackHeight(track)],
    [tracksTop],
  )
  const eventsTop = trackTops[timeline.tracks.length]!
  const height = eventsTop + lanes.count * LANE + 4

  return (
    <div className="timeline">
      <div className="log-controls">
        <TransportControls />
        <AnalyseControls tracks={timeline.tracks} />
        <span className="spacer" />
        <label>
          <input
            type="checkbox"
            checked={following}
            onChange={(e) => setFollowing(e.target.checked)}
          />{' '}
          Follow
        </label>
        <button type="button" aria-label="Zoom out" onClick={() => zoom(1 / 1.5)}>
          −
        </button>
        <button type="button" aria-label="Zoom in" onClick={() => zoom(1.5)}>
          +
        </button>
        <button type="button" onClick={() => setScale(undefined)}>
          Show all
        </button>
      </div>
      <div
        ref={scroller}
        className="timeline-scroller"
        onScroll={(e) =>
          setScroll({ left: e.currentTarget.scrollLeft, width: e.currentTarget.clientWidth })
        }
      >
        <div className="timeline-content" style={{ width: end * scale, minHeight: height }}>
          <Ruler view={view} />
          <Tempo timeline={timeline} view={view} top={tempoTop} />
          {timeline.markers
            .filter((marker) => visible(view, marker.time, marker.time, 300))
            .map((marker, i) => (
              <Label
                key={i}
                className="timeline-marker"
                left={marker.time * scale}
                top={markersTop}
                location={marker.location}
                title={marker.timecode}
                text={marker.name}
              />
            ))}
          {timeline.tracks.map((track, i) => (
            <TrackRow
              key={i}
              track={track}
              waveform={waveforms[track.file]}
              view={view}
              top={trackTops[i]!}
            />
          ))}
          {timeline.events.map(
            (event, i) =>
              visible(view, event.time, event.end ?? event.time, 400) && (
                <Label
                  key={i}
                  className={event.end === null ? 'timeline-event' : 'timeline-event range'}
                  left={event.time * scale}
                  top={eventsTop + (lanes.lane[i] ?? 0) * LANE}
                  location={event.location}
                  title={event.timecode}
                  text={locationText(event.location)}
                  {...(event.end !== null && { width: (event.end - event.time) * scale })}
                />
              ),
          )}
          <LoopBand scale={scale} />
          <Playhead view={view} following={following} scroller={scroller} />
        </div>
      </div>
    </div>
  )
}

/** Whether the transport can be told what to do. Otherwise, it follows timecode. */
function useControllable() {
  return usePlayback(({ transport: { source } }) => source === 'internal' || source === 'audio')
}

function TransportControls() {
  const timecode = usePlayback((playback) => playback.transport.timecode)
  const playing = usePlayback((playback) => playback.transport.playing)
  const disabled = !useControllable()
  const title = disabled ? 'The transport follows timecode' : undefined
  return (
    <>
      <button
        type="button"
        aria-label="Go to the start"
        disabled={disabled}
        title={title}
        onClick={() => play({ type: 'transportSeek', to: 0 })}
      >
        ⏮︎
      </button>
      <button
        type="button"
        className="timeline-play"
        disabled={disabled}
        title={title}
        onClick={() => play({ type: playing ? 'transportPause' : 'transportPlay' })}
      >
        {playing ? 'Pause' : 'Play'}
      </button>
      <span className="timecode">{timecode}</span>
      <LoopButton />
    </>
  )
}

/** Whether a section can be looped: only while programming, and if the transport can be told. */
function useLoopable() {
  const locked = useCore((core) => core.lock.locked)
  return useControllable() && !locked
}

/** The section that is looped, if one is, and a way to end it. */
function LoopButton() {
  const looped = usePlayback((playback) => playback.transport.looped)
  const loopable = useLoopable()
  if (!looped) {
    return (
      <button
        type="button"
        disabled
        title={
          loopable
            ? 'Shift-drag on the times to loop a section'
            : 'Sections can only be looped while programming, without timecode'
        }
      >
        Loop
      </button>
    )
  }
  const [from, to] = looped
  return (
    <button
      type="button"
      className="timeline-loop"
      title="Stop looping"
      onClick={() => play({ type: 'transportClearLoop' })}
    >
      Loop {timeText(from, 1)}–{timeText(to, 1)} ✕
    </button>
  )
}

/** The section that is looped, across the timeline. */
function LoopBand({ scale }: { scale: number }) {
  const looped = usePlayback((playback) => playback.transport.looped)
  if (!looped) return null
  const [from, to] = looped
  return (
    <div
      className="timeline-loop-band"
      style={{ left: from * scale, width: (to - from) * scale }}
    />
  )
}

/** The times, where the transport can be sent to one. */
function Ruler({ view }: { view: View }) {
  const controllable = useControllable()
  const loopable = useLoopable()
  // Where a loop that is being chosen started, in seconds, and where it ends so far.
  const [choosing, setChoosing] = useState<{ from: number; to: number }>()
  const position = usePlayback((playback) => Math.round(playback.transport.position))
  const timecode = usePlayback((playback) => playback.transport.timecode)
  const { left, width, scale } = view
  const step = STEPS.find((step) => step * scale >= 80) ?? 3600
  const ticks = []
  for (let i = Math.floor(left / scale / step); i * step * scale < left + width; i++) {
    ticks.push(i * step)
  }

  function timeAt(event: React.PointerEvent<HTMLElement>) {
    const x = event.clientX - event.currentTarget.getBoundingClientRect().left
    return Math.max(x / scale, 0)
  }

  function seek(event: React.PointerEvent<HTMLElement>) {
    play({ type: 'transportSeek', to: timeAt(event) })
  }

  return (
    <div
      className={controllable ? 'timeline-ruler controllable' : 'timeline-ruler'}
      style={{ height: RULER }}
      role="slider"
      aria-label="Position"
      aria-valuenow={position}
      aria-valuetext={timecode}
      aria-disabled={!controllable}
      tabIndex={0}
      onKeyDown={(event) => {
        const step = { ArrowLeft: -1, ArrowRight: 1 }[event.key]
        if (!controllable || !step) return
        event.preventDefault()
        play({ type: 'transportSeek', to: Math.max(position + step, 0) })
      }}
      onPointerDown={(event) => {
        if (!controllable || event.button !== 0) return
        event.currentTarget.setPointerCapture(event.pointerId)
        if (event.shiftKey && loopable) {
          const time = timeAt(event)
          setChoosing({ from: time, to: time })
        } else {
          seek(event)
        }
      }}
      onPointerMove={(event) => {
        if (!controllable || !event.currentTarget.hasPointerCapture(event.pointerId)) return
        if (choosing) setChoosing({ ...choosing, to: timeAt(event) })
        else seek(event)
      }}
      onPointerUp={() => {
        if (!choosing) return
        setChoosing(undefined)
        const [from, to] = [
          Math.min(choosing.from, choosing.to),
          Math.max(choosing.from, choosing.to),
        ]
        // A click with Shift is not a section.
        if ((to - from) * scale >= 4) {
          play({ type: 'transportLoop', from, to })
          play({ type: 'transportSeek', to: from })
        }
      }}
    >
      {choosing && (
        <div
          className="timeline-loop-band choosing"
          style={{
            left: Math.min(choosing.from, choosing.to) * scale,
            width: Math.abs(choosing.to - choosing.from) * scale,
          }}
        />
      )}
      {ticks.map((time) => (
        <span key={time} style={{ left: time * scale }}>
          {timeText(time, step)}
        </span>
      ))}
    </div>
  )
}

const STEPS = [0.25, 0.5, 1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 900, 1800, 3600]

function timeText(time: number, step: number) {
  const part = (seconds: number) => String(Math.floor(seconds)).padStart(2, '0')
  const text = `${Math.floor(time / 3600)}:${part((time / 60) % 60)}:${part(time % 60)}`
  return step < 1 ? text + (time % 1).toFixed(2).slice(1) : text
}

/** The tempos, with a line for each bar. */
function Tempo({ timeline, view, top }: { timeline: Timeline; view: View; top: number }) {
  const { changes, beatsPerBar } = timeline.tempo
  const { left, width, scale } = view
  const lines: { bar: number; time: number; labelled: boolean }[] = []
  for (const [i, { time, beat, bpm }] of changes.entries()) {
    const barWidth = ((beatsPerBar * 60) / bpm) * scale
    // Every second, fourth and so on, if there are too many.
    const step = 2 ** Math.max(0, Math.ceil(Math.log2(16 / barWidth)))
    const from = Math.max(time, left / scale)
    const to = Math.min(changes[i + 1]?.time ?? Infinity, (left + width) / scale)
    const first = (beat + ((from - time) * bpm) / 60) / beatsPerBar / step
    for (let n = Math.ceil(first - 1e-6); ; n++) {
      const at = time + ((n * step * beatsPerBar - beat) * 60) / bpm
      if (at >= to) break
      const every = 2 ** Math.max(0, Math.ceil(Math.log2(64 / (barWidth * step))))
      lines.push({ bar: n * step + 1, time: at, labelled: n % every === 0 })
    }
  }
  return (
    <>
      {lines.map(({ bar, time, labelled }) => (
        <span
          key={time}
          className={labelled ? 'timeline-bar labelled' : 'timeline-bar'}
          style={{ left: time * scale, top }}
        >
          {labelled && <small>{bar}</small>}
        </span>
      ))}
      {changes
        .filter(({ time }) => visible(view, time, time, 100))
        .map(({ time, bpm }, i) => (
          <span key={i} className="timeline-tempo" style={{ left: time * scale, top }}>
            {Math.round(bpm * 100) / 100} BPM
          </span>
        ))}
    </>
  )
}

/** How tall a track is: songs have a lane for their sections. */
function trackHeight(track: Track) {
  return TRACK + (track.song?.problem === null ? LANE : 0)
}

function TrackRow(props: {
  track: Track
  waveform: Waveform | string | undefined
  view: View
  top: number
}) {
  const { track, waveform, view } = props
  const { left, width, scale } = view
  const song = track.song?.problem === null ? track.song : undefined
  const top = props.top + (song ? LANE : 0)
  const canvas = useRef<HTMLCanvasElement>(null)
  const known = typeof waveform === 'object' ? waveform : undefined
  const x = track.start * scale
  // What can be seen of it. The whole might be too large for the browser.
  const from = Math.max(x, left)
  const to = Math.min(x + (known?.duration ?? 0) * scale, left + width)
  const shown = Math.max(Math.ceil(to - from), 0)
  const energy = song?.energy

  useEffect(() => {
    const element = canvas.current
    const context = element?.getContext('2d')
    if (!element || !context || !known) return
    const ratio = window.devicePixelRatio
    const height = TRACK - 4
    element.width = shown * ratio
    element.height = height * ratio
    context.scale(ratio, ratio)
    // How loud the song is, from the bottom, behind the waveform.
    if (energy) {
      context.fillStyle = 'rgba(232, 176, 75, 0.28)'
      const perPixel = energy.rate / scale
      for (let i = 0; i < shown; i++) {
        const first = Math.floor((from - x + i) * perPixel)
        const end = Math.max(Math.floor((from - x + i + 1) * perPixel), first + 1)
        let level = 0
        for (let n = first; n < end; n++) level = Math.max(level, energy.values[n] ?? 0)
        context.fillRect(i, height * (1 - level), 1, height * level)
      }
    }
    context.fillStyle = '#5b8fd9'
    const middle = height / 2
    const perPixel = known.peaks.length / known.duration / scale
    for (let i = 0; i < shown; i++) {
      const first = Math.floor((from - x + i) * perPixel)
      const end = Math.max(Math.floor((from - x + i + 1) * perPixel), first + 1)
      let peak = 0
      for (let n = first; n < end; n++) peak = Math.max(peak, known.peaks[n] ?? 0)
      const size = Math.max((peak / 255) * middle, 0.5)
      context.fillRect(i, middle - size, 1, size * 2)
    }
  }, [known, energy, from, x, shown, scale])

  const status = known ? '' : typeof waveform === 'string' ? ': could not be read' : ': reading…'
  const problem = track.song?.problem
  return (
    <>
      {song && <SongLanes song={song} view={view} top={props.top} end={to / scale} />}
      <canvas
        ref={canvas}
        className="timeline-waveform"
        role="img"
        aria-label={`Waveform of ${track.file}`}
        style={{ left: from, top: top + 2, width: shown, height: TRACK - 4 }}
      />
      <Label
        className="timeline-track"
        left={x}
        top={top + 2}
        location={track.location}
        title={[typeof waveform === 'string' ? waveform : '', problem ?? '']
          .filter(Boolean)
          .join('\n')}
        text={track.file + (status || (problem ? ': not analysed' : ''))}
      />
    </>
  )
}

/** For each audio file: Analyse, or how its analysis is going. */
function AnalyseControls(props: { tracks: Track[] }) {
  const analyses = useAnalyses()
  const [problems, setProblems] = useState<Record<string, string>>({})
  const files = [...new Set(props.tracks.map((track) => track.file))]
  return files.map((file) => {
    const song = props.tracks.find((track) => track.file === file)?.song
    const analysed = song?.problem === null
    const name = files.length > 1 ? ` ${file.split('/').at(-1)}` : ''
    const running = analyses[file]
    if (running && !running.outcome) {
      const done = running.progress === null ? '' : ` ${Math.round(running.progress * 100)}%`
      return (
        <span key={file} className="timeline-analysing" role="status">
          {running.stage}…{done}
          <button type="button" onClick={() => void stopAnalysis(file)}>
            Stop
          </button>
        </span>
      )
    }
    const problem = running?.outcome === 'failed' ? running.error : problems[file]
    const start = () => {
      setProblems((others) => ({ ...others, [file]: '' }))
      analyseAudio(file).catch((error: unknown) => {
        const message = String(error)
        // Saying no is not a problem.
        if (!message.startsWith('The user did not'))
          setProblems((others) => ({ ...others, [file]: message }))
      })
    }
    return (
      <span key={file} className="timeline-analyse">
        <button
          type="button"
          title={
            analysed
              ? `Find the bars, sections, levels and hits of ${file} again, replacing ${song.analysis}`
              : `Find the bars, sections, levels and hits of ${file}`
          }
          onClick={start}
        >
          {analysed ? `Analyse${name} again` : `Analyse${name}`}
        </button>
        {song?.stale && (
          <span className="warning" title={`${file} has changed since it was analysed`}>
            Changed
          </span>
        )}
        {problem && (
          <span className="error" title={problem}>
            {running?.outcome === 'failed' ? 'Analysis failed' : 'Not analysed'}
          </span>
        )}
      </span>
    )
  })
}

/** How the analyses of songs are going, by song. */
function useAnalyses() {
  const [analyses, setAnalyses] = useState<Record<string, AnalysisProgress>>({})
  useEffect(() => {
    const unlisten = onAnalysis((progress) =>
      setAnalyses((others) => ({ ...others, [progress.file]: progress })),
    )
    return () => void unlisten.then((stop) => stop())
  }, [])
  return analyses
}

/** The sections of a song above it, and its bars across it. */
function SongLanes(props: { song: Song; view: View; top: number; end: number }) {
  const { song, view, top, end } = props
  const { scale } = view
  const bars = song.bars.filter(({ time }) => visible(view, time, time, 0))
  // Every second, fourth and so on, if they are too close.
  const gap =
    bars.length > 1 ? ((bars.at(-1)!.time - bars[0]!.time) / (bars.length - 1)) * scale : 64
  const step = 2 ** Math.max(0, Math.ceil(Math.log2(12 / gap)))
  const every = 2 ** Math.max(0, Math.ceil(Math.log2(48 / (gap * step))))
  return (
    <>
      {song.sections
        .filter((section) => visible(view, section.start, section.end ?? end, 0))
        .map((section) => (
          <Label
            key={section.start}
            className={section.kind ? `timeline-section ${section.kind}` : 'timeline-section'}
            left={section.start * scale}
            top={top}
            width={Math.max(((section.end ?? end) - section.start) * scale, 4)}
            location={null}
            title={sectionTitle(section, song.analysis)}
            text={section.label}
          />
        ))}
      {bars
        .filter(({ bar }) => (bar - 1) % step === 0)
        .map(({ bar, time }) => {
          const labelled = (bar - 1) % (step * every) === 0
          return (
            <span
              key={time}
              className={labelled ? 'timeline-song-bar labelled' : 'timeline-song-bar'}
              style={{ left: time * scale, top: top + LANE, height: TRACK }}
            >
              {labelled && <small>{bar}</small>}
            </span>
          )
        })}
    </>
  )
}

function sectionTitle(section: Song['sections'][number], analysis: string) {
  const sure =
    section.confidence === null
      ? ''
      : ` (${Math.round(section.confidence * 100)}% sure of the kind)`
  return `${section.label}${sure}\nFrom ${analysis}`
}

function Label(props: {
  className: string
  left: number
  top: number
  /** If it is not just as wide as its text. */
  width?: number
  location: Location | null
  title: string
  text: string
}) {
  const { className, left, top, width, location, title, text } = props
  const place = location && `${location.file}:${location.line}`
  return (
    <button
      type="button"
      className={`timeline-label ${className}`}
      style={{ left, top, width }}
      title={[title, place].filter(Boolean).join('\n')}
      onClick={() => location && openLocation(location)}
    >
      <span>{text}</span>
    </button>
  )
}

/** Where the transport is. */
function Playhead(props: {
  view: View
  following: boolean
  scroller: React.RefObject<HTMLDivElement | null>
}) {
  const { view, following, scroller } = props
  const position = usePlayback((playback) => playback.transport.position)
  const playing = usePlayback((playback) => playback.transport.playing)
  const x = position * view.scale
  const { width } = view
  useEffect(() => {
    const element = scroller.current
    if (!element || !following || !playing || width === 0) return
    const { scrollLeft } = element
    if (x < scrollLeft || x > scrollLeft + width * 0.95) element.scrollTo({ left: x - width * 0.1 })
  }, [scroller, following, playing, x, width])
  return <div className="timeline-playhead" style={{ transform: `translateX(${x}px)` }} />
}

/** The waveforms of all tracks, or why there is none. */
function useWaveforms(timeline: Timeline) {
  const [waveforms, setWaveforms] = useState<Record<string, Waveform | string>>({})
  useEffect(() => {
    let current = true
    for (const file of new Set(timeline.tracks.map((track) => track.file))) {
      const set = (result: Waveform | string) => {
        if (current) setWaveforms((others) => ({ ...others, [file]: result }))
      }
      waveform(file).then(set, (error: unknown) => set(String(error)))
    }
    return () => {
      current = false
    }
  }, [timeline])
  return waveforms
}

/** Where the first and the last thing are. */
function extent(timeline: Timeline, waveforms: Record<string, Waveform | string>) {
  const times: number[] = []
  for (const { time, end } of timeline.events) times.push(time, end ?? time)
  for (const { time } of timeline.markers) times.push(time)
  for (const { file, start } of timeline.tracks) {
    const waveform = waveforms[file]
    times.push(start, start + (typeof waveform === 'object' ? waveform.duration : 0))
  }
  // It may be that there is only one.
  if (times.length === 0) return [0, 60] as const
  const least = (a: number, b: number) => Math.min(a, b)
  const first = times.reduce(least)
  const last = times.reduce((a, b) => Math.max(a, b))
  // There is no need to hide the start if that is near.
  const start = first < (last - first) * 2 ? 0 : first
  return [start, Math.max(last, start + 10)] as const
}

function visible({ left, width, scale }: View, start: number, end: number, margin: number) {
  return start * scale < left + width && end * scale + margin > left
}

function locationText(location: Location | null) {
  return location ? `${location.file.split('/').at(-1)}:${location.line}` : 'Code'
}

/** Puts events in as few lanes as possible, without covering each other. */
function arrange(events: TimelineEvent[], scale: number) {
  const order = events.map((_, i) => i)
  order.sort((a, b) => (events[a]?.time ?? 0) - (events[b]?.time ?? 0))
  const lane: number[] = []
  const ends: number[] = []
  for (const i of order) {
    const event = events[i]
    if (!event) continue
    const start = event.time * scale
    const label = start + locationText(event.location).length * LETTER + 16
    const found = ends.findIndex((end) => end <= start)
    const chosen = found < 0 ? ends.length : found
    lane[i] = chosen
    // Ranges cut off the text that does not fit.
    ends[chosen] = event.end === null ? label : Math.max(event.end * scale, start + 4)
  }
  return { lane, count: ends.length }
}
