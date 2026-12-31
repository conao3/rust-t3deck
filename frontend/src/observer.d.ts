import type { BridgeMessage } from "./protocol.ts"

type HostMessage = Extract<
  BridgeMessage,
  { type: "t3deck:hosts-sync" } | { type: "t3deck:host-stream" }
>

/** The parts of `window` that the observer uses. */
export type ObservedScope = Pick<Window, "indexedDB" | "location"> & {
  IDBObjectStore: { prototype: Pick<IDBObjectStore, "put" | "delete"> }
  WebSocket: new (url: string | URL, protocols?: string | string[]) => WebSocket
}

export type HostObserver = {
  /** Reports the stored hosts, and every change from then on */
  start(): void
}

/** Installs the hooks at once. */
export function createHostObserver(
  scope: ObservedScope,
  post: (message: HostMessage) => void,
): HostObserver
