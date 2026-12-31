import operations from "./api.graphql?raw"
import type { KeyInput, KeyStage } from "./interceptor.js"

export type Indicator = "INPUT" | "WORKING" | "FAILED" | "DONE" | "IDLE"

/** A folder with the folders in it. The API leaves them out at the greatest depth. */
export type Folder = { id: string; title: string; folders?: Folder[] }

export type Os = "LINUX" | "MACOS" | "WINDOWS"

/** Emacs notation. An empty text means that only the prefix chord reaches the command. */
export type Keybindings = {
  os: Os
  /** From level 1 */
  levels: string[]
  prefix: string
  next: string
  previous: string
  parent: string
  child: string
}

export type Preferences = {
  levels: number
  showSettled: boolean
  compactRails: boolean
  toggledLevels: number[]
  proxyPort: number
}

/** A host whose threads the deck shows. The primary one comes first. */
export type Host = { environmentId: string; label: string; primary: boolean; threadCount: number }

/** A host of the embedded T3 Code. Without a snapshot, the deck keeps the threads it has. */
export type RemoteHost = { environmentId: string; label: string; snapshotJson: string | null }

export type Thread = {
  id: string
  environmentId: string
  /** The label of the host */
  host: string
  title: string
  indicator: Indicator
  pinned: boolean
  settled: boolean
  /** Null in Root */
  folderId: string | null
}

export type FolderItem = {
  id: string
  title: string
  /** Folders and shown threads directly in it */
  itemCount: number
  folderCount: number
  threadCount: number
  /** The open threads in it and in all folders below it, which its deletion settles */
  subtreeUnsettledCount: number
}

/** A directory of the sidebar, or an empty place while no folder is selected on its left. */
export type Column = {
  /** Level 1 is on the right. */
  level: number
  isOpen: boolean
  /** Null means Root in an open column. */
  directoryId: string | null
  title: string
  selectedFolderId: string | null
  folders: FolderItem[]
  threads: Thread[]
}

export type DeckState = {
  revision: number
  proxyOrigin: string
  autoPair: boolean
  canPair: boolean
  connection: { status: "CONNECTING" | "LIVE" | "ERROR"; message: string | null }
  server: { url: string; environmentId: string | null; label: string | null } | null
  hosts: Host[]
  /** From the highest level, which shows Root, down to level 1 */
  columns: Column[]
  /** The level of the active column */
  focus: number
  shortcuts: { digits: string[]; prefix: string | null; moves: string[] }
  config: { preferences: Preferences; keybindings: Keybindings; folders: Folder[] }
}

/** A thread and the host that has it. */
export type ThreadTarget = { threadId: string; environmentId: string; primary: boolean }

/** A deleted folder leaves threads that only the embedded T3 Code can settle. */
export type DeletedFolder = { state: DeckState; settleThreads: ThreadTarget[] }

export type KeyResolution = {
  notation: string
  action: string
  ignored: boolean
  stage: KeyStage
}

export type Preset = { os: Os; notes: string[]; keybindings: Keybindings }

export type KeybindingsCheck = {
  problems: string[]
  conflicts: { stroke: string; first: string; second: string }[]
}

type SaveResult =
  | ({ __typename: "DeckState" } & DeckState)
  | { __typename: "Rejection"; problems: string[] }

/** The path of the deck. T3 Code has all other paths of the origin. */
export const BASE = "/__t3deck__/"

let token: string | undefined

/** Sends a request with the token that the server wrote into this page. */
function post(path: string, init: { headers?: Record<string, string>; body?: string } = {}) {
  token ??= document.querySelector<HTMLMetaElement>('meta[name="t3deck-token"]')?.content ?? ""
  return fetch(`${BASE}${path}`, {
    ...init,
    method: "POST",
    headers: { ...init.headers, "x-t3deck-token": token },
  })
}

async function run<T>(operationName: string, variables: object = {}): Promise<T> {
  const response = await post("api/graphql", {
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ query: operations, operationName, variables }),
  })
  // Every run of the server has a token of its own.
  if (response.status === 403) throw new Error("t3deck has started again. Reload this page.")
  if (!response.ok) throw new Error(`t3deck does not answer (HTTP ${response.status})`)
  const answer: { data?: T; errors?: { message: string }[] } = await response.json()
  if (answer.errors?.[0] || !answer.data) {
    throw new Error(answer.errors?.[0]?.message ?? "t3deck sent an empty answer")
  }
  return answer.data
}

