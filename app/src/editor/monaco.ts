import 'monaco-editor/features/register.all'
import 'monaco-editor/languages/definitions/javascript/register'
import 'monaco-editor/languages/definitions/markdown/register'
import 'monaco-editor/languages/definitions/typescript/register'
import * as monaco from 'monaco-editor/editor'
import EditorWorker from 'monaco-editor/editor/editor.worker?worker'

// Without TypeScript's, as the language server is used instead.
self.MonacoEnvironment = { getWorker: () => new EditorWorker() }

// Monaco has JSON only together with a worker.
monaco.languages.register({ id: 'json', extensions: ['.json'] })
monaco.languages.setMonarchTokensProvider('json', {
  tokenizer: {
    root: [
      [/"(?:[^"\\]|\\.)*"(?=\s*:)/, 'type'],
      [/"(?:[^"\\]|\\.)*"/, 'string'],
      [/-?\d+(?:\.\d+)?(?:[eE][-+]?\d+)?/, 'number'],
      [/\b(?:true|false|null)\b/, 'keyword'],
      [/\/\/.*/, 'comment'],
    ],
  },
})
monaco.languages.setLanguageConfiguration('json', {
  comments: { lineComment: '//' },
  brackets: [
    ['{', '}'],
    ['[', ']'],
  ],
  autoClosingPairs: [
    { open: '{', close: '}' },
    { open: '[', close: ']' },
    { open: '"', close: '"' },
  ],
})

monaco.editor.defineTheme('iridian', {
  base: 'vs-dark',
  inherit: true,
  rules: [],
  // Those of the panels.
  colors: { 'editor.background': '#000c18', 'editorGutter.background': '#000c18' },
})

/** The languages that the language server knows. */
export const languages = ['typescript', 'javascript']

export { monaco }
