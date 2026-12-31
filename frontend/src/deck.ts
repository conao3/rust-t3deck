import { useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query"
import { useEffect } from "react"
import { api, type DeckState } from "./api.ts"

const STATE = ["state"]

/** Shows a state unless a newer one is already visible. */
export function showState(client: QueryClient, next: DeckState) {
  client.setQueryData<DeckState>(STATE, (shown) =>
    shown && shown.revision > next.revision ? shown : next,
  )
}

/** Follows the live state. `EventSource` connects again by itself. */
export function useDeckState(): DeckState | null {
  const client = useQueryClient()
  useEffect(() => {
    const events = new EventSource("/api/events")
    // Another run of the deck counts its revisions from the start.
    let first = true
    events.addEventListener("open", () => {
      first = true
    })
    events.addEventListener("state", (event: MessageEvent<string>) => {
      const next: DeckState = JSON.parse(event.data)
      if (first) client.setQueryData(STATE, next)
      else showState(client, next)
      first = false
    })
    return () => events.close()
  }, [client])
  return useQuery({ queryKey: STATE, queryFn: api.state, staleTime: Infinity }).data ?? null
}

/** The route of a thread in the T3 Code web UI. */
export function threadPath(server: DeckState["server"], id: string): string | null {
  if (!server?.environmentId) return null
  return `/${encodeURIComponent(server.environmentId)}/${encodeURIComponent(id)}`
}

/** The thread that a route of T3 Code shows. */
export function threadOf(server: DeckState["server"], pathname: string | null): string | null {
  const [, environment, thread, ...rest] = (pathname ?? "").split("/")
  if (!server?.environmentId || !environment || !thread || rest.length > 0) return null
  try {
    return decodeURIComponent(environment) === server.environmentId
      ? decodeURIComponent(thread)
      : null
  } catch {
    return null
  }
}
