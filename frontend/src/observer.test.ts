import { afterEach, beforeEach, describe, expect, test, vi } from "vite-plus/test"
import { createHostObserver, type ObservedScope } from "./observer.js"

const DATABASE = "t3code:connection-runtime"

type Stores = Record<string, Map<string, unknown>>

/** An event target that finishes on its own, like the requests and transactions of IndexedDB. */
class Pending extends EventTarget {
  result: unknown
  finish(type: string) {
    this.dispatchEvent(new Event(type))
  }
}

class Transaction extends Pending {
  private waiting = 0
  constructor(
    readonly db: Database,
    private readonly names: string[],
  ) {
    super()
    setTimeout(() => this.settle())
  }
  request(run: () => unknown) {
    const request = new Pending()
    this.waiting += 1
    setTimeout(() => {
      request.result = run()
      request.finish("success")
      this.waiting -= 1
      setTimeout(() => this.settle())
    })
    return request
  }
  private isDone = false
  private settle() {
    if (this.waiting > 0 || this.isDone) return
    this.isDone = true
    this.finish("complete")
  }
  objectStore(name: string) {
    if (!this.names.includes(name)) throw new Error("NotFoundError")
    return new ObjectStore(this, name)
  }
  abort() {
    this.db.isAborted = true
  }
}

class Database extends EventTarget {
  isOpen = true
  isAborted = false
  constructor(
    readonly name: string,
    readonly stores: Stores,
  ) {
    super()
  }
  transaction(names: string[]) {
    if (!names.every((name) => name in this.stores)) throw new Error("NotFoundError")
    return new Transaction(this, names)
  }
  close() {
    this.isOpen = false
  }
}

class ObjectStore {
  constructor(
    readonly transaction: Transaction,
    readonly name: string,
  ) {}
  private get values() {
    return this.transaction.db.stores[this.name] ?? new Map<string, unknown>()
  }
  get(key: string) {
    return this.transaction.request(() => this.values.get(key))
  }
  put(value: unknown, key: string) {
    return this.transaction.request(() => this.values.set(key, value))
  }
  delete(key: string) {
    return this.transaction.request(() => this.values.delete(key))
  }
}

class Socket extends EventTarget {
  static readonly OPEN = 1
  readyState = Socket.OPEN
  sent: unknown[] = []
  constructor(
    readonly url: string,
    readonly protocols?: string,
  ) {
    super()
  }
  send(data: unknown) {
    this.sent.push(data)
    return "sent"
  }
  receive(data: unknown) {
    const text = typeof data === "string" ? data : JSON.stringify(data)
    this.dispatchEvent(new MessageEvent("message", { data: text }))
  }
  close() {
    this.readyState = 3
    this.dispatchEvent(new Event("close"))
  }
}

const SECRET = "secret-value"

const thread = (id: string, fields: object = {}) => ({
  id,
  projectId: "p",
  title: `Thread ${id}`,
  status: "running",
  updatedAt: "2026-01-01T00:00:00.000Z",
  pinnedAt: null,
  lineage: { relationshipToParent: "fork", sideChat: false, parentThreadId: SECRET },
  pendingRuntimeRequest: { question: SECRET },
  latestVisibleMessage: { text: SECRET },
  ...fields,
})

const shell = (environmentId: string, sequence: number, threads: object[]) =>
  JSON.stringify({
    schemaVersion: 3,
    environmentId,
    snapshot: {
      snapshotSequence: sequence,
      projects: [{ id: "p", title: "Deck", workspaceRoot: SECRET }],
      threads,
      archivedThreads: [thread("archived")],
    },
  })

