import { Folder, Keyboard, Layers, Link2, Pin } from "lucide-react"
import { useEffect, useEffectEvent, useRef, useState } from "react"
import { requestPairing, useDeckState, type Indicator, type Thread } from "./deck.ts"
import { ALL, buildGroups, threadPath, type Group } from "./groups.ts"
import { parseBridgeMessage } from "./protocol.ts"
import { matchShortcut, shortcutLabel, type KeyInput } from "./shortcuts.ts"

const INDICATORS: Record<Indicator, { label: string; className: string }> = {
  input: { label: "Needs input", className: "bg-tier" },
  working: { label: "Working", className: "bg-leaf animate-pulse motion-reduce:animate-none" },
  failed: { label: "Failed", className: "bg-alert" },
  done: { label: "Done", className: "bg-text" },
  idle: { label: "Idle", className: "border border-muted/60" },
}

function Badge({ slot, className }: { slot: number; className: string }) {
  return (
    <span className={`w-4 shrink-0 text-center font-mono text-[11px] ${className}`}>
      {slot <= 9 ? slot : ""}
    </span>
  )
}

const ROW =
  "flex w-full items-center gap-2 px-2 py-1.5 text-left hover:bg-line/60 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-tier aria-[current=true]:bg-line"

function GroupColumn(props: { groups: Group[]; active: string; onSelect: (group: Group) => void }) {
  return (
    <nav aria-label="Groups" className="w-40 shrink-0 overflow-y-auto border-r border-line">
      {props.groups.map((group, index) => (
        <button
          key={group.id}
          type="button"
          className={ROW}
          aria-current={group.id === props.active}
          onClick={() => props.onSelect(group)}
        >
          <Badge slot={index + 1} className="text-tier" />
          {group.id === ALL ? (
            <Layers aria-hidden className="size-3.5 shrink-0 text-muted" />
          ) : (
            <Folder aria-hidden className="size-3.5 shrink-0 text-muted" />
          )}
          <span className="min-w-0 flex-1 truncate">{group.title}</span>
          <span className="text-[11px] text-muted tabular-nums">{group.threads.length}</span>
        </button>
      ))}
    </nav>
  )
}

function ThreadColumn(props: {
  threads: Thread[]
  isActive: (thread: Thread) => boolean
  onSelect: (thread: Thread) => void
}) {
  return (
    <nav aria-label="Threads" className="w-64 shrink-0 overflow-y-auto border-r border-line">
      {props.threads.map((thread, index) => (
        <button
          key={thread.id}
          type="button"
          className={ROW}
          title={thread.title}
          aria-current={props.isActive(thread)}
          onClick={() => props.onSelect(thread)}
        >
          <Badge slot={index + 1} className="text-leaf" />
          <span
            role="img"
            aria-label={INDICATORS[thread.indicator].label}
            className={`size-2 shrink-0 rounded-full ${INDICATORS[thread.indicator].className}`}
          />
          <span className="min-w-0 flex-1 truncate">{thread.title}</span>
          {thread.pinned && <Pin aria-label="Pinned" className="size-3 shrink-0 text-muted" />}
        </button>
      ))}
      {props.threads.length === 0 && (
        <p className="p-3 text-muted">No open threads in this group.</p>
      )}
    </nav>
  )
}

