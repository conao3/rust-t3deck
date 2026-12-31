import { useEffect, useState } from "react"

export type Indicator = "input" | "working" | "failed" | "done" | "idle"

export type Project = { id: string; title: string }

export type Thread = {
  id: string
  projectId: string
  title: string
  indicator: Indicator
  pinned: boolean
}

/** The state that `/api/state` and `/api/events` publish. */
export type DeckState = {
  proxyOrigin: string
  autoPair: boolean
  canPair: boolean
  connection: { status: "connecting" | "live" } | { status: "error"; message: string }
  server: {
    url: string
    version: string | null
    environmentId: string | null
    label: string | null
  } | null
  projects: Project[]
  threads: Thread[]
}

/** Follows the live state. `EventSource` connects again by itself. */
export function useDeckState(): DeckState | null {
  const [state, setState] = useState<DeckState | null>(null)
  useEffect(() => {
    const events = new EventSource("/api/events")
    events.addEventListener("state", (event: MessageEvent<string>) => {
      const next: DeckState = JSON.parse(event.data)
      setState(next)
    })
    return () => events.close()
  }, [])
  return state
}

/** Asks the deck server for the page that signs the embedded T3 Code in. */
export async function requestPairing(): Promise<string> {
  const response = await fetch("/api/pair-local", { method: "POST" })
  const body: { bootstrapUrl?: string; message?: string } = await response.json()
  if (!response.ok || !body.bootstrapUrl) {
    throw new Error(body.message ?? `pairing failed (HTTP ${response.status})`)
  }
  return body.bootstrapUrl
}