const catalog = (ids: string[], disabledEnvironmentIds: string[] = []) =>
  JSON.stringify({
    schemaVersion: 1,
    targets: ids.flatMap((id) => [
      { _tag: "BearerConnectionTarget", environmentId: id, label: `Host ${id}`, connectionId: id },
      { _tag: "RelayConnectionTarget", environmentId: id, label: "Second route" },
    ]),
    profiles: ids.map((id) => ({
      _tag: "BearerConnectionProfile",
      connectionId: id,
      environmentId: id,
      label: SECRET,
      httpBaseUrl: `https://${id}.lan/`,
      wsBaseUrl: `wss://${id}.lan/`,
    })),
    credentials: ids.map((id) => ({ connectionId: id, credential: { token: SECRET } })),
    remoteDpopTokens: ids.map((id) => ({ environmentId: id, accessToken: SECRET })),
    disabledEnvironmentIds,
  })

/** Lets every request and transaction of the fakes finish. */
const settle = () => vi.runAllTimersAsync()

beforeEach(() => {
  vi.useFakeTimers()
})
afterEach(() => {
  vi.useRealTimers()
})

/** A page of T3 Code with an observer. */
function open(stores: Stores | null) {
  // Every page has its own classes, because the observer replaces their methods.
  class PageStore extends ObjectStore {
    override put(value: unknown, key: string) {
      return super.put(value, key)
    }
    override delete(key: string) {
      return super.delete(key)
    }
  }
  const databases: Database[] = []
  const messages: Record<string, unknown>[] = []
  const scope = {
    location: { origin: "http://127.0.0.1:4774" },
    IDBObjectStore: PageStore,
    WebSocket: Socket,
    indexedDB: {
      open(name: string) {
        const request = Object.assign(new Pending(), { transaction: null as Transaction | null })
        const database = new Database(name, stores ?? {})
        databases.push(database)
        setTimeout(() => {
          request.result = database
          if (stores === null) request.transaction = new Transaction(database, [])
          request.finish(stores === null ? "upgradeneeded" : "success")
        })
        return request
      },
    },
  }
  // The fakes have only the methods that the observer uses.
  // oxlint-disable-next-line typescript/no-unsafe-type-assertion
  const observer = createHostObserver(scope as unknown as ObservedScope, (message) =>
    messages.push(message),
  )
  const write = async (store: string, key: string, value?: string, name = DATABASE) => {
    const transaction = new Transaction(new Database(name, stores ?? {}), [store])
    const target = new PageStore(transaction, store)
    if (value === undefined) target.delete(key)
    else target.put(value, key)
    await settle()
  }
  /** The messages since the last call. */
  const taken = () => messages.splice(0)
  return { observer, scope, databases, write, taken }
}

const started = async (stores: Stores) => {
  const page = open(stores)
  page.observer.start()
  await settle()
  return page
}

const host = (id: string, enabled = true, snapshotJson: string | null = null) => ({
  environmentId: id,
  label: `Host ${id}`,
  enabled,
  snapshotJson,
})

const request = (id: string | number, tag = "orchestration.subscribeShell") =>
  JSON.stringify({ _tag: "Request", id, tag, payload: {}, headers: [] })
const chunk = (requestId: string | number, ...values: unknown[]) => ({
  _tag: "Chunk",
  requestId,
  values,
})
const removed = (sequence: number) => ({
  kind: "thread.removed",
  sequence,
  location: "active",
  threadId: "t",
})

const OWN = "ws://127.0.0.1:4774/ws"
const REMOTE = `wss://a.lan/ws?wsTicket=${SECRET}`
const own = (threadId: string) => ({ threadId, environmentId: "own", primary: true })
const remote = (threadId: string, environmentId = "a") => ({
  threadId,
  environmentId,
  primary: false,
})
const exit = (requestId: unknown, value: object = { _tag: "Success", value: {} }) => ({
  _tag: "Exit",
  requestId,
  exit: value,
})
const refusal = { _tag: "Failure", cause: [{ _tag: "Fail", error: { message: SECRET } }] }

/** The requests after the first one, which is of T3 Code. */
const requests = (socket: Socket) =>
  socket.sent.slice(1).map((text): Record<string, unknown> => JSON.parse(String(text)))
