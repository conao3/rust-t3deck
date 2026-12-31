import type { RemoteHost } from "./api.ts"
import { MAX_LEVELS } from "./folders.ts"
import type { KeyInput, KeyStage } from "./interceptor.js"

/** Messages of the bridge script in `src/bridge.js`. */
export type BridgeMessage =
  | { type: "t3deck:ready" }
  | { type: "t3deck:key"; stage: KeyStage; key: KeyInput }
  | { type: "t3deck:modifiers"; modifiers: string }
  | { type: "t3deck:prefix-cancel" }
  | { type: "t3deck:location"; pathname: string }
  | { type: "t3deck:session"; authenticated: boolean }
  | { type: "t3deck:hosts-sync"; hosts: ReportedHost[] }
  | { type: "t3deck:host-stream"; environmentId: string; itemsJson: string[] }
  | { type: "t3deck:settle-result"; succeeded: string[]; failed: SettleFailure[] }

/** A thread that its host did not settle. */
export type SettleFailure = { threadId: string; reason: string }

/** A host in the settings of the embedded T3 Code. */
export type ReportedHost = RemoteHost & { enabled: boolean }

type Fields = Record<string, unknown>

const isFields = (value: unknown): value is Fields => typeof value === "object" && value !== null

function parseStage(value: unknown): KeyStage | null {
  if (!isFields(value)) return null
  const { awaiting, level } = value
  if (awaiting !== "IDLE" && awaiting !== "LEVEL" && awaiting !== "SLOT") return null
  return typeof level === "number" && Number.isInteger(level) && level >= 0 && level <= MAX_LEVELS
    ? { awaiting, level }
    : null
}

function parseKey(value: unknown): KeyInput | null {
  if (!isFields(value)) return null
  const { code, key, ctrl, alt, shift, meta, altGraph } = value
  if (typeof code !== "string" || typeof key !== "string") return null
  return {
    code,
    key,
    ctrl: ctrl === true,
    alt: alt === true,
    shift: shift === true,
    meta: meta === true,
    altGraph: altGraph === true,
  }
}

function parseHost(value: unknown): ReportedHost | null {
  if (!isFields(value)) return null
  const { environmentId, label, enabled, snapshotJson } = value
  if (typeof environmentId !== "string" || !environmentId || typeof label !== "string") return null
  if (typeof enabled !== "boolean") return null
  if (snapshotJson !== null && typeof snapshotJson !== "string") return null
  return { environmentId, label, enabled, snapshotJson }
}

function parseFailure(value: unknown): SettleFailure | null {
  if (!isFields(value)) return null
  const { threadId, reason } = value
  return typeof threadId === "string" && typeof reason === "string" ? { threadId, reason } : null
}

const isTexts = (value: unknown): value is string[] =>
  Array.isArray(value) && value.every((item) => typeof item === "string")

/** Tells why threads of a deleted folder show again. */
export function settleProblem(failed: SettleFailure[]): string {
  const reasons = [...new Set(failed.map(({ reason }) => reason))].join("; ")
  const threads = failed.length === 1 ? "1 thread was" : `${failed.length} threads were`
  return `${threads} not settled: ${reasons}.`
}

export function parseBridgeMessage(data: unknown): BridgeMessage | null {
  if (!isFields(data)) return null
  switch (data["type"]) {
    case "t3deck:ready":
    case "t3deck:prefix-cancel":
      return { type: data["type"] }
    case "t3deck:key": {
      const stage = parseStage(data["stage"])
      const key = parseKey(data["key"])
      return stage && key ? { type: "t3deck:key", stage, key } : null
    }
    case "t3deck:modifiers":
      return typeof data["modifiers"] === "string" &&
        /^(?:C-)?(?:M-)?(?:S-)?(?:s-)?$/.test(data["modifiers"])
        ? { type: "t3deck:modifiers", modifiers: data["modifiers"] }
        : null
    case "t3deck:location":
      return typeof data["pathname"] === "string"
        ? { type: "t3deck:location", pathname: data["pathname"] }
        : null
    case "t3deck:session":
      return typeof data["authenticated"] === "boolean"
        ? { type: "t3deck:session", authenticated: data["authenticated"] }
        : null
    case "t3deck:hosts-sync": {
      if (!Array.isArray(data["hosts"])) return null
      const hosts = data["hosts"].map(parseHost)
      // The list replaces the known hosts, so a part of it would remove the others.
      return hosts.every((host) => host !== null) ? { type: "t3deck:hosts-sync", hosts } : null
    }
    case "t3deck:host-stream": {
      const { environmentId, itemsJson } = data
      return typeof environmentId === "string" && isTexts(itemsJson)
        ? { type: "t3deck:host-stream", environmentId, itemsJson }
        : null
    }
    case "t3deck:settle-result": {
      const { succeeded, failed } = data
      if (!isTexts(succeeded) || !Array.isArray(failed)) return null
      const failures = failed.map(parseFailure)
      return failures.every((failure) => failure !== null)
        ? { type: "t3deck:settle-result", succeeded, failed: failures }
        : null
    }
    default:
      return null
  }
}