export function App() {
  const state = useDeckState()
  const frame = useRef<HTMLIFrameElement>(null)
  const autoPaired = useRef(false)
  const [activeGroup, setActiveGroup] = useState(ALL)
  const [pathname, setPathname] = useState<string | null>(null)
  const [authenticated, setAuthenticated] = useState<boolean | null>(null)
  const [captured, setCaptured] = useState<string | null>(null)
  const [frameUrl, setFrameUrl] = useState<string | null>(null)
  const [pairing, setPairing] = useState<{ busy: boolean; error: string | null }>({
    busy: false,
    error: null,
  })

  const groups = buildGroups(state?.projects ?? [], state?.threads ?? [])
  const group = groups.find((candidate) => candidate.id === activeGroup) ?? groups[0]
  const threads = group?.threads ?? []

  const openThread = (thread: Thread) => {
    const path = state && threadPath(state.server, thread)
    if (!path) return
    if (pathname === null) {
      // The bridge has not reported yet, so nothing in the frame listens.
      setFrameUrl(state.proxyOrigin + path)
    } else {
      frame.current?.contentWindow?.postMessage(
        { type: "t3deck:navigate", path },
        state.proxyOrigin,
      )
    }
    frame.current?.focus()
  }

  const handleKey = (input: KeyInput, source: "sidebar" | "T3 Code"): boolean => {
    const shortcut = matchShortcut(input)
    if (!shortcut) return false
    setCaptured(`${shortcutLabel(shortcut)} from ${source}`)
    if (shortcut.modifier === "M-") {
      const target = groups[shortcut.slot - 1]
      if (target) setActiveGroup(target.id)
    } else if (shortcut.modifier === "C-") {
      const target = threads[shortcut.slot - 1]
      if (target) openThread(target)
    }
    // C-M- belongs to the second tier, which has no column yet.
    return true
  }

  const pair = async () => {
    setPairing({ busy: true, error: null })
    try {
      const url = await requestPairing()
      setAuthenticated(null)
      setFrameUrl(url)
      setPairing({ busy: false, error: null })
    } catch (error) {
      setPairing({ busy: false, error: error instanceof Error ? error.message : String(error) })
    }
  }

  const onKeyDown = useEffectEvent((event: KeyboardEvent) => {
    if (event.getModifierState("AltGraph") || !matchShortcut(event)) return
    event.preventDefault()
    event.stopImmediatePropagation()
    if (!event.repeat) handleKey(event, "sidebar")
  })

  const onMessage = useEffectEvent((event: MessageEvent<unknown>) => {
    if (event.source !== frame.current?.contentWindow || event.origin !== state?.proxyOrigin) return
    const message = parseBridgeMessage(event.data)
    if (message?.type === "t3deck:shortcut") handleKey(message, "T3 Code")
    if (message?.type === "t3deck:location") setPathname(message.pathname)
    if (message?.type === "t3deck:session") {
      setAuthenticated(message.authenticated)
      if (!message.authenticated && state.autoPair && state.canPair && !autoPaired.current) {
        autoPaired.current = true
        void pair()
      }
    }
  })

  useEffect(() => {
    const keydown = (event: KeyboardEvent) => onKeyDown(event)
    const message = (event: MessageEvent<unknown>) => onMessage(event)
    window.addEventListener("keydown", keydown, { capture: true })
    window.addEventListener("message", message)
    return () => {
      window.removeEventListener("keydown", keydown, { capture: true })
      window.removeEventListener("message", message)
    }
  }, [])

  const connection = state?.connection ?? { status: "connecting" as const }
  return (
    <div className="flex h-full flex-col">
      <header className="flex h-8 shrink-0 items-center gap-4 border-b border-line bg-panel px-3 text-xs">
        <strong className="font-semibold">t3deck</strong>
        <span className="flex min-w-0 items-center gap-2" role="status">
          <span
            aria-hidden
            className={`size-2 shrink-0 rounded-full ${
              { live: "bg-leaf", connecting: "bg-tier", error: "bg-alert" }[connection.status]
            }`}
          />
          <span className="truncate text-muted">
            {connection.status === "error"
              ? connection.message
              : connection.status === "connecting"
                ? "Connecting to t3 serve"
                : `${state?.server?.label ?? "t3 serve"} at ${state?.server?.url}`}
          </span>
        </span>
        <span className="ml-auto flex items-center gap-1.5 text-muted">
          <Keyboard aria-hidden className="size-3.5" />
          <span data-testid="captured">{captured ?? "Press M-1 or C-1"}</span>
        </span>
        {authenticated === false && state?.canPair && (
          <button
            type="button"
            disabled={pairing.busy}
            onClick={() => void pair()}
            className="flex items-center gap-1.5 rounded bg-tier px-2 py-0.5 font-medium text-ground hover:brightness-110 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-tier disabled:opacity-60"
          >
            <Link2 aria-hidden className="size-3.5" />
            {pairing.busy ? "Pairing" : "Pair local t3 serve"}
          </button>
        )}
        {pairing.error && (
          <span role="alert" className="truncate text-alert" title={pairing.error}>
            {pairing.error}
          </span>
        )}
      </header>
      <div className="flex min-h-0 flex-1">
        <GroupColumn
          groups={groups}
          active={group?.id ?? ALL}
          onSelect={(target) => setActiveGroup(target.id)}
        />
        <ThreadColumn
          threads={threads}
          isActive={(thread) =>
            pathname !== null && state !== null && threadPath(state.server, thread) === pathname
          }
          onSelect={openThread}
        />
        {state && (
          <iframe
            ref={frame}
            title="T3 Code"
            src={frameUrl ?? `${state.proxyOrigin}/`}
            allow="clipboard-read; clipboard-write; microphone; fullscreen"
            className="min-w-0 flex-1 border-0"
          />
        )}
      </div>
    </div>
  )
}
