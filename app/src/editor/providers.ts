// What the language server knows, for Monaco.

import { languages, monaco } from './monaco'
import type { LanguageServer } from './languageServer'

interface Position {
  line: number
  character: number
}

interface Range {
  start: Position
  end: Position
}

interface TextEdit {
  range: Range
  newText: string
}

type Markup = string | { value: string } | Markup[]

interface CompletionItem {
  label: string
  kind?: number
  detail?: string
  documentation?: Markup
  sortText?: string
  filterText?: string
  insertText?: string
  tags?: number[]
  textEdit?: TextEdit | { newText: string; insert: Range; replace: Range }
  additionalTextEdits?: TextEdit[]
}

interface SignatureHelp {
  signatures: {
    label: string
    documentation?: Markup
    parameters?: { label: string | [number, number]; documentation?: Markup }[]
    activeParameter?: number
  }[]
  activeSignature?: number
  activeParameter?: number | null
}

interface Diagnostic {
  range: Range
  severity?: number
  code?: number | string
  message: string
  tags?: number[]
}

type Definition = { uri: string; range: Range } | { targetUri: string; targetSelectionRange: Range }

/** What this client can do, for the server. */
export const capabilities = {
  textDocument: {
    completion: {
      completionItem: {
        documentationFormat: ['markdown'],
        resolveSupport: { properties: ['documentation', 'detail', 'additionalTextEdits'] },
      },
    },
    definition: {},
    diagnostic: {},
    hover: { contentFormat: ['markdown'] },
    signatureHelp: {
      signatureInformation: {
        documentationFormat: ['markdown'],
        parameterInformation: { labelOffsetSupport: true },
      },
    },
  },
  workspace: { didChangeWatchedFiles: { dynamicRegistration: true } },
}

function toRange({ start, end }: Range): monaco.IRange {
  return {
    startLineNumber: start.line + 1,
    startColumn: start.character + 1,
    endLineNumber: end.line + 1,
    endColumn: end.character + 1,
  }
}

function toMarkdown(markup: Markup): monaco.IMarkdownString {
  if (Array.isArray(markup)) {
    return { value: markup.map((part) => toMarkdown(part).value).join('\n\n') }
  }
  return { value: typeof markup === 'string' ? markup : markup.value }
}

function at(model: monaco.editor.ITextModel, { lineNumber, column }: monaco.Position) {
  return {
    textDocument: { uri: model.uri.toString() },
    position: { line: lineNumber - 1, character: column - 1 },
  }
}

const Kind = monaco.languages.CompletionItemKind

/** By the numbers of the protocol. */
const kinds: Record<number, monaco.languages.CompletionItemKind> = {
  2: Kind.Method,
  3: Kind.Function,
  4: Kind.Constructor,
  5: Kind.Field,
  6: Kind.Variable,
  7: Kind.Class,
  8: Kind.Interface,
  9: Kind.Module,
  10: Kind.Property,
  12: Kind.Value,
  13: Kind.Enum,
  14: Kind.Keyword,
  15: Kind.Snippet,
  17: Kind.File,
  19: Kind.Folder,
  20: Kind.EnumMember,
  21: Kind.Constant,
  25: Kind.TypeParameter,
}

