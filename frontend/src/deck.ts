import { useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query"
import { useEffect } from "react"
import { api, BASE, type DeckState, type Host, type Thread } from "./api.ts"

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
    const events = new EventSource(`${BASE}api/events`)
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

/** The page of T3 Code that adds and manages hosts. */
export const CONNECTIONS_PATH = "/settings/connections"

/** The route of a thread in the T3 Code web UI, or null while its host is unknown. */
export function threadPath(environmentId: string | null, id: string): string | null {
  if (!environmentId) return null
  return `/${encodeURIComponent(environmentId)}/${encodeURIComponent(id)}`
}

type Shown = Pick<DeckState, "hosts"> & { columns: Pick<DeckState["columns"][number], "threads">[] }

/** The thread of the deck that a route of T3 Code shows. */
export function threadOf(
  { hosts, columns }: Shown,
  pathname: string | null,
): Pick<Thread, "id" | "environmentId"> | null {
  try {
    const [first, second, ...rest] = (pathname ?? "").split("/").slice(1).map(decodeURIComponent)
    if (!first || rest.length > 0) return null
    // A route without a host only counts when the deck shows a thread with this id.
    if (!second) {
      return columns.flatMap(({ threads }) => threads).find(({ id }) => id === first) ?? null
    }
    const isKnown = hosts.some(({ environmentId }) => environmentId === first)
    return isKnown ? { environmentId: first, id: second } : null
  } catch {
    return null
  }
}

/** Short names of the hosts by environment id: `alpha` and `beta` for `my-alpha` and `my-beta`. */
export function hostAliases(hosts: Host[]): Map<string, string> {
  const names = hosts.map(({ label }) => label.split("-"))
  const shortest = Math.min(...names.map((parts) => parts.length))
  let shared = 0
  while (
    hosts.length > 1 &&
    shared < shortest - 1 &&
    names.every((parts) => parts[shared] === names[0]?.[shared])
  ) {
    shared += 1
  }
  return new Map(
    hosts.map(({ environmentId, label }) => [
      environmentId,
      label.split("-").slice(shared).join("-") || label,
    ]),
  )
}
