import {
  Box3,
  Color,
  DirectionalLight,
  GridHelper,
  HemisphereLight,
  MOUSE,
  Mesh,
  MeshBasicMaterial,
  OrthographicCamera,
  PerspectiveCamera,
  PlaneGeometry,
  Quaternion,
  Raycaster,
  Scene as ThreeScene,
  Vector2,
  Vector3,
  WebGLRenderer,
} from 'three'
import { OrbitControls } from 'three/examples/jsm/controls/OrbitControls.js'
import type { Scene, SceneFixture, StageModel, Vector } from '../core'
import { type Beam, Beams } from './beams'
import { Elements } from './elements'
import { facets, goboLayer } from './gobos'
import { drawLabels } from './labels'
import { Models } from './models'
import { drawPlanLabels, drawSymbols, symbolAt } from './plan'
import { type Area, type How, watchPointer } from './pointing'
import { type LightFrame, header, light, watchLights } from './frame'
import { Picture } from './picture'
import { Quality } from './quality'
import { Rig, glow } from './rig'
import { type Blockers, Shadows } from './shadows'
import { type CameraPose, type SavedCamera, type StageSettings, defaults } from './settings'

/** How far the ground goes in each direction, in metres. */
const GROUND = 100
/** How far light goes if nothing is in its way, in metres. */
const REACH = 30
/** How much haze there is, if hazers are on and not. */
const HAZER = 0.8
/** How long it takes for haze to spread, in seconds. */
const SPREAD = 3
/** How many times a second prisms turn at most. */
const PRISM = 1
/** How much of the time lights are on while they strobe. */
const FLASH = 0.3
/** Light that is darker than this cannot be seen. */
const DARK = 0.004
/** How much of the plan there is above and below its middle, in metres, before it is zoomed. */
const PLAN = 10
/** How far above everything the plan is seen from, so that beams that go up are in it. */
const ABOVE = 40
/** How near to a fixture is near enough to point at it, in points. */
const NEAR = 10
/** More pixels than this per point cannot be told apart. */
const MAX_PIXEL_RATIO = 2

/** Where to look from, towards the middle of the rig. */
const presets = {
  audience: new Vector3(0, 0.25, 1),
  front: new Vector3(0, 0, 1),
  // Not from straight above, as there would be no telling which side is up.
  top: new Vector3(0, 1, 0.0001),
  side: new Vector3(1, 0, 0),
}

/** A fixture that is pointed at, and where the pointer is. */
export interface Hovered {
  id: string
  x: number
  y: number
}

export type Preset = keyof typeof presets

/** Where pictures are taken from: a preset, a saved camera, or a place. */
export type CaptureCamera = { name: string } | { position: Vector; target: Vector; fov: number }

/** Pictures of what lights do, in a grid. */
export interface Capture {
  camera: CaptureCamera
  /** Of each picture, in pixels. */
  width: number
  height: number
  /** Frames as the core sends them, and what to write on each. */
  tiles: { lights: number[]; label: string | null }[]
  columns: number
}

/** Draws the stage. Knows nothing of React. */
export class StageView {
  readonly #renderer: WebGLRenderer
  readonly #labels: HTMLCanvasElement
  /** Where those of the plan are. */
  readonly #symbols: HTMLCanvasElement
  readonly #scene = new ThreeScene()
  readonly #camera = new PerspectiveCamera(50, 1, 0.1, 500)
  readonly #controls: OrbitControls
  readonly #planCamera = new OrthographicCamera()
  readonly #planControls: OrbitControls
  readonly #observer: ResizeObserver
  readonly #container: HTMLElement
  #fixtures: SceneFixture[] = []
  #sceneId = 0
  readonly #models = new Models(() => this.#modelsChanged())
  readonly #rig = new Rig(this.#models)
  readonly #elements = new Elements(this.#models)
  /** What the lights are doing. It can be about another scene. */
  #frame: LightFrame | undefined
  /** To call once what has changed has been drawn. */
  #shown: (() => void)[] = []
  readonly #unwatch: () => void
  readonly #ignorePointer: () => void
  #selected: ReadonlySet<string> = new Set()
  /** Something else is pointed at. */
  onHover: ((hovered: Hovered | undefined) => void) | undefined
  /** Fixtures are to be selected, by their ids. */
  onSelect: ((ids: string[], how: How) => void) | undefined
  /** What there is to look at. */
  #bounds = new Box3()
  /** Whether the camera is somewhere on purpose. */
  #placed = false
  #planPlaced = false
  #settings: Omit<StageSettings, 'cameras'> = defaults
  readonly #beams = new Beams()
  readonly #picture: Picture
  readonly #quality = new Quality()
  readonly #shadows: Shadows
  /** Whether what is in the way of light has changed. */
  #blockersChanged = true
  /** Whether the lights have changed since they were drawn. */
  #lightsChanged = false
  /** Whether what labels depend on has. */
  #labelsChanged = true
  /** How much of what hazers put out has spread, from 0 to 1. */
  #spread = 0
  /** How far the prisms of lights have turned, by where the lights are in frames. */
  readonly #prisms = new Map<number, number>()
  /** When it was last drawn, in milliseconds. */
  #drawnAt = 0
  #visible = true
  #request: number | undefined