/** Settings that the deck refused, with one text per problem. */
export class RejectedError extends Error {
  constructor(readonly problems: string[]) {
    super(problems.join(" "))
  }
}

function accepted(result: SaveResult): DeckState {
  if (result.__typename === "Rejection") throw new RejectedError(result.problems)
  return result
}

export const api = {
  state: async () => (await run<{ state: DeckState }>("State")).state,
  presets: async () => (await run<{ presets: Preset[] }>("Presets")).presets,
  checkKeybindings: async (keybindings: Keybindings) =>
    (await run<{ checkKeybindings: KeybindingsCheck }>("CheckKeybindings", { keybindings }))
      .checkKeybindings,
  resolveKey: async (stage: KeyStage, key: KeyInput, keybindings: Keybindings) =>
    (await run<{ resolveKey: KeyResolution | null }>("ResolveKey", { stage, key, keybindings }))
      .resolveKey,
  pressKey: async (stage: KeyStage, key: KeyInput, openThread: string | null) =>
    (
      await run<{
        pressKey: {
          resolution: KeyResolution
          openThread: string | null
          openEnvironmentId: string | null
          state: DeckState
        }
      }>("PressKey", { stage, key, openThread })
    ).pressKey,
  selectFolder: async (level: number, folderId: string) =>
    (await run<{ selectFolder: DeckState }>("SelectFolder", { level, folderId })).selectFolder,
  openThread: async (level: number, threadId: string) =>
    (await run<{ openThread: DeckState }>("OpenThread", { level, threadId })).openThread,
  /** A directory is a folder, or Root for null. */
  createFolder: async (parentId: string | null, title: string) =>
    (await run<{ createFolder: DeckState }>("CreateFolder", { parentId, title })).createFolder,
  renameFolder: async (id: string, title: string) =>
    (await run<{ renameFolder: DeckState }>("RenameFolder", { id, title })).renameFolder,
  /** The threads that it returns stay hidden until they are settled or cleared. */
  deleteFolder: async (id: string) =>
    (await run<{ deleteFolder: DeletedFolder }>("DeleteFolder", { id })).deleteFolder,
  clearSettling: async (threadIds: string[]) =>
    (await run<{ clearSettling: DeckState }>("ClearSettling", { threadIds })).clearSettling,
  moveFolder: async (id: string, targetParentId: string | null) =>
    (await run<{ moveFolder: DeckState }>("MoveFolder", { id, targetParentId })).moveFolder,
  reorderFolder: async (id: string, direction: -1 | 1) =>
    (await run<{ reorderFolder: DeckState }>("ReorderFolder", { id, direction })).reorderFolder,
  moveThread: async (threadId: string, targetFolderId: string | null) =>
    (await run<{ moveThread: DeckState }>("MoveThread", { threadId, targetFolderId })).moveThread,
  /** The live state brings the result of these two. */
  syncRemoteHosts: async (hosts: RemoteHost[]) => {
    await run("SyncRemoteHosts", { hosts })
  },
  applyRemoteHostItems: async (environmentId: string, itemsJson: string[]) => {
    await run("ApplyRemoteHostItems", { environmentId, itemsJson })
  },
  saveKeybindings: async (keybindings: Keybindings) =>
    accepted(
      (await run<{ saveKeybindings: SaveResult }>("SaveKeybindings", { keybindings }))
        .saveKeybindings,
    ),
  savePreferences: async (preferences: Preferences) =>
    (await run<{ savePreferences: DeckState }>("SavePreferences", { preferences })).savePreferences,
}

/** Asks for the page that signs the embedded T3 Code in. */
export async function requestPairing(): Promise<string> {
  const response = await post("api/pair-local")
  const body: { bootstrapUrl?: string; message?: string } = await response.json()
  if (!response.ok || !body.bootstrapUrl) {
    throw new Error(body.message ?? `pairing failed (HTTP ${response.status})`)
  }
  return body.bootstrapUrl
}
