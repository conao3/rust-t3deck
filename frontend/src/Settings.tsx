import { useQuery } from "@tanstack/react-query"
import { useEffect, useEffectEvent, useRef, useState } from "react"
import { api, RejectedError, type DeckState, type Keybindings, type KeyResolution } from "./api.ts"
import { MAX_TIERS } from "./groups.ts"
import type { KeyInput, KeyStage } from "./interceptor.js"
import { ActionButton, Choice, DialogFrame, Problems, TextInput, Toggle } from "./ui.tsx"

const OS_NAMES = { LINUX: "Linux", MACOS: "macOS", WINDOWS: "Windows" }

const MODIFIERS = [
  "M-",
  "C-",
  "C-M-",
  "S-",
  "s-",
  "C-S-",
  "M-S-",
  "C-M-S-",
  "C-s-",
  "M-s-",
  "S-s-",
  "C-M-s-",
  "C-S-s-",
  "M-S-s-",
  "C-M-S-s-",
]

const NAMES: Record<string, string> = { C: "Ctrl", M: "Alt", S: "Shift", s: "Super" }

/** The select needs an id, and the stored value of a tier without modifiers is empty. */
const PREFIX_ONLY = "prefix"

const MODIFIER_OPTIONS = [
  { id: PREFIX_ONLY, label: "Prefix only" },
  ...MODIFIERS.map((notation) => ({
    id: notation,
    label: `${notation}   ${notation
      .split("-")
      .filter(Boolean)
      .map((letter) => NAMES[letter])
      .join(" + ")}`,
  })),
]

const CHORDS = [
  ["prefix", "Prefix chord"],
  ["next", "Next in the active column"],
  ["previous", "Previous in the active column"],
  ["parent", "Column to the left"],
  ["child", "Column to the right"],
] as const

const IDLE: KeyStage = { awaiting: "IDLE", tier: 0 }

const FLAGS = [
  ["ctrl", "ctrl"],
  ["alt", "alt"],
  ["shift", "shift"],
  ["meta", "meta"],
  ["altGraph", "AltGraph"],
] as const

/** An empty value leaves the column to the prefix chord. */
function ModifierChoice(props: {
  label: string
  value: string
  onChange: (value: string) => void
}) {
  return (
    <Choice
      label={props.label}
      value={props.value || PREFIX_ONLY}
      options={MODIFIER_OPTIONS}
      onChange={(id) => props.onChange(id === PREFIX_ONLY ? "" : id)}
    />
  )
}

/** Receives the keys of the embedded page while the tester is open. */
export type KeyListener = (key: KeyInput) => void

function KeyTester(props: {
  keybindings: Keybindings
  listen: (listener: KeyListener) => () => void
}) {
  const [tested, setTested] = useState<{ key: KeyInput; resolution: KeyResolution | null } | null>(
    null,
  )
  const [failure, setFailure] = useState<string | null>(null)
  const queue = useRef(Promise.resolve(IDLE))
  const test = useEffectEvent((key: KeyInput) => {
    // Every key starts from the stage that the key before it left.
    queue.current = queue.current.then(async (stage) => {
      try {
        const resolution = await api.resolveKey(stage, key, props.keybindings)
        setTested({ key, resolution })
        setFailure(null)
        return resolution?.stage ?? IDLE
      } catch (error) {
        setFailure(error instanceof Error ? error.message : String(error))
        return IDLE
      }
    })
  })
  const { listen } = props
  useEffect(() => listen((key) => test(key)), [listen])
  const { key, resolution } = tested ?? {}
  return (
    <section aria-labelledby="key-tester" className="flex flex-col gap-2">
      <h3 id="key-tester" className="font-semibold">
        Key tester
      </h3>
      <div
        role="application"
        aria-label="Press keys here to test them"
        // The zone receives keys, which is its only purpose.
        // oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex
        tabIndex={0}
        data-testid="key-tester"
        onKeyDown={(event) => {
          // Escape ends a prefix here instead of closing the dialog. Tab still leaves the zone.
          event.stopPropagation()
          if (event.key !== "Tab") event.preventDefault()
          if (event.repeat) return
          test({
            code: event.code,
            key: event.key,
            ctrl: event.ctrlKey,
            alt: event.altKey,
            shift: event.shiftKey,
            meta: event.metaKey,
            altGraph: event.getModifierState("AltGraph"),
          })
        }}
        className="rounded border border-dashed border-muted/60 bg-ground p-3 outline-none focus:border-solid focus:border-tier"
      >
        {key ? (
          <dl className="grid grid-cols-[6rem_1fr] gap-x-3 gap-y-1 font-mono text-xs">
            <dt className="text-muted">code</dt>
            <dd>{key.code || "(empty)"}</dd>
            <dt className="text-muted">key</dt>
            <dd>{key.key || "(empty)"}</dd>
            <dt className="text-muted">modifiers</dt>
            <dd className="flex flex-wrap gap-1.5">
              {FLAGS.map(([flag, label]) => (
                <span
                  key={flag}
                  className={`rounded border px-1 ${
                    key[flag] ? "border-tier text-tier" : "border-line text-muted/60"
                  }`}
                >
                  {label}
                </span>
              ))}
            </dd>
            <dt className="text-muted">Emacs</dt>
            <dd>{resolution?.notation ?? "-"}</dd>
            <dt className="text-muted">action</dt>
            <dd aria-live="polite">{resolution?.action ?? "Fix the keybindings above first"}</dd>
          </dl>
        ) : (
          <p className="text-muted">
            Click here and press keys. The bindings above apply before you save them.
          </p>
        )}
      </div>
      {failure && <Problems texts={[failure]} />}
    </section>
  )
}