const result = (succeeded: string[], failed: object[]) => [
  { type: "t3deck:settle-result", succeeded, failed },
]

const offline = (threadId: string) => ({ threadId, reason: "Host is not connected" })

/** A page with one remote host and a disabled one. */
const connected = async () => {
  const page = await started({
    catalog: new Map([["document", catalog(["a", "off"], ["off"])]]),
    shell: new Map(),
  })
  page.taken()
  const connect = (address: string) => {
    const socket = new page.scope.WebSocket(address)
    socket.send(request(0, "server.getConfig"))
    return socket
  }
  return { ...page, connect }
}

describe("createHostObserver", () => {
  test("reports the stored hosts and thread lists without any secret", async () => {
    const page = await started({
      catalog: new Map([["document", catalog(["a", "b", "off"], ["off"])]]),
      shell: new Map([
        ["a", shell("a", 4, [thread("t1"), thread("t2", { pendingRuntimeRequest: null })])],
        ["b", "broken"],
        ["primary", shell("primary", 1, [thread("own")])],
        ["off", shell("off", 1, [thread("hidden")])],
      ]),
    })
    const [first, second, ...rest] = page.taken()
    expect(rest).toEqual([])
    expect(first).toEqual({
      type: "t3deck:hosts-sync",
      hosts: [host("a"), host("b"), host("off", false)],
    })
    const snapshot = {
      snapshotSequence: 4,
      projects: [{ id: "p", title: "Deck" }],
      threads: ["t1", "t2"].map((id) => ({
        id,
        projectId: "p",
        title: `Thread ${id}`,
        status: "running",
        updatedAt: "2026-01-01T00:00:00.000Z",
        lineage: { relationshipToParent: "fork", sideChat: false, workflowStep: false },
        pendingRuntimeRequest: id === "t1" ? true : null,
      })),
    }
    expect(second).toEqual({
      type: "t3deck:hosts-sync",
      hosts: [host("a", true, JSON.stringify(snapshot)), host("b"), host("off", false)],
    })
    expect(JSON.stringify([first, second])).not.toContain(SECRET)
    expect(page.databases.map(({ isOpen }) => isOpen)).toEqual([false])
  })

  test("follows stored hosts and thread lists", async () => {
    const stores = { catalog: new Map(), shell: new Map([["b", shell("b", 1, [])]]) }
    const page = await started(stores)
    expect(page.taken()).toEqual([{ type: "t3deck:hosts-sync", hosts: [] }])

    await page.write("catalog", "document", catalog(["a"]))
    expect(page.taken()[0]).toEqual({ type: "t3deck:hosts-sync", hosts: [host("a")] })
    await page.write("shell", "a", shell("a", 2, [thread("t")]))
    const [update] = page.taken()
    expect(JSON.stringify(update)).toContain("Thread t")
    expect(JSON.stringify(update)).not.toContain(SECRET)

    // An enabled host brings the thread list that T3 Code kept.
    await page.write("catalog", "document", catalog(["a", "b"], ["b"]))
    expect(page.taken()).toEqual([
      { type: "t3deck:hosts-sync", hosts: [host("a"), host("b", false)] },
    ])
    await page.write("shell", "b", shell("b", 1, []))
    expect(page.taken()).toEqual([])
    await page.write("catalog", "document", catalog(["a", "b"]))
    const empty = JSON.stringify({
      snapshotSequence: 1,
      projects: [{ id: "p", title: "Deck" }],
      threads: [],
    })
    expect(page.taken().at(-1)).toEqual({
      type: "t3deck:hosts-sync",
      hosts: [host("a"), host("b", true, empty)],
    })

    await page.write("shell", "a")
    expect(JSON.stringify(page.taken())).toContain('\\"threads\\":[]')
    await page.write("catalog", "document")
    expect(page.taken()).toEqual([{ type: "t3deck:hosts-sync", hosts: [] }])
  })

  test("ignores other databases, stores, keys and shapes", async () => {
    const page = await started({
      catalog: new Map([["document", catalog(["a"])]]),
      shell: new Map(),
      thread: new Map(),
    })
    page.taken()
    await page.write("catalog", "document", catalog([]), "other")
    await page.write("thread", "a", "{}")
    await page.write("catalog", "document:corrupt:1", catalog([]))
    await page.write("catalog", "document", "{")
    await page.write("catalog", "document", "{}")
    await page.write("shell", "a", shell("b", 1, []))
    await page.write("shell", "primary", shell("primary", 1, []))
    expect(page.taken()).toEqual([])
  })

  test("leaves a missing database and an unknown schema alone", async () => {
    const missing = open(null)
    missing.observer.start()
    await settle()
    expect(missing.databases[0]?.isAborted).toBe(true)
    expect(missing.taken()).toEqual([{ type: "t3deck:hosts-sync", hosts: [] }])
    const unknown = await started({ catalog: new Map() })
    expect(unknown.databases[0]?.isOpen).toBe(false)
    expect(unknown.taken()).toEqual([])
  })

  test("forwards the live thread list of a remote host", async () => {
    const page = await started({
      catalog: new Map([["document", catalog(["a", "off"], ["off"])]]),
      shell: new Map(),
    })
    page.taken()
    const socket = new page.scope.WebSocket(`wss://a.lan/ws?wsTicket=${SECRET}`)
    expect(socket.send(request("1", "orchestration.subscribeThread"))).toBe("sent")
    socket.send(request("2"))
    expect(socket.sent).toHaveLength(2)
    socket.receive(chunk("1", removed(1)))
    socket.receive('not JSON with "requestId":"2"')
    socket.receive({ _tag: "Exit", requestId: "2" })
    socket.receive(chunk("2", { kind: "synchronized" }, { kind: "unknown", secret: SECRET }))
    expect(page.taken()).toEqual([])

    const update = { kind: "thread.updated", sequence: 2, location: "active", thread: thread("t") }
    const project = { id: "p", title: "Deck", workspaceRoot: SECRET }
    socket.receive([
      chunk("2", update, { kind: "project.updated", sequence: 3, project }, removed(4)),
      chunk("1", removed(5)),
    ])
    const [message, ...rest] = page.taken()
    expect(rest).toEqual([])
    expect(message).toMatchObject({ type: "t3deck:host-stream", environmentId: "a" })
    expect(JSON.stringify(message)).not.toContain(SECRET)
    const sent = message?.["itemsJson"]
    const items = Array.isArray(sent) ? sent.map((item): unknown => JSON.parse(String(item))) : []
    expect(items).toMatchObject([
      { kind: "thread.updated", sequence: 2, thread: { id: "t", pendingRuntimeRequest: true } },
      { kind: "project.updated", sequence: 3, project: { id: "p", title: "Deck" } },
      removed(4),
    ])

    for (const address of ["ws://127.0.0.1:4774/ws", "wss://off.lan/ws", "wss://other.lan/ws"]) {
      const other = new page.scope.WebSocket(address)
      other.send(request(7))
      other.receive(chunk(7, removed(1)))
    }
    expect(page.taken()).toEqual([])
  })

  describe("settleThreads", () => {
    test("asks every host on the socket of T3 Code and reports once", async () => {
      const page = await connected()
      const [primary, beta] = [page.connect(OWN), page.connect(REMOTE)]
      page.observer.settleThreads([own("t1"), remote("t2"), own("t3")])
      const [first, third] = requests(primary)
      const [second] = requests(beta)
      expect(first).toEqual({
        _tag: "Request",
        id: "9000000000001",
        tag: "orchestration.dispatchCommand",
        payload: {
          type: "thread.settle",
          commandId: expect.stringMatching(/^t3deck-settle-./),
          threadId: "t1",
        },
        headers: [],
      })
      expect(second).toMatchObject({ id: "9000000000002", payload: { threadId: "t2" } })
      expect(third).toMatchObject({ id: "9000000000003", payload: { threadId: "t3" } })
      primary.receive([exit(0), exit("9000000000001"), { _tag: "Pong" }])
      // An answer counts only on the socket of its request.
      primary.receive(exit("9000000000002"))
      beta.receive(chunk("9000000000002", {}))
      beta.receive("9000000000002 is not JSON")
      primary.receive(exit("9000000000003", refusal))
      expect(page.taken()).toEqual([])
      beta.receive(exit("9000000000002"))
      const refused = { threadId: "t3", reason: expect.stringContaining("refused") }
      const messages = page.taken()
      expect(messages).toEqual(result(["t1", "t2"], [refused]))
      expect(JSON.stringify(messages)).not.toContain(SECRET)
      beta.receive(exit("9000000000002"))
      await settle()
      expect(page.taken()).toEqual([])
    })

    test("names the hosts without a socket", async () => {
      const page = await connected()
      const idle = new page.scope.WebSocket(OWN)
      idle.send(JSON.stringify({ _tag: "Ping" }))
      page.connect("wss://off.lan/ws")
      const closed = page.connect(REMOTE)
      closed.close()
      page.observer.settleThreads([own("t1"), remote("t2"), remote("t3", "off"), remote("t4", "x")])
      expect(page.taken()).toEqual(result([], ["t1", "t2", "t3", "t4"].map(offline)))
      const closing = page.connect(REMOTE)
      closing.readyState = 2
      page.observer.settleThreads([remote("t2")])
      expect(page.taken()).toEqual(result([], [offline("t2")]))
      expect([idle, closed, closing].flatMap(requests)).toEqual([])
      page.observer.settleThreads([])
      expect(page.taken()).toEqual(result([], []))
    })

    test("uses the latest open socket", async () => {
      const page = await connected()
      const [first, second] = [page.connect(OWN), page.connect(OWN)]
      page.observer.settleThreads([own("t1")])
      expect([first, second].map((socket) => requests(socket).length)).toEqual([0, 1])
      second.close()
      expect(page.taken()).toEqual(
        result([], [{ threadId: "t1", reason: "The connection to the host was lost" }]),
      )
      page.observer.settleThreads([own("t1")])
      first.receive(exit("9000000000002"))
      expect(page.taken()).toEqual(result(["t1"], []))
    })

    test("gives up on a silent or broken socket", async () => {
      const page = await connected()
      const primary = page.connect(OWN)
      page.observer.settleThreads([own("t1"), own("t2")])
      primary.receive(exit("9000000000001"))
      await vi.advanceTimersByTimeAsync(9_900)
      expect(page.taken()).toEqual([])
      await vi.advanceTimersByTimeAsync(200)
      const silent = { threadId: "t2", reason: "The host did not answer" }
      expect(page.taken()).toEqual(result(["t1"], [silent]))

      vi.spyOn(Socket.prototype, "send").mockImplementation(() => {
        throw new Error(SECRET)
      })
      const broken = new page.scope.WebSocket(REMOTE)
      expect(() => broken.send(request(1))).toThrow(SECRET)
      page.observer.settleThreads([remote("t3")])
      vi.restoreAllMocks()
      const messages = page.taken()
      expect(messages).toMatchObject(result([], [{ threadId: "t3" }]))
      expect(JSON.stringify(messages)).not.toContain(SECRET)
    })
  })

  test("keeps the socket class as it was", () => {
    const page = open({})
    expect(page.scope.WebSocket).not.toBe(Socket)
    expect(page.scope.WebSocket.OPEN).toBe(1)
    const socket = new page.scope.WebSocket("not an address", "protocol")
    expect(socket).toBeInstanceOf(Socket)
    expect(socket).toBeInstanceOf(page.scope.WebSocket)
    expect(socket.protocols).toBe("protocol")
    class Child extends page.scope.WebSocket {}
    expect(new Child("wss://a.lan")).toBeInstanceOf(Child)
  })
})
