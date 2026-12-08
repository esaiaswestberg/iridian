import {
  Box3,
  Color,
  DirectionalLight,
  GridHelper,
  HemisphereLight,
  Mesh,
  MeshBasicMaterial,
  PerspectiveCamera,
  PlaneGeometry,
  Scene as ThreeScene,
  Vector3,
  WebGLRenderer,
} from 'three'
import { OrbitControls } from 'three/examples/jsm/controls/OrbitControls.js'
import type { Scene, SceneFixture, Vector } from '../core'
import { drawLabels } from './labels'
import { type LightFrame, header, watchLights } from './frame'
import { Rig } from './rig'
import type { CameraPose, StageSettings } from './settings'

/** How far the ground goes in each direction, in metres. */
const GROUND = 100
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

export type Preset = keyof typeof presets

/** Draws the stage. Knows nothing of React. */
export class StageView {
  readonly #renderer: WebGLRenderer
  readonly #labels: HTMLCanvasElement
  readonly #scene = new ThreeScene()
  readonly #camera = new PerspectiveCamera(50, 1, 0.1, 500)
  readonly #controls: OrbitControls
  readonly #observer: ResizeObserver
  readonly #container: HTMLElement
  #fixtures: SceneFixture[] = []
  #sceneId = 0
  readonly #rig = new Rig()
  /** What the lights are doing. It can be about another scene. */
  #frame: LightFrame | undefined
  /** To call once what has changed has been drawn. */
  #shown: (() => void)[] = []
  readonly #unwatch: () => void
  /** What there is to look at. */
  #bounds = new Box3()
  /** Whether the camera is somewhere on purpose. */
  #placed = false
  #settings: Pick<StageSettings, 'labels'> = { labels: true }
  #visible = true
  #request: number | undefined

  /** Throws if there is no WebGL. */
  constructor(container: HTMLElement) {
    this.#container = container
    this.#renderer = new WebGLRenderer({ antialias: true, powerPreference: 'high-performance' })
    this.#labels = document.createElement('canvas')
    this.#labels.className = 'stage-labels'
    container.append(this.#renderer.domElement, this.#labels)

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
    this.#scene.add(ground, grid, this.#rig.group)

    this.#controls = new OrbitControls(this.#camera, this.#renderer.domElement)
    this.#controls.maxDistance = GROUND * 2
    this.#controls.zoomToCursor = true
    this.#controls.addEventListener('change', this.invalidate)
    this.#controls.addEventListener('start', () => {
      this.#placed = true
    })
    this.#observer = new ResizeObserver(() => this.#resize())
    this.#observer.observe(container)
    this.#resize()
    this.#unwatch = watchLights((frame, shown) => {
      this.#shown.push(shown)
      this.#setLights(frame)
    })
  }

  dispose() {
    if (this.#request !== undefined) cancelAnimationFrame(this.#request)
    this.#visible = false
    this.#unwatch()
    this.#rig.dispose()
    this.#observer.disconnect()
    this.#controls.dispose()
    this.#scene.traverse((object) => {
      if (object instanceof Mesh) disposeOf(object as Mesh)
    })
    this.#renderer.dispose()
    // They are scarce, and would not be freed for a while.
    this.#renderer.forceContextLoss()
    this.#renderer.domElement.remove()
    this.#labels.remove()
  }

  /** Shows another version of the show. The camera stays where it is. */
  setScene({ id, fixtures }: Scene) {
    this.#fixtures = fixtures
    this.#sceneId = id
    this.#rig.setFixtures(fixtures)
    if (this.#frame) this.#setLights(this.#frame)

    this.#bounds.makeEmpty()
    for (const { position } of fixtures) this.#bounds.expandByPoint(new Vector3(...position))
    // So that there is something to see around a single fixture, and the floor.
    this.#bounds.expandByPoint(new Vector3(-2, 0, 0))
    this.#bounds.expandByPoint(new Vector3(2, 2, -2))
    if (!this.#placed) {
      this.lookFrom('audience')
      // Until there is something to look at.
      this.#placed = fixtures.length > 0
    }
    this.invalidate()
  }

  setSettings({ labels }: StageSettings) {
    this.#settings = { labels }
    this.invalidate()
  }

  #setLights(frame: LightFrame) {
    this.#frame = frame
    if (frame[header.scene] === this.#sceneId) this.#rig.update(frame)
    this.invalidate()
  }

  /** Nothing is drawn while it cannot be seen. */
  setVisible(visible: boolean) {
    this.#visible = visible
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

  /** Has it drawn again. */
  readonly invalidate = () => {
    if (!this.#visible || this.#request !== undefined) return
    this.#request = requestAnimationFrame(() => {
      this.#request = undefined
      if (this.#visible) this.#draw()
    })
  }

  #resize() {
    const { clientWidth: width, clientHeight: height } = this.#container
    // That of a panel behind another.
    if (width === 0 || height === 0) return
    const ratio = Math.min(window.devicePixelRatio, MAX_PIXEL_RATIO)
    this.#renderer.setPixelRatio(ratio)
    this.#renderer.setSize(width, height)
    this.#labels.width = width * ratio
    this.#labels.height = height * ratio
    this.#camera.aspect = width / height
    this.#camera.updateProjectionMatrix()
    // At once, as the canvas is empty now.
    if (this.#visible) this.#draw()
  }

  #draw() {
    this.#renderer.render(this.#scene, this.#camera)
    const labels = this.#settings.labels ? this.#fixtures : []
    drawLabels(this.#labels, this.#camera, labels)
    for (const shown of this.#shown.splice(0)) shown()
  }
}

function disposeOf(mesh: Mesh) {
  mesh.geometry.dispose()
  for (const material of [mesh.material].flat()) material.dispose()
}
