import { Channel, invoke } from '@tauri-apps/api/core'

interface Message {
  id?: number | string
  method?: string
  params?: unknown
  result?: unknown
  error?: { message: string }
}

interface Request {
  resolve: (result: unknown) => void
  reject: (error: Error) => void
}

/** A connection to TypeScript's language server, which runs in a process of its own. */
export class LanguageServer {
  #server: Promise<number>
  #nextId = 1
  #requests = new Map<number | string, Request>()
  #outgoing: string[] = []
  #sending = false
  #stopped = false

  /** `onStopped` is called if it stops by itself. */
  constructor(project: string, onStopped: () => void) {
    const channel = new Channel<string | null>((text) => {
      if (text !== null) this.#receive(JSON.parse(text) as Message)
      else if (!this.#stopped) {
        this.stop()
        onStopped()
      }
    })
    this.#server = invoke<number>('start_language_server', { project, channel })
    this.#server.catch((error: unknown) => {
      console.error(error)
      this.stop()
    })
  }

  /** Asks the server for something. */
  request<T>(method: string, params: unknown): Promise<T> {
    if (this.#stopped) return Promise.reject(new Error('The language server has stopped'))
    const id = this.#nextId++
    return new Promise<T>((resolve, reject) => {
      this.#requests.set(id, { resolve: resolve as (result: unknown) => void, reject })
      this.#send({ id, method, params })
    })
  }

  /** Tells the server something. */
  notify(method: string, params: unknown) {
    this.#send({ method, params })
  }

  stop() {
    this.#stopped = true
    for (const { reject } of this.#requests.values()) reject(new Error('Stopped'))
    this.#requests.clear()
    this.#server.then((id) => invoke('stop_language_server', { id })).catch(() => {})
  }

  #receive(message: Message) {
    const { id, method } = message
    if (method !== undefined) {
      // It asks for settings, of which there are none, and says which files it wants to be told about, which is all of them.
      if (id === undefined) return
      const items = (message.params as { items?: unknown[] } | null)?.items
      const result = method === 'workspace/configuration' ? items?.map(() => null) : null
      this.#send({ id, result })
      return
    }
    if (id === undefined) return
    const request = this.#requests.get(id)
    this.#requests.delete(id)
    if (message.error) request?.reject(new Error(message.error.message))
    else request?.resolve(message.result)
  }

  #send(message: Message) {
    if (this.#stopped) return
    this.#outgoing.push(JSON.stringify({ jsonrpc: '2.0', ...message }))
    void this.#flush()
  }

  /** One call at a time, as calls can overtake each other. */
  async #flush() {
    if (this.#sending) return
    this.#sending = true
    try {
      const id = await this.#server
      while (this.#outgoing.length > 0) {
        await invoke('send_to_language_server', { id, messages: this.#outgoing.splice(0) })
      }
    } catch {
      // It could not be started.
    } finally {
      this.#sending = false
    }
  }
}