/** Sets Monaco up to ask the server, if there is one at the time. */
export function registerProviders(
  server: () => LanguageServer | undefined,
  /** Makes a file known to Monaco. Returns whether that is possible. */
  load: (uri: monaco.Uri) => Promise<boolean>,
) {
  const originals = new WeakMap<monaco.languages.CompletionItem, CompletionItem>()

  monaco.languages.registerCompletionItemProvider(languages, {
    triggerCharacters: ['.', '"', "'", '`', '/', '@', '<', '#'],
    async provideCompletionItems(model, position) {
      type Result = { isIncomplete: boolean; items: CompletionItem[] } | CompletionItem[] | null
      const result = await server()?.request<Result>('textDocument/completion', {
        ...at(model, position),
        context: { triggerKind: 1 },
      })
      if (!result) return { suggestions: [] }
      const list = Array.isArray(result) ? { isIncomplete: false, items: result } : result
      const word = model.getWordUntilPosition(position)
      const suggestions = list.items.map((item) => {
        const { label, kind, detail, documentation, sortText, filterText, textEdit } = item
        const suggestion: monaco.languages.CompletionItem = {
          label,
          kind: kinds[kind ?? 0] ?? Kind.Text,
          insertText: textEdit?.newText ?? item.insertText ?? label,
          range: {
            startLineNumber: position.lineNumber,
            startColumn: word.startColumn,
            endLineNumber: position.lineNumber,
            endColumn: position.column,
          },
          ...(detail !== undefined && { detail }),
          ...(sortText !== undefined && { sortText }),
          ...(filterText !== undefined && { filterText }),
          ...(documentation !== undefined && { documentation: toMarkdown(documentation) }),
          ...(item.tags?.includes(1) && {
            tags: [monaco.languages.CompletionItemTag.Deprecated],
          }),
        }
        if (textEdit) {
          suggestion.range =
            'range' in textEdit
              ? toRange(textEdit.range)
              : { insert: toRange(textEdit.insert), replace: toRange(textEdit.replace) }
        }
        originals.set(suggestion, item)
        return suggestion
      })
      return { suggestions, incomplete: list.isIncomplete }
    },
    async resolveCompletionItem(suggestion) {
      const original = originals.get(suggestion)
      if (!original) return suggestion
      const item = await server()?.request<CompletionItem>('completionItem/resolve', original)
      if (!item) return suggestion
      if (item.detail !== undefined) suggestion.detail = item.detail
      if (item.documentation !== undefined)
        suggestion.documentation = toMarkdown(item.documentation)
      if (item.additionalTextEdits) {
        suggestion.additionalTextEdits = item.additionalTextEdits.map((edit) => ({
          range: toRange(edit.range),
          text: edit.newText,
        }))
      }
      return suggestion
    },
  })

  monaco.languages.registerHoverProvider(languages, {
    async provideHover(model, position) {
      type Result = { contents: Markup; range?: Range } | null
      const result = await server()?.request<Result>('textDocument/hover', at(model, position))
      if (!result) return null
      const contents = [toMarkdown(result.contents)]
      return { contents, ...(result.range && { range: toRange(result.range) }) }
    },
  })

  monaco.languages.registerSignatureHelpProvider(languages, {
    signatureHelpTriggerCharacters: ['(', ',', '<'],
    signatureHelpRetriggerCharacters: [')'],
    async provideSignatureHelp(model, position) {
      const help = await server()?.request<SignatureHelp | null>(
        'textDocument/signatureHelp',
        at(model, position),
      )
      if (!help) return null
      const documented = (documentation: Markup | undefined) =>
        documentation !== undefined && { documentation: toMarkdown(documentation) }
      return {
        dispose() {},
        value: {
          activeSignature: help.activeSignature ?? 0,
          activeParameter: help.activeParameter ?? 0,
          signatures: help.signatures.map((signature) => ({
            label: signature.label,
            ...documented(signature.documentation),
            ...(signature.activeParameter !== undefined && {
              activeParameter: signature.activeParameter,
            }),
            parameters: (signature.parameters ?? []).map((parameter) => ({
              label: parameter.label,
              ...documented(parameter.documentation),
            })),
          })),
        },
      }
    },
  })

  monaco.languages.registerDefinitionProvider(languages, {
    async provideDefinition(model, position) {
      type Result = Definition | Definition[] | null
      const result = await server()?.request<Result>('textDocument/definition', at(model, position))
      const locations: monaco.languages.Location[] = []
      for (const found of result ? [result].flat() : []) {
        const [target, range] =
          'uri' in found ? [found.uri, found.range] : [found.targetUri, found.targetSelectionRange]
        const uri = monaco.Uri.parse(target)
        // Monaco shows only what it knows.
        if (await load(uri)) locations.push({ uri, range: toRange(range) })
      }
      return locations
    },
  })
}

/** Has the errors in a file shown. */
export async function showDiagnostics(server: LanguageServer, model: monaco.editor.ITextModel) {
  const version = model.getVersionId()
  const { items = [] } = await server.request<{ items?: Diagnostic[] }>('textDocument/diagnostic', {
    textDocument: { uri: model.uri.toString() },
  })
  if (model.isDisposed() || model.getVersionId() !== version) return
  const { MarkerSeverity, MarkerTag } = monaco
  const severities = [
    MarkerSeverity.Error,
    MarkerSeverity.Error,
    MarkerSeverity.Warning,
    MarkerSeverity.Info,
    MarkerSeverity.Hint,
  ]
  const markers = items.map((item) => ({
    ...toRange(item.range),
    message: item.message,
    severity: severities[item.severity ?? 1] ?? MarkerSeverity.Error,
    tags: (item.tags ?? []).map((tag) =>
      tag === 1 ? MarkerTag.Unnecessary : MarkerTag.Deprecated,
    ),
    ...(item.code !== undefined && { code: String(item.code) }),
  }))
  monaco.editor.setModelMarkers(model, 'typescript', markers)
}