  /** Throws if there is no WebGL. One that is not live only takes pictures, with capture(). */
  constructor(container: HTMLElement, live = true) {
    this.#container = container
    this.#renderer = new WebGLRenderer({ powerPreference: 'high-performance' })
    this.#picture = new Picture(this.#renderer, this.#beams)
    this.#shadows = new Shadows(this.#renderer)
    this.#labels = document.createElement('canvas')
    this.#labels.className = 'stage-labels'
    this.#symbols = document.createElement('canvas')
    this.#symbols.className = 'stage-labels'
    container.append(this.#renderer.domElement, this.#symbols, this.#labels)

    this.#scene.background = new Color(0x0b0d12)
    const sun = new DirectionalLight(0xffffff, 1.2)
    sun.position.set(2, 5, 4)
    this.#scene.add(new HemisphereLight(0xbfcadf, 0x20242e, 1), sun)
    const ground = new Mesh(
      new PlaneGeometry(GROUND * 2, GROUND * 2).rotateX(-Math.PI / 2),
      new MeshBasicMaterial({ color: 0x12151d }),
    )
    ground.position.y = -0.02
    const grid = new GridHelper(GROUND * 2, GROUND * 2, 0x39445c, 0x1d2330)
    grid.position.y = -0.01
    // It is not a thing that light could fall on.
    grid.material.depthWrite = false
    this.#scene.add(ground, grid, this.#elements.group, this.#rig.group)

    this.#controls = new OrbitControls(this.#camera, this.#renderer.domElement)
    this.#controls.maxDistance = GROUND * 2
    this.#controls.zoomToCursor = true
    this.#controls.addEventListener('start', () => {
      this.#placed = true
    })
    // Upstage is at the top.
    this.#planCamera.up.set(0, 0, -1)
    this.#planCamera.position.set(0, ABOVE, 0)
    this.#planControls = new OrbitControls(this.#planCamera, this.#renderer.domElement)
    this.#planControls.enabled = false
    this.#planControls.enableRotate = false
    this.#planControls.mouseButtons.LEFT = MOUSE.PAN
    this.#planControls.zoomToCursor = true
    this.#planControls.minZoom = 0.05
    this.#planControls.maxZoom = 50
    this.#planControls.addEventListener('start', () => {
      this.#planPlaced = true
    })
    for (const controls of [this.#controls, this.#planControls]) {
      controls.addEventListener('change', () => {
        this.#labelsChanged = true
        this.invalidate()
      })
    }
    this.#observer = new ResizeObserver(() => this.#resize())
    if (!live) {
      this.#visible = false
      this.#ignorePointer = () => {}
      this.#unwatch = () => {}
      return
    }
    this.#observer.observe(container)
    this.#resize()
    this.#ignorePointer = watchPointer(container, {
      onHover: (x, y) => {
        const id = this.#fixtureAt(x, y)?.id
        this.onHover?.(id === undefined ? undefined : { id, x, y })
      },
      onLeave: () => this.onHover?.(undefined),
      onClick: (x, y, how) => {
        const fixture = this.#fixtureAt(x, y)
        if (fixture) this.onSelect?.([fixture.id], how)
        else if (how === 'replace') this.onSelect?.([], how)
      },
      onArea: (area) => this.onSelect?.(this.#fixturesIn(area), 'add'),
      onEscape: () => this.onSelect?.([], 'replace'),
    })
    this.#unwatch = watchLights((frame, shown) => {
      this.#shown.push(shown)
      this.#setLights(frame)
    })
  }

  dispose() {
    if (this.#request !== undefined) cancelAnimationFrame(this.#request)
    this.#visible = false
    this.#unwatch()
    this.#ignorePointer()
    this.#rig.dispose()
    this.#elements.dispose()
    this.#models.set([])
    this.#beams.dispose()
    this.#picture.dispose()
    this.#shadows.dispose()
    this.#observer.disconnect()
    this.#controls.dispose()
    this.#planControls.dispose()
    this.#scene.traverse((object) => {
      if (object instanceof Mesh) disposeOf(object as Mesh)
    })
    this.#renderer.dispose()
    // They are scarce, and would not be freed for a while.
    this.#renderer.forceContextLoss()
    this.#renderer.domElement.remove()
    this.#labels.remove()
    this.#symbols.remove()
  }

  /** Shows another version of the show. The camera stays where it is. */
  setScene({ id, fixtures, stage }: Scene) {
    this.#fixtures = fixtures
    this.#sceneId = id
    this.#prisms.clear()
    this.#rig.setFixtures(fixtures)
    this.#elements.set(stage)
    this.#blockersChanged = true
    this.#lightsChanged = true
    this.#labelsChanged = true

    this.#updateBounds()
    if (!this.#placed) {
      this.lookFrom('audience')
      // Until there is something to look at.
      this.#placed = fixtures.length > 0 || stage.length > 0
    }
    if (!this.#planPlaced) {
      this.showAll()
      this.#planPlaced = fixtures.length > 0 || stage.length > 0
    }
    this.invalidate()
  }

  setSettings(settings: StageSettings) {
    const { plan } = settings
    this.#settings = settings
    this.#controls.enabled = !plan
    this.#planControls.enabled = plan
    this.#rig.group.visible = !plan
    this.#elements.setPlan(plan)
    this.#symbols.hidden = !plan
    this.#labelsChanged = true
    this.invalidate()
  }

  /** Has some fixtures stand out, by their ids. */
  setSelected(ids: ReadonlySet<string>) {
    this.#selected = ids
    this.#rig.setSelected(ids)
    this.#labelsChanged = true
    this.invalidate()
  }

  /** How long frames take, and how large they are in pixels. */
  get statistics() {
    const { width, height } = this.#renderer.getDrawingBufferSize(new Vector2())
    return { ...this.#quality.statistics, width, height, scale: this.#quality.scale }
  }

  setModels(models: readonly StageModel[]) {
    this.#models.set(models)
    this.#modelsChanged()
  }

  #modelsChanged() {
    this.#elements.fill()
    if (this.#rig.setModels()) this.#lightsChanged = true
    this.#blockersChanged = true
    this.#updateBounds()
    this.invalidate()
  }

  #updateBounds() {
    this.#bounds.makeEmpty()
    this.#elements.expand(this.#bounds)
    for (const { position } of this.#fixtures) this.#bounds.expandByPoint(new Vector3(...position))
    // So that there is something to see around a single fixture, and the floor.
    this.#bounds.expandByPoint(new Vector3(-2, 0, 0))
    this.#bounds.expandByPoint(new Vector3(2, 2, -2))

    const above = this.#bounds.max.y + ABOVE
    this.#planCamera.position.y = above
    // Beams end below the ground.
    this.#planCamera.far = above - Math.min(this.#bounds.min.y, 0) + REACH
    this.#planCamera.updateProjectionMatrix()
    this.#planControls.target.y = 0
    this.#planControls.update()
  }

  #setLights(frame: LightFrame) {
    this.#frame = frame
    this.#lightsChanged = true
    this.invalidate()
  }

  /** Nothing is drawn while it cannot be seen. */
  setVisible(visible: boolean) {
    this.#visible = visible
    this.#quality.pause()
    this.invalidate()
  }

  /** Where the camera is. */
  get pose(): CameraPose {
    const round = (metres: number) => Math.round(metres * 1000) / 1000
    const rounded = (vector: Vector3) => vector.toArray().map(round) as Vector
    return { position: rounded(this.#camera.position), target: rounded(this.#controls.target) }
  }

  set pose({ position, target }: CameraPose) {
    this.#placed = true
    this.#camera.position.set(...position)
    this.#controls.target.set(...target)
    this.#controls.update()
    this.invalidate()
  }

  /** Looks at all of the rig. */
  lookFrom(preset: Preset) {
    const center = this.#bounds.getCenter(new Vector3())
    const size = this.#bounds.getSize(new Vector3())
    const direction = presets[preset].clone().normalize()
    // How much of it there is across, up and towards the camera.
    const [across, up, deep] =
      preset === 'top'
        ? [size.x, size.z, size.y]
        : preset === 'side'
          ? [size.z, size.y, size.x]
          : [size.x, size.y, size.z]
    const slope = Math.tan(((this.#camera.fov / 2) * Math.PI) / 180)
    const distance = Math.max(up, across / this.#camera.aspect) / 2 / slope
    const position = center.clone().addScaledVector(direction, distance * 1.15 + deep / 2 + 1)
    this.pose = { position: position.toArray(), target: center.toArray() }
  }

  /** Has all of the rig in the plan. */
  showAll() {
    const { x, z } = this.#bounds.getCenter(new Vector3())
    const size = this.#bounds.getSize(new Vector3())
    const height = Math.max(size.z, size.x / this.#camera.aspect) * 1.15 + 1
    this.#planCamera.zoom = (PLAN * 2) / height
    this.#planCamera.position.set(x, this.#planCamera.position.y, z)
    this.#planCamera.updateProjectionMatrix()
    this.#planControls.target.set(x, 0, z)
    this.#planControls.update()
    this.#labelsChanged = true
    this.invalidate()
  }

  /** Has it drawn again. */
  readonly invalidate = () => {
    if (!this.#visible || this.#request !== undefined) return
    this.#request = requestAnimationFrame((now) => {
      this.#request = undefined
      if (!this.#visible) return
      if (this.#quality.frame(now)) this.#resize()
      else this.#draw(now)
    })
  }

  #resize() {
    const { clientWidth: width, clientHeight: height } = this.#container
    // That of a panel behind another.
    if (width === 0 || height === 0) return
    const full = Math.min(window.devicePixelRatio, MAX_PIXEL_RATIO)
    this.#sizeTo(width, height, full * this.#quality.scale, full)
    // At once, as the canvas is empty now.
    if (this.#visible) this.#draw(performance.now())
  }

  /** In points, with how many pixels there are to a point, and to one of labels. */
  #sizeTo(width: number, height: number, ratio: number, full: number) {
    this.#renderer.setPixelRatio(ratio)
    this.#renderer.setSize(width, height)
    this.#picture.setSize(Math.floor(width * ratio), Math.floor(height * ratio))
    for (const canvas of [this.#labels, this.#symbols]) {
      canvas.width = width * full
      canvas.height = height * full
    }
    this.#labelsChanged = true
    this.#camera.aspect = width / height
    this.#camera.updateProjectionMatrix()
    Object.assign(this.#planCamera, { top: PLAN, bottom: -PLAN })
    this.#planCamera.right = (PLAN * width) / height
    this.#planCamera.left = -this.#planCamera.right
    this.#planCamera.updateProjectionMatrix()
  }

  /**
   * Draws pictures at once, in a grid, as a PNG. Lights that strobe are on, and haze has spread.
   * Throws if there is no such camera.
   */
  capture(request: Capture, cameras: readonly SavedCamera[]): Promise<Blob> {
    const { width, height, tiles, columns } = request
    this.#container.style.width = `${width}px`
    this.#container.style.height = `${height}px`
    this.#sizeTo(width, height, 1, 1)
    this.#aim(request.camera, cameras)
    const rows = Math.ceil(tiles.length / columns)
    const sheet = document.createElement('canvas')
    sheet.width = width * columns
    sheet.height = height * rows
    const context = sheet.getContext('2d')
    if (!context) throw new Error('There is no canvas to draw on')
    // Where there is no picture, in the last row.
    context.fillStyle = '#0b0d12'
    context.fillRect(0, 0, sheet.width, sheet.height)
    tiles.forEach(({ lights, label }, i) => {
      const frame = new Float32Array(lights)
      this.#frame = frame
      this.#spread = frame[header.haze] ?? 0
      this.#lightsChanged = true
      this.#labelsChanged = true
      this.#prisms.clear()
      this.#drawnAt = 0
      this.#draw(0)
      const [x, y] = [(i % columns) * width, Math.floor(i / columns) * height]
      context.drawImage(this.#renderer.domElement, x, y, width, height)
      context.drawImage(this.#labels, x, y, width, height)
      if (label !== null) writeLabel(context, label, x, y)
    })
    return new Promise((resolve, reject) => {
      sheet.toBlob((blob) => {
        if (blob) resolve(blob)
        else reject(new Error('The picture could not be made'))
      }, 'image/png')
    })
  }

  #aim(camera: CaptureCamera, cameras: readonly SavedCamera[]) {
    if ('position' in camera) {
      this.#camera.fov = camera.fov
      this.#camera.updateProjectionMatrix()
      this.pose = camera
      return
    }
    this.#camera.fov = 50
    this.#camera.updateProjectionMatrix()
    const { name } = camera
    if (name in presets) {
      this.lookFrom(name as Preset)
      return
    }
    const saved = cameras.find((saved) => saved.name === name)
    if (!saved) {
      const names = [...Object.keys(presets), ...cameras.map((saved) => saved.name)]
      throw new Error(`There is no camera ${name}. There are: ${names.join(', ')}`)
    }
    this.pose = saved
  }

  #draw(now: number) {
    const frame = this.#frame?.[header.scene] === this.#sceneId ? this.#frame : undefined
    if (frame && this.#lightsChanged) this.#rig.update(frame)
    const { plan, beams, haze, labels, shadows } = this.#settings
    const camera = this.#currentCamera
    if (plan && (this.#lightsChanged || this.#labelsChanged)) {
      drawSymbols(this.#symbols, camera, this.#fixtures, this.#rig.lights, frame, this.#selected)
    }
    this.#lightsChanged = false

    const lit = this.#beamsOf(frame, now)
    // In the plan, things can be seen through.
    if (shadows && !plan) this.#castShadows(lit)
    this.#beams.set(lit, camera, this.#picture.height)
    const amount = Math.min(1, haze + this.#haze(frame, now) * HAZER)
    this.#picture.draw(this.#scene, camera, this.#beams, beams ? amount : 0)
    this.#drawnAt = now

    if (this.#labelsChanged && plan) {
      drawPlanLabels(this.#labels, camera, this.#fixtures, this.#settings, this.#selected)
    } else if (this.#labelsChanged) {
      drawLabels(this.#labels, camera, labels ? this.#fixtures : [], this.#selected)
    }
    this.#labelsChanged = false
    for (const shown of this.#shown.splice(0)) shown()
  }

  #castShadows(beams: Beam[]) {
    if (this.#blockersChanged) {
      const blockers: Blockers = { boxes: [], models: [] }
      this.#elements.block(blockers)
      this.#rig.block(blockers)
      this.#shadows.setBlockers(blockers)
      this.#blockersChanged = false
    }
    this.#shadows.draw(beams)
    this.#beams.shade(this.#shadows)
  }

  get #currentCamera() {
    return this.#settings.plan ? this.#planCamera : this.#camera
  }

  /** Where a fixture is in the view, in points from the top left. Nothing if that is behind the camera. */
  #placeOf({ position }: SceneFixture): [number, number] | undefined {
    const { x, y, z } = new Vector3(...position).project(this.#currentCamera)
    if (z > 1) return undefined
    const { clientWidth, clientHeight } = this.#container
    return [((x + 1) / 2) * clientWidth, ((1 - y) / 2) * clientHeight]
  }

  #fixtureAt(x: number, y: number): SceneFixture | undefined {
    const { clientWidth: width, clientHeight: height } = this.#container
    if (this.#settings.plan) {
      return symbolAt(x, y, this.#planCamera, this.#fixtures, width, height)
    }
    const raycaster = new Raycaster()
    const place = new Vector2((x / width) * 2 - 1, 1 - (y / height) * 2)
    raycaster.setFromCamera(place, this.#camera)
    const [hit] = raycaster.intersectObject(this.#rig.group)
    const fixture = hit && this.#rig.fixtureOf(hit.object, hit.instanceId)
    if (fixture) return fixture
    // Those that are far away are small.
    let [nearest, best] = [undefined as SceneFixture | undefined, NEAR]
    for (const fixture of this.#fixtures) {
      const place = this.#placeOf(fixture)
      const distance = place ? Math.hypot(place[0] - x, place[1] - y) : Infinity
      if (distance < best) [nearest, best] = [fixture, distance]
    }
    return nearest
  }

  #fixturesIn({ left, top, right, bottom }: Area): string[] {
    const found = this.#fixtures.filter((fixture) => {
      const [x, y] = this.#placeOf(fixture) ?? [NaN, NaN]
      return x >= left && x <= right && y >= top && y <= bottom
    })
    return found.map(({ id }) => id)
  }

  /** Since it was last drawn. That may have been a while ago. */
  #seconds(now: number) {
    return Math.min(Math.max(now - this.#drawnAt, 0) / 1000, 0.1)
  }

  /** How much of it is from hazers. It comes and goes slowly. */
  #haze(frame: LightFrame | undefined, now: number): number {
    const wanted = frame?.[header.haze] ?? 0
    const difference = wanted - this.#spread
    const seconds = this.#seconds(now)
    if (Math.abs(difference) < 0.005) this.#spread = wanted
    else {
      this.#spread += difference * (1 - Math.exp(-seconds / SPREAD))
      this.invalidate()
    }
    return this.#spread
  }

  /** The light that can be seen. */
  #beamsOf(frame: LightFrame | undefined, now: number): Beam[] {
    const beams: Beam[] = []
    const seconds = this.#seconds(now)
    if (!frame) return beams
    for (const { fixture, lens, offset, position, quaternion } of this.#rig.lights) {
      const color = glow(new Color(), frame, offset)
      // Cells share what a fixture of their size can do.
      color.multiplyScalar(1 / Math.sqrt(fixture.lights.length))
      if (Math.max(color.r, color.g, color.b) < DARK || lens.size[0] === 0) continue
      const strobe = frame[offset + light.strobe] ?? 0
      if (strobe > 0) {
        // Even if nothing else changes.
        this.invalidate()
        if (((now / 1000) * strobe) % 1 > FLASH) continue
      }
      const angle = Math.min(Math.max(frame[offset + light.angle] ?? 0, 1), 150)
      const slope = Math.tan(((angle / 2) * Math.PI) / 180)
      const radius = Math.min(...lens.size) / 2
      const length = reach(position, down.clone().applyQuaternion(quaternion), slope)
      const gobo = goboLayer(fixture.gobos[(frame[offset + light.gobo] ?? 0) - 1])
      const count = facets(fixture.prisms[(frame[offset + light.prism] ?? 0) - 1])
      const beam = { position, quaternion, radius, slope, length, color, gobo, tile: -1 }
      if (count === 1) {
        beams.push(beam)
        continue
      }
      const speed = frame[offset + light.prismRotation] ?? 0
      if (speed !== 0) this.invalidate()
      const turned = (this.#prisms.get(offset) ?? 0) + speed * PRISM * seconds
      this.#prisms.set(offset, turned % 1)
      // Each gets some of the light, and goes a bit to the side.
      color.multiplyScalar(1 / Math.sqrt(count))
      const aside = new Quaternion().setFromAxisAngle(across, (angle * 0.6 * Math.PI) / 180)
      for (let i = 0; i < count; i++) {
        const around = new Quaternion().setFromAxisAngle(down, (turned + i / count) * Math.PI * 2)
        around.premultiply(quaternion).multiply(aside)
        const direction = down.clone().applyQuaternion(around)
        beams.push({ ...beam, quaternion: around, length: reach(position, direction, slope) })
      }
    }
    return beams
  }
}

const down = new Vector3(0, -1, 0)
const across = new Vector3(1, 0, 0)

/** How long a beam is until all of it is below the ground. */
function reach(from: Vector3, direction: Vector3, slope: number): number {
  if (from.y <= 0 || direction.y >= 0) return REACH
  // The side that gets there last. It is at an angle to the middle.
  const across = Math.sqrt(1 - direction.y ** 2)
  const descent = -direction.y - slope * across
  // It starts a bit to the side.
  return descent <= 0.01 ? REACH : Math.min((from.y + 0.3) / descent, REACH)
}

/** Writes the time of a picture in its top left corner. */
function writeLabel(context: CanvasRenderingContext2D, label: string, x: number, y: number) {
  context.font = 'bold 14px system-ui, sans-serif'
  context.textBaseline = 'top'
  const { width } = context.measureText(label)
  context.fillStyle = 'rgba(0, 0, 0, 0.7)'
  context.fillRect(x + 6, y + 6, width + 12, 22)
  context.fillStyle = '#ffffff'
  context.fillText(label, x + 12, y + 10)
}

function disposeOf(mesh: Mesh) {
  mesh.geometry.dispose()
  for (const material of [mesh.material].flat()) material.dispose()
}