function Editor(props: {
  state: DeckState
  listen: (listener: KeyListener) => () => void
  onSaved: (state: DeckState) => void
  onClose: () => void
}) {
  const [keybindings, setKeybindings] = useState(props.state.config.keybindings)
  const [preferences, setPreferences] = useState(props.state.config.preferences)
  const [port, setPort] = useState(String(preferences.proxyPort))
  const [failures, setFailures] = useState<string[]>([])
  const presets = useQuery({ queryKey: ["presets"], queryFn: api.presets })
  const check = useQuery({
    queryKey: ["check-keybindings", keybindings],
    queryFn: () => api.checkKeybindings(keybindings),
    placeholderData: (previous) => previous,
    gcTime: 0,
  })
  const proxyPort = /^\d{1,5}$/.test(port) ? Number(port) : Number.NaN
  const warnings = [
    ...(check.data?.problems ?? []),
    ...(check.data?.conflicts ?? []).map(
      ({ stroke, first, second }) => `${stroke} is bound to ${first} and ${second}.`,
    ),
    ...(proxyPort <= 65535 ? [] : ["The port is a number from 0 to 65535."]),
  ]
  const tiers = Array.from(
    { length: Math.max(5, keybindings.tiers.length) },
    (_, index) => keybindings.tiers[index] ?? "",
  )
  const setTier = (index: number, modifiers: string) =>
    setKeybindings({ ...keybindings, tiers: tiers.with(index, modifiers) })
  const save = async () => {
    try {
      await api.saveKeybindings(keybindings)
      props.onSaved(await api.savePreferences({ ...preferences, proxyPort }))
      props.onClose()
    } catch (error) {
      setFailures(
        error instanceof RejectedError
          ? error.problems
          : [error instanceof Error ? error.message : String(error)],
      )
    }
  }
  const preset = presets.data?.find(({ os }) => os === keybindings.os)
  return (
    <DialogFrame
      title="Settings"
      isOpen
      onClose={props.onClose}
      footer={
        <>
          <Problems texts={[...new Set([...warnings, ...failures])]} />
          <span className="ml-auto flex shrink-0 gap-2">
            <ActionButton onPress={props.onClose}>Cancel</ActionButton>
            <ActionButton
              tone="primary"
              isDisabled={warnings.length > 0}
              onPress={() => void save()}
            >
              Save settings
            </ActionButton>
          </span>
        </>
      }
    >
      <div className="flex flex-col gap-5">
        <section className="flex flex-col gap-3">
          <h3 className="font-semibold">Keybindings</h3>
          <div className="flex flex-wrap items-center gap-2">
            <span className="text-xs text-muted">Preset:</span>
            {presets.data?.map(({ os, keybindings: bindings }) => (
              <ActionButton
                key={os}
                tone={os === keybindings.os ? "primary" : "plain"}
                onPress={() => setKeybindings(bindings)}
              >
                {OS_NAMES[os]}
              </ActionButton>
            ))}
          </div>
          <ul className="list-disc pl-4 text-xs text-muted">
            {preset?.notes.map((note) => (
              <li key={note}>{note}</li>
            ))}
          </ul>
          <div className="grid grid-cols-3 gap-3">
            {tiers.map((modifiers, index) => {
              const label = `Tier ${index + 1} + 1..9`
              return (
                <ModifierChoice
                  key={label}
                  label={label}
                  value={modifiers}
                  onChange={(next) => setTier(index, next)}
                />
              )
            })}
            <ModifierChoice
              label="Threads + 1..9"
              value={keybindings.leaf}
              onChange={(leaf) => setKeybindings({ ...keybindings, leaf })}
            />
          </div>
          {tiers.length < MAX_TIERS && (
            <span>
              <ActionButton
                onPress={() => setKeybindings({ ...keybindings, tiers: [...tiers, ""] })}
              >
                Add tier {tiers.length + 1}
              </ActionButton>
            </span>
          )}
          <div className="grid grid-cols-3 gap-3">
            {CHORDS.map(([name, label]) => (
              <TextInput
                key={name}
                mono
                label={label}
                value={keybindings[name]}
                onChange={(value) => setKeybindings({ ...keybindings, [name]: value })}
              />
            ))}
          </div>
          <p className="text-xs text-muted">
            After the prefix chord, press the number of a tier (0 for threads) and then a slot.
            Escape cancels. An empty chord is off.
          </p>
        </section>
        <KeyTester keybindings={keybindings} listen={props.listen} />
        <section className="flex flex-col items-start gap-3">
          <h3 className="font-semibold">Sidebar</h3>
          <Toggle
            label="Show settled threads"
            isSelected={preferences.showSettled}
            onChange={(showSettled) => setPreferences({ ...preferences, showSettled })}
          />
          <Toggle
            label="Compact ancestor rails"
            isSelected={preferences.compactRails}
            onChange={(compactRails) =>
              // The exceptions belong to the previous mode.
              setPreferences({ ...preferences, compactRails, toggledTiers: [] })
            }
          />
          <TextInput
            numeric
            label="Port of t3deck and the embedded T3 Code, from the next start (0: any free port)"
            value={port}
            onChange={setPort}
          />
        </section>
      </div>
    </DialogFrame>
  )
}

/** Mounts with every opening, so that each one starts from the stored settings. */
export function Settings({
  isOpen,
  ...props
}: {
  isOpen: boolean
  state: DeckState
  listen: (listener: KeyListener) => () => void
  onSaved: (state: DeckState) => void
  onClose: () => void
}) {
  return isOpen ? <Editor {...props} /> : null
}
