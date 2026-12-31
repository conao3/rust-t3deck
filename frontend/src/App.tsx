import { useQueryClient } from "@tanstack/react-query"
import {
  Keyboard,
  Link2,
  PanelLeftClose,
  PanelLeftOpen,
  Server,
  Settings as Gear,
} from "lucide-react"
import { useCallback, useEffect, useEffectEvent, useRef, useState } from "react"
import { Button } from "react-aria-components"
import { api, requestPairing, type DeckState } from "./api.ts"
import { Columns } from "./Columns.tsx"
import { CONNECTIONS_PATH, showState, threadOf, threadPath, useDeckState } from "./deck.ts"
import { createInterceptor, type KeyInput, type KeyStage } from "./interceptor.js"
import { parseBridgeMessage, settleProblem } from "./protocol.ts"
import { Settings, type KeyListener } from "./Settings.tsx"
import { ActionButton, FOCUS, IconButton } from "./ui.tsx"

const errorText = (error: unknown) => (error instanceof Error ? error.message : String(error))

/** Delays showing jump numbers so quick shortcuts like Ctrl+C do not flash the sidebar. */
const SLOT_HINT_DELAY_MS = 200

function useShownModifiers(held: string): string {
  const isHeld = held !== ""
  const [ready, setReady] = useState(false)
  useEffect(() => {
    if (!isHeld) return undefined
    const timer = setTimeout(() => setReady(true), SLOT_HINT_DELAY_MS)
    return () => {
      clearTimeout(timer)
      setReady(false)
    }
  }, [isHeld])
  return isHeld && ready ? held : ""
}

function Status({ state }: { state: DeckState | null }) {
  const connection = state?.connection ?? { status: "CONNECTING" as const, message: null }
  const color = { LIVE: "bg-leaf", CONNECTING: "bg-tier", ERROR: "bg-alert" }[connection.status]
  const text = {
    LIVE: `${state?.server?.label ?? "t3 serve"} at ${state?.server?.url}`,
    CONNECTING: "Connecting to t3 serve",
    ERROR: connection.message ?? "No connection",
  }[connection.status]
  return (
    <span className="flex min-w-0 shrink items-center gap-2" role="status" title={text}>
      <span aria-hidden className={`size-2 shrink-0 rounded-full ${color}`} />
      <span className="truncate text-muted">{text}</span>
    </span>
  )
}

function Breadcrumb({ state }: { state: DeckState | null }) {
  const titles = (state?.columns ?? []).flatMap(({ folders, selectedFolderId }) =>
    folders.filter(({ id }) => id === selectedFolderId).map(({ title }) => title),
  )
  return (
    <span aria-label="Selected folders" className="min-w-0 truncate font-medium">
      {titles.join(" / ")}
    </span>
  )
}

