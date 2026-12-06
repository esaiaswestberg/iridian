// Monaco and three.js, mounted by each framework through a plain element ref.
import * as monaco from 'monaco-editor'
import EditorWorker from 'monaco-editor/editor/editor.worker?worker'
import TsWorker from 'monaco-editor/language/typescript/ts.worker?worker'
import {
  BoxGeometry,
  Mesh,
  MeshNormalMaterial,
  PerspectiveCamera,
  Scene,
  WebGLRenderer,
} from 'three'

self.MonacoEnvironment = {
  getWorker: (_: string, label: string) =>
    label === 'typescript' ? new TsWorker() : new EditorWorker(),
}

export function embedEditor(el: HTMLElement) {
  const editor = monaco.editor.create(el, {
    value: 'const level: number = "oops"\n',
    language: 'typescript',
  })
  return () => {
    editor.getModel()?.dispose()
    editor.dispose()
  }
}

/** Resolves once the TypeScript worker reports the deliberate error, proving workers run. */
export const diagnostics = () =>
  new Promise<string>((resolve) => {
    monaco.editor.onDidChangeMarkers(() => {
      const m = monaco.editor.getModelMarkers({})[0]
      if (m) resolve(m.message)
    })
    setTimeout(() => resolve('NO DIAGNOSTICS after 10 s'), 10_000)
  })

export function embedScene(el: HTMLElement) {
  const renderer = new WebGLRenderer()
  renderer.setSize(400, 300)
  const scene = new Scene().add(new Mesh(new BoxGeometry(), new MeshNormalMaterial()))
  const camera = new PerspectiveCamera(50, 4 / 3)
  camera.position.z = 3
  renderer.render(scene, camera)
  el.append(renderer.domElement)
  return () => renderer.dispose()
}
