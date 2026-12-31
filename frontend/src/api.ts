import operations from "./api.graphql?raw"
import type { KeyInput, KeyStage } from "./interceptor.js"

export type Indicator = "INPUT" | "WORKING" | "FAILED" | "DONE" | "IDLE"

export type RuleKind =
  | "ALL"
  | "UNASSIGNED"
  | "TAG"
  | "TITLE"
  | "PROJECT"
  | "HOST"
  | "STATUS"
  | "PINNED"
  | "SETTLED"

export type Dimension = "PROJECT" | "HOST" | "STATUS"

export type Group = {
  id: string
  title: string
  kind: "AUTO" | "MANUAL"
  rule: { kind: RuleKind; value: string } | null
  threads: string[]
  splits: Dimension[]
  /** The API leaves this out in the last tier. */
  groups?: Group[]
}

export type Os = "LINUX" | "MACOS" | "WINDOWS"

/** Emacs notation. An empty text means that only the prefix chord reaches the command. */
export type Keybindings = {
  os: Os
  tiers: string[]
  leaf: string
  prefix: string
  next: string
  previous: string
  parent: string
  child: string
}

export type Preferences = {
  showSettled: boolean
  compactRails: boolean
  toggledTiers: number[]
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
  groupId: string | null
}

export type GroupColumn = {
  tier: number
  title: string | null
  /** Counts from 1 */
  selected: number | null
  groups: { id: string; title: string; generated: boolean; count: number }[]
}

export type DeckState = {
  revision: number
  proxyOrigin: string
  autoPair: boolean
  canPair: boolean
  connection: { status: "CONNECTING" | "LIVE" | "ERROR"; message: string | null }
  server: { url: string; environmentId: string | null; label: string | null } | null
  hosts: Host[]
  projects: { id: string; title: string }[]
  columns: GroupColumn[]
  threads: Thread[]
  /** The active column from 1. The thread column follows the last group column. */
  focus: number
  shortcuts: { digits: string[]; prefix: string | null; moves: string[] }
  config: { preferences: Preferences; keybindings: Keybindings; groups: Group[] }
}

export type KeyResolution = {
  notation: string
  action: string
  ignored: boolean
  stage: KeyStage
}

export type Preset = { os: Os; notes: string[]; keybindings: Keybindings }

export type Template = {
  id: "DEFAULT" | "WORKSPACE" | "DEEP"
  title: string
  description: string
  groups: Group[]
}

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
  templates: async () => (await run<{ templates: Template[] }>("Templates")).templates,
  checkKeybindings: async (keybindings: Keybindings) =>
    (await run<{ checkKeybindings: KeybindingsCheck }>("CheckKeybindings", { keybindings }))
      .checkKeybindings,
  checkGroups: async (groups: Group[]) =>
    (await run<{ checkGroups: string | null }>("CheckGroups", { groups })).checkGroups,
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
  selectItem: async (tier: number, id: string) =>
    (await run<{ selectItem: DeckState }>("SelectItem", { tier, id })).selectItem,
  moveThread: async (threadId: string, groupId: string | null) =>
    (await run<{ moveThread: DeckState }>("MoveThread", { threadId, groupId })).moveThread,
  /** The live state brings the result of these two. */
  syncRemoteHosts: async (hosts: RemoteHost[]) => {
    await run("SyncRemoteHosts", { hosts })
  },
  applyRemoteHostItems: async (environmentId: string, itemsJson: string[]) => {
    await run("ApplyRemoteHostItems", { environmentId, itemsJson })
  },
  saveGroups: async (groups: Group[]) =>
    accepted((await run<{ saveGroups: SaveResult }>("SaveGroups", { groups })).saveGroups),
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