export function App() {
  const client = useQueryClient()
  const state = useDeckState()
  const frame = useRef<HTMLIFrameElement>(null)
  const autoPaired = useRef(false)
  const [interceptor] = useState(createInterceptor)
  const keys = useRef(Promise.resolve())
  const reports = useRef(Promise.resolve())
  const testers = useRef(new Set<KeyListener>())
  const [pathname, setPathname] = useState<string | null>(null)
  const [authenticated, setAuthenticated] = useState<boolean | null>(null)
  const [captured, setCaptured] = useState<string | null>(null)
  const [pending, setPending] = useState<string[]>([])
  const [pendingLevel, setPendingLevel] = useState<number | null>(null)
  const [localModifiers, setLocalModifiers] = useState("")
  const [frameModifiers, setFrameModifiers] = useState("")
  const [frameUrl, setFrameUrl] = useState<string | null>(null)
  const [dialog, setDialog] = useState<"settings" | "question" | null>(null)
  const [isHidden, setIsHidden] = useState(false)
  const [isDragging, setIsDragging] = useState(false)
  const [failure, setFailure] = useState<string | null>(null)
  const [isPairing, setIsPairing] = useState(false)

  const show = (next: DeckState) => {
    setFailure(null)
    showState(client, next)
  }
  const apply = (change: Promise<DeckState>) =>
    void change.then(show, (error: unknown) => setFailure(errorText(error)))

  const navigate = (path: string) => {
    if (!state) return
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
  const openThread = (environmentId: string | null, id: string) => {
    const path = threadPath(environmentId, id)
    if (path) navigate(path)
  }

  /** Shows threads again that are not settled, and why. */
  const restore = async (threadIds: string[], problem: string) => {
    try {
      show(await api.clearSettling(threadIds))
      setFailure(problem)
    } catch (error) {
      setFailure(errorText(error))
    }
  }
  const deleteFolder = async (id: string) => {
    try {
      const { state: next, settleThreads } = await api.deleteFolder(id)
      show(next)
      if (settleThreads.length === 0) return
      const page = frame.current?.contentWindow
      if (page && pathname !== null && authenticated) {
        page.postMessage({ type: "t3deck:settle", threads: settleThreads }, next.proxyOrigin)
        return
      }
      const threadIds = settleThreads.map(({ threadId }) => threadId)
      await restore(threadIds, "The threads were not settled. T3 Code is not signed in yet.")
    } catch (error) {
      setFailure(errorText(error))
    }
  }

  const press = useEffectEvent(async (stage: KeyStage, key: KeyInput) => {
    try {
      const current = state && threadOf(state, pathname)
      const pressed = await api.pressKey(stage, key, current?.id ?? null)
      const { notation, action, stage: next } = pressed.resolution
      setCaptured(`${notation}: ${action}`)
      setPending((notations) =>
        next.awaiting === "IDLE" ? [] : [...(stage.awaiting === "IDLE" ? [] : notations), notation],
      )
      setPendingLevel(next.awaiting === "SLOT" ? next.level : null)
      show(pressed.state)
      if (pressed.openThread) openThread(pressed.openEnvironmentId, pressed.openThread)
    } catch (error) {
      setPending([])
      setPendingLevel(null)
      setFailure(errorText(error))
    }
  })
  /** Runs keys one after another, because each one can depend on the selection before it. */
  const enqueue = (stage: KeyStage, key: KeyInput) => {
    keys.current = keys.current.then(() => press(stage, key))
  }

  /** Forwards what T3 Code knows of its hosts one after another, because changes build on the ones before. */
  const report = (send: () => Promise<void>) => {
    reports.current = reports.current
      .then(send)
      .catch((error: unknown) => setFailure(errorText(error)))
  }

  const configureFrame = useEffectEvent(() => {
    if (!state) return
    const { digits, prefix, moves } = state.shortcuts
    const captureMode = dialog === "settings"
    interceptor.configure({ shortcuts: digits, prefix, columnNav: moves, captureMode: false })
    frame.current?.contentWindow?.postMessage(
      { type: "t3deck:config", shortcuts: digits, prefix, columnNav: moves, captureMode },
      state.proxyOrigin,
    )
  })
  const shortcuts = JSON.stringify(state?.shortcuts)
  useEffect(() => configureFrame(), [shortcuts, dialog])

  const pair = async () => {
    setIsPairing(true)
    try {
      const url = await requestPairing()
      setAuthenticated(null)
      setFrameUrl(url)
      setFailure(null)
    } catch (error) {
      setFailure(errorText(error))
    }
    setIsPairing(false)
  }
  const pairOnce = useEffectEvent(() => void pair())
  const autoPair = state?.autoPair ?? false
  const canPair = state?.canPair ?? false
  // The session and the local server are reported in any order.
  useEffect(() => {
    if (authenticated !== false || !autoPair || !canPair || autoPaired.current) return
    autoPaired.current = true
    pairOnce()
  }, [authenticated, autoPair, canPair])

  const onKeyDown = useEffectEvent((event: KeyboardEvent) => {
    if (dialog) {
      setLocalModifiers(interceptor.clearModifiers())
      return
    }
    setLocalModifiers(interceptor.trackKey(event))
    const taken = interceptor.handle(event)
    if (!taken) return
    event.preventDefault()
    event.stopImmediatePropagation()
    if (taken.key) enqueue(taken.stage, taken.key)
  })

  const onKeyUp = useEffectEvent((event: KeyboardEvent) => {
    setLocalModifiers(dialog ? interceptor.clearModifiers() : interceptor.trackKey(event))
  })

  const onMessage = useEffectEvent((event: MessageEvent<unknown>) => {
    if (event.source !== frame.current?.contentWindow || event.origin !== state?.proxyOrigin) return
    const message = parseBridgeMessage(event.data)
    switch (message?.type) {
      case "t3deck:ready":
        setFrameModifiers("")
        configureFrame()
        break
      case "t3deck:location":
        setPathname(message.pathname)
        configureFrame()
        break
      case "t3deck:key":
        if (dialog === "settings") for (const test of testers.current) test(message.key)
        else if (!dialog) enqueue(message.stage, message.key)
        break
      case "t3deck:modifiers":
        setFrameModifiers(message.modifiers)
        break
      case "t3deck:prefix-cancel":
        setPending([])
        setPendingLevel(null)
        break
      case "t3deck:session":
        setAuthenticated(message.authenticated)
        break
      case "t3deck:hosts-sync": {
        // T3 Code does not connect to a disabled host.
        const hosts = message.hosts
          .filter(({ enabled }) => enabled)
          .map(({ environmentId, label, snapshotJson }) => ({ environmentId, label, snapshotJson }))
        report(() => api.syncRemoteHosts(hosts))
        break
      }
      case "t3deck:host-stream":
        report(() => api.applyRemoteHostItems(message.environmentId, message.itemsJson))
        break
      case "t3deck:settle-result": {
        const { failed } = message
        const threadIds = failed.map(({ threadId }) => threadId)
        if (failed.length > 0) void restore(threadIds, settleProblem(failed))
        break
      }
      case undefined:
    }
  })

  useEffect(() => {
    const keydown = (event: KeyboardEvent) => onKeyDown(event)
    const keyup = (event: KeyboardEvent) => onKeyUp(event)
    const message = (event: MessageEvent<unknown>) => onMessage(event)
    const clear = () => setLocalModifiers(interceptor.clearModifiers())
    // The other page starts its own prefix sequence.
    const blur = () => {
      clear()
      if (interceptor.reset()) {
        setPending([])
        setPendingLevel(null)
      }
    }
    window.addEventListener("keydown", keydown, { capture: true })
    window.addEventListener("keyup", keyup, { capture: true })
    window.addEventListener("paste", clear, { capture: true })
    window.addEventListener("message", message)
    window.addEventListener("blur", blur)
    return () => {
      window.removeEventListener("keydown", keydown, { capture: true })
      window.removeEventListener("keyup", keyup, { capture: true })
      window.removeEventListener("paste", clear, { capture: true })
      window.removeEventListener("message", message)
      window.removeEventListener("blur", blur)
    }
  }, [interceptor])

  const shownModifiers = useShownModifiers(dialog ? "" : localModifiers || frameModifiers)

  const listen = useCallback((listener: KeyListener) => {
    testers.current.add(listener)
    return () => void testers.current.delete(listener)
  }, [])

  const toggleLevel = (level: number) => {
    if (!state) return
    const { preferences } = state.config
    const toggled = new Set(preferences.toggledLevels)
    if (!toggled.delete(level)) toggled.add(level)
    apply(api.savePreferences({ ...preferences, toggledLevels: [...toggled] }))
  }

  return (
    <div className="flex h-full flex-col">
      <header className="flex h-9 shrink-0 items-center gap-3 border-b border-line bg-panel px-2 text-xs">
        <IconButton
          label={isHidden ? "Show the sidebar" : "Hide the sidebar"}
          onPress={() => setIsHidden(!isHidden)}
        >
          {isHidden ? (
            <PanelLeftOpen aria-hidden className="size-4" />
          ) : (
            <PanelLeftClose aria-hidden className="size-4" />
          )}
        </IconButton>
        <strong className="font-semibold">t3deck</strong>
        <Status state={state} />
        <Breadcrumb state={state} />
        <span className="ml-auto flex shrink-0 items-center gap-1.5 text-muted">
          {pending.length > 0 && (
            <span
              data-testid="pending"
              className="rounded-full bg-tier px-2 py-0.5 font-mono font-medium text-ground"
            >
              {pending.join(" ")} …
            </span>
          )}
          <Keyboard aria-hidden className="size-3.5" />
          <span data-testid="captured">{captured ?? "No shortcut yet"}</span>
        </span>
        {failure && (
          <span role="alert" className="max-w-80 truncate text-alert" title={failure}>
            {failure}
          </span>
        )}
        {authenticated === false && canPair && (
          <ActionButton tone="primary" isDisabled={isPairing} onPress={() => void pair()}>
            <Link2 aria-hidden className="size-3.5" />
            {isPairing ? "Pairing" : "Pair local t3 serve"}
          </ActionButton>
        )}
        <span className="flex shrink-0 items-center">
          <span title="T3 Code connections (add or manage hosts)">
            <Button
              aria-label={`T3 Code connections, hosts: ${state?.hosts.length ?? 0}`}
              isDisabled={!state}
              onPress={() => navigate(CONNECTIONS_PATH)}
              className={`flex h-6 items-center gap-1 rounded px-1 text-muted tabular-nums data-[hovered]:bg-line data-[hovered]:text-text data-[disabled]:opacity-30 ${FOCUS}`}
            >
              <Server aria-hidden className="size-4" />
              {state?.hosts.length ?? 0}
            </Button>
          </span>
          <IconButton label="Settings" isDisabled={!state} onPress={() => setDialog("settings")}>
            <Gear aria-hidden className="size-4" />
          </IconButton>
        </span>
      </header>
      <div className="flex min-h-0 flex-1">
        {state && !isHidden && (
          <Columns
            state={state}
            openThread={threadOf(state, pathname)}
            heldModifiers={shownModifiers}
            pendingLevel={dialog ? null : pendingLevel}
            apply={apply}
            onOpen={(level, { environmentId, id }) => {
              openThread(environmentId, id)
              apply(api.openThread(level, id))
            }}
            onToggleLevel={toggleLevel}
            onDeleteFolder={(id) => void deleteFolder(id)}
            onAsking={(isAsking) => setDialog(isAsking ? "question" : null)}
            onDragging={setIsDragging}
          />
        )}
        {state && (
          <iframe
            ref={frame}
            title="T3 Code"
            src={frameUrl ?? `${state.proxyOrigin}/`}
            allow="clipboard-read; clipboard-write; microphone; fullscreen"
            // T3 Code would take what is dragged over it.
            className={`min-w-0 flex-1 border-0 ${isDragging ? "pointer-events-none" : ""}`}
          />
        )}
      </div>
      {state && (
        <Settings
          isOpen={dialog === "settings"}
          state={state}
          listen={listen}
          onSaved={show}
          onClose={() => setDialog(null)}
        />
      )}
    </div>
  )
}
