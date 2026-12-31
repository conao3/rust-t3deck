const isObject = (value) => typeof value === "object" && value !== null
const objects = (value) => (Array.isArray(value) ? value.filter(isObject) : [])

/** The named fields of an object that hold a text. */
const texts = (value, names) =>
  Object.fromEntries(
    names.filter((name) => typeof value[name] === "string").map((name) => [name, value[name]]),
  )

const THREAD_TEXTS = [
  "id",
  "projectId",
  "title",
  "status",
  "activityRunStatus",
  "latestRunCompletedAt",
  "lastVisitedAt",
  "latestUserMessageAt",
  "updatedAt",
  "pinnedAt",
  "settledOverride",
  "archivedAt",
  "deletedAt",
]

const attempt = (run) => {
  try {
    run()
  } catch {
    // A shape or a browser that this script does not know. The stored snapshots still arrive.
  }
}

const projectOf = (project) => texts(project, ["id", "title", "archivedAt"])

const threadOf = (thread) => {
  const { relationshipToParent, sideChat, workflowStep } = thread.lineage ?? {}
  return {
    ...texts(thread, THREAD_TEXTS),
    lineage: {
      ...texts({ relationshipToParent }, ["relationshipToParent"]),
      sideChat: sideChat === true,
      workflowStep: workflowStep === true,
    },
    // The deck only asks whether there is a request.
    pendingRuntimeRequest: isObject(thread.pendingRuntimeRequest) ? true : null,
  }
}

const snapshotOf = ({ snapshotSequence, projects, threads }) => ({
  snapshotSequence: Number(snapshotSequence),
  projects: objects(projects).map(projectOf),
  threads: objects(threads).map(threadOf),
})

/** An item of the thread list, or null when it changes nothing that the deck shows. */
const itemOf = (item) => {
  if (!isObject(item)) return null
  const { kind } = item
  if (kind === "snapshot") {
    const isRefresh = item.resolvedRepositoryIdentityRoots !== undefined
    return isRefresh ? null : { kind, snapshot: snapshotOf(item.snapshot) }
  }
  const change = { kind, sequence: Number(item.sequence), ...texts(item, ["location"]) }
  if (kind === "project.updated") return { ...change, project: projectOf(item.project) }
  if (kind === "project.removed") return { ...change, ...texts(item, ["projectId"]) }
  if (kind === "thread.updated") return { ...change, thread: threadOf(item.thread) }
  if (kind === "thread.removed") return { ...change, ...texts(item, ["threadId"]) }
  return null
}

/** The stored thread list of a host, or null when the text is not one. */
const readShell = (id, text) => {
  try {
    const { environmentId, snapshot } = JSON.parse(text)
    return environmentId === id ? JSON.stringify(snapshotOf(snapshot)) : null
  } catch {
    return null
  }
}

/** The RPC messages of a frame. */
const messagesOf = (data) => [JSON.parse(data)].flat().filter(isObject)

/** Why a thread was not settled. An answer of a host can hold anything, so none of it is repeated. */
const SETTLE_PROBLEMS = {
  offline: "Host is not connected",
  refused: "The host refused, for example because a thread is still running",
  silent: "The host did not answer",
  closed: "The connection to the host was lost",
}

const SETTLE_TIMEOUT_MS = 10_000

/** `WebSocket.OPEN` */
const SOCKET_OPEN = 1

/**
 * Reports the hosts that T3 Code is connected to, and their threads. The database of T3 Code also
 * holds credentials and its socket addresses carry tickets, so every message is built from named
 * fields, and nothing else leaves this function. T3 Code must work the same when anything here
 * fails.
 */
