import type { KeyInput } from "./shortcuts.ts"

/** Messages of the bridge script in `src/bridge.js`. */
export type BridgeMessage =
  | ({ type: "t3deck:shortcut" } & KeyInput)
  | { type: "t3deck:location"; pathname: string }
  | { type: "t3deck:session"; authenticated: boolean }

export function parseBridgeMessage(data: unknown): BridgeMessage | null {
  if (typeof data !== "object" || data === null || !("type" in data)) return null
  const message = data as Record<string, unknown>
  switch (message["type"]) {
    case "t3deck:shortcut":
      return typeof message["code"] === "string"
        ? {
            type: "t3deck:shortcut",
            code: message["code"],
            ctrlKey: message["ctrlKey"] === true,
            altKey: message["altKey"] === true,
            shiftKey: message["shiftKey"] === true,
            metaKey: message["metaKey"] === true,
          }
        : null
    case "t3deck:location":
      return typeof message["pathname"] === "string"
        ? { type: "t3deck:location", pathname: message["pathname"] }
        : null
    case "t3deck:session":
      return typeof message["authenticated"] === "boolean"
        ? { type: "t3deck:session", authenticated: message["authenticated"] }
        : null
    default:
      return null
  }
}