export function createHostObserver(scope, post) {
  const DATABASE = "t3code:connection-runtime"
  const CATALOG = "catalog"
  const CATALOG_KEY = "document"
  const SHELL = "shell"
  const SUBSCRIBE = "orchestration.subscribeShell"

  /** The hosts in the settings of T3 Code. `origins` stays in this page. */
  let hosts = []
  let started = false
  /** The open sockets that T3 Code sent a request on, in the order of the first one. */
  let rpcSockets = []
  /** The own requests without an answer, by id. */
  const settling = new Map()
  /** T3 Code counts its ids from 0, and it ignores answers to ids that it does not know. */
  let lastRequest = 9_000_000_000_000

  /** The origin of a socket address, without its path and its query. */
  const originOf = (address) => {
    try {
      const { protocol, host } = new URL(address, scope.location.origin)
      return `${protocol.replace(/^http/, "ws")}//${host}`
    } catch {
      return null
    }
  }

  const readCatalog = (text) => {
    const { targets, profiles, disabledEnvironmentIds } = JSON.parse(text)
    if (!Array.isArray(targets)) throw new TypeError("not a catalog")
    const disabled = new Set(disabledEnvironmentIds)
    const found = new Map()
    // A host has one target for every route to it.
    for (const { environmentId, label } of objects(targets)) {
      if (typeof environmentId !== "string" || !environmentId || found.has(environmentId)) continue
      found.set(environmentId, {
        environmentId,
        label: typeof label === "string" ? label : environmentId,
        enabled: !disabled.has(environmentId),
        origins: [],
      })
    }
    for (const { environmentId, wsBaseUrl } of objects(profiles)) {
      if (typeof wsBaseUrl === "string") {
        found.get(environmentId)?.origins.push(originOf(wsBaseUrl))
      }
    }
    return [...found.values()]
  }

  /** Reports all hosts, with the thread list of at most one, which keeps the messages small. */
  const report = (id = null, snapshotJson = null) =>
    post({
      type: "t3deck:hosts-sync",
      hosts: hosts.map(({ environmentId, label, enabled }) => ({
        environmentId,
        label,
        enabled,
        snapshotJson: environmentId === id ? snapshotJson : null,
      })),
    })

  const enabledHost = (id) => hosts.find((host) => host.enabled && host.environmentId === id)

  /** Reads the hosts and their thread lists from the database, and reports them. */
  const load = () => {
    const request = scope.indexedDB.open(DATABASE)
    // T3 Code creates the database, so nothing stays behind when there is none yet.
    request.addEventListener("upgradeneeded", () => {
      request.transaction.abort()
      hosts = []
      report()
    })
    request.addEventListener("success", () => {
      const database = request.result
      // An open connection would keep T3 Code from changing its schema.
      const close = () => database.close()
      database.addEventListener("versionchange", close)
      try {
        const transaction = database.transaction([CATALOG, SHELL], "readonly")
        const shells = []
        let catalog
        const read = transaction.objectStore(CATALOG).get(CATALOG_KEY)
        read.addEventListener("success", () =>
          attempt(() => {
            catalog = typeof read.result === "string" ? readCatalog(read.result) : []
            for (const { environmentId, enabled } of catalog) {
              if (!enabled) continue
              const shell = transaction.objectStore(SHELL).get(environmentId)
              shell.addEventListener("success", () => shells.push([environmentId, shell.result]))
            }
          }),
        )
        transaction.addEventListener("abort", close)
        transaction.addEventListener("complete", () => {
          close()
          attempt(() => {
            if (!catalog) return
            hosts = catalog
            report()
            for (const [id, text] of shells) {
              const snapshot = readShell(id, text)
              if (snapshot) report(id, snapshot)
            }
          })
        })
      } catch {
        close()
      }
    })
  }

  /** Follows a value that T3 Code stored, or removed when there is no text. */
  const stored = (store, key, text) => {
    if (store === SHELL) {
      if (!enabledHost(key)) return
      const empty = JSON.stringify(snapshotOf({ snapshotSequence: 0 }))
      const snapshot = text === undefined ? empty : readShell(key, text)
      if (snapshot) report(key, snapshot)
      return
    }
    // T3 Code keeps copies of broken catalogs under other keys.
    if (key !== CATALOG_KEY) return
    const next = text === undefined ? [] : readCatalog(text)
    const isNew = next.some(({ enabled, environmentId }) => enabled && !enabledHost(environmentId))
    hosts = next
    report()
    if (isNew) load()
  }

  const watchStore = (method, argumentsOf) => {
    const { prototype } = scope.IDBObjectStore
    const original = prototype[method]
    prototype[method] = function (...args) {
      const result = original.apply(this, args)
      attempt(() => {
        const { name, transaction } = this
        if (!started || (name !== CATALOG && name !== SHELL)) return
        if (transaction?.db?.name !== DATABASE) return
        const [key, text] = argumentsOf(args)
        // A write that does not finish changes nothing.
        transaction.addEventListener("complete", () => attempt(() => stored(name, key, text)))
      })
      return result
    }
  }

  const ownOrigin = () => originOf(scope.location.origin)

  /** Ends the own requests that a frame of a socket answers. */
  const receiveAnswers = (socket, data) => {
    if (typeof data !== "string" || ![...settling.keys()].some((id) => data.includes(id))) return
    for (const { _tag: tag, requestId, exit } of messagesOf(data)) {
      const request = tag === "Exit" ? settling.get(String(requestId)) : undefined
      if (request?.socket !== socket) continue
      const { _tag: outcome } = exit ?? {}
      request.finish(outcome === "Success" ? null : SETTLE_PROBLEMS.refused)
    }
  }

  /** Settles one thread, and calls `done` with the problem, or with null. */
  const settleThread = ({ threadId, environmentId, primary }, done) => {
    const origins = primary === true ? [ownOrigin()] : (enabledHost(environmentId)?.origins ?? [])
    const rpc = rpcSockets.findLast(
      ({ origin, socket }) => origins.includes(origin) && socket.readyState === SOCKET_OPEN,
    )
    if (!rpc) {
      done(SETTLE_PROBLEMS.offline)
      return
    }
    lastRequest += 1
    const id = String(lastRequest)
    const finish = (problem) => {
      if (!settling.delete(id)) return
      clearTimeout(timer)
      done(problem)
    }
    const timer = setTimeout(() => finish(SETTLE_PROBLEMS.silent), SETTLE_TIMEOUT_MS)
    settling.set(id, { socket: rpc.socket, finish })
    try {
      const commandId = `t3deck-settle-${crypto.randomUUID()}`
      const request = {
        _tag: "Request",
        id,
        tag: "orchestration.dispatchCommand",
        payload: { type: "thread.settle", commandId, threadId },
        headers: [],
      }
      rpc.send.call(rpc.socket, JSON.stringify(request))
    } catch {
      finish(SETTLE_PROBLEMS.closed)
    }
  }

  /**
   * Remembers the sockets for requests, and follows the thread list on those to remote hosts. The
   * deck follows the own host itself.
   */
  const watchSocket = (socket, address) => {
    const origin = originOf(address)
    if (origin === null) return
    const isRemote = origin !== ownOrigin()
    const requests = new Set()
    const { send } = socket
    let isRpc = false
    socket.send = function (...args) {
      attempt(() => {
        const [data] = args
        if (typeof data !== "string") return
        const subscribes = isRemote && data.includes(SUBSCRIBE)
        if (!subscribes && (isRpc || !data.includes('"Request"'))) return
        for (const { _tag: tag, tag: method, id } of messagesOf(data)) {
          if (tag !== "Request") continue
          if (!isRpc) rpcSockets.push({ origin, socket, send })
          isRpc = true
          if (subscribes && method === SUBSCRIBE) requests.add(JSON.stringify(id))
        }
      })
      return send.apply(this, args)
    }
    socket.addEventListener("close", () => {
      rpcSockets = rpcSockets.filter((rpc) => rpc.socket !== socket)
      for (const request of settling.values()) {
        if (request.socket === socket) request.finish(SETTLE_PROBLEMS.closed)
      }
    })
    socket.addEventListener("message", ({ data }) => attempt(() => receiveAnswers(socket, data)))
    if (!isRemote) return
    socket.addEventListener("message", ({ data }) =>
      attempt(() => {
        if (!started || typeof data !== "string") return
        // The other subscriptions send much more, so only the frames of these requests are parsed.
        if (![...requests].some((id) => data.includes(`"requestId":${id}`))) return
        const host = hosts.find(({ enabled, origins }) => enabled && origins.includes(origin))
        if (!host) return
        const itemsJson = messagesOf(data)
          .filter(({ _tag: tag, requestId }) => {
            return tag === "Chunk" && requests.has(JSON.stringify(requestId))
          })
          .flatMap(({ values }) => objects(values).map(itemOf))
          .filter((item) => item !== null)
          .map((item) => JSON.stringify(item))
        const { environmentId } = host
        if (itemsJson.length > 0) post({ type: "t3deck:host-stream", environmentId, itemsJson })
      }),
    )
  }

  attempt(() => {
    watchStore("put", ([value, key]) => [key, value])
    watchStore("delete", ([key]) => [key, undefined])
  })
  attempt(() => {
    const observed = new Proxy(scope.WebSocket, {
      construct(target, args, caller) {
        const socket = Reflect.construct(target, args, caller === observed ? target : caller)
        attempt(() => watchSocket(socket, args[0]))
        return socket
      },
    })
    scope.WebSocket = observed
  })

  return {
    start() {
      started = true
      attempt(load)
    },
    settleThreads(threads) {
      const targets = objects(threads).filter(({ threadId }) => typeof threadId === "string")
      const succeeded = []
      const failed = []
      let waiting = targets.length
      const finish = () => post({ type: "t3deck:settle-result", succeeded, failed })
      if (waiting === 0) finish()
      for (const target of targets) {
        const { threadId } = target
        settleThread(target, (reason) => {
          if (reason === null) succeeded.push(threadId)
          else failed.push({ threadId, reason })
          waiting -= 1
          if (waiting === 0) finish()
        })
      }
    },
  }
}
