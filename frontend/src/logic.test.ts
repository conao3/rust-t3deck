import { describe, expect, test, vi } from "vite-plus/test"
import { api, requestPairing, type Folder, type Keybindings, type Thread } from "./api.ts"
import { CONNECTIONS_PATH, hostAliases, threadOf, threadPath } from "./deck.ts"
import { canDrop, deletionQuestion, hint, placed, showSlots } from "./folders.ts"
import { createInterceptor } from "./interceptor.js"
import vectors from "./key-vectors.json"
import { parseBridgeMessage, settleProblem } from "./protocol.ts"

type Fields = { altGraph?: boolean; repeat?: boolean; isComposing?: boolean }

/** A key event with modifiers in Emacs notation. */
const event = (code: string, key: string, modifiers = "", fields: Fields = {}) => ({
  code,
  key,
  ctrlKey: modifiers.includes("C-"),
  altKey: modifiers.includes("M-"),
  shiftKey: modifiers.includes("S-"),
  metaKey: modifiers.includes("s-"),
  repeat: fields.repeat ?? false,
  isComposing: fields.isComposing ?? false,
  getModifierState: (name: string) => name === "AltGraph" && fields.altGraph === true,
})

const modifierEvent = (
  type: "keydown" | "keyup",
  key: string,
  modifiers = "",
  altGraph = false,
) => ({
  type,
  ...event("", key, modifiers, { altGraph }),
})

test("every request carries the token of the page", async () => {
  const send = vi.fn<typeof fetch>(async () =>
    Response.json({ data: { presets: [] }, bootstrapUrl: "http://127.0.0.1:4774/?token=x" }),
  )
  vi.stubGlobal("fetch", send)
  vi.stubGlobal("document", { querySelector: () => ({ content: "abc" }) })
  await api.presets()
  await requestPairing()
  vi.unstubAllGlobals()
  expect(send.mock.calls.map(([url]) => url)).toEqual([
    "/__t3deck__/api/graphql",
    "/__t3deck__/api/pair-local",
  ])
  for (const [, init] of send.mock.calls) {
    expect(init?.method).toBe("POST")
    expect(new Headers(init?.headers).get("x-t3deck-token")).toBe("abc")
  }
})

const intercept = (captureMode = false) => {
  const interceptor = createInterceptor()
  const config = { shortcuts: ["M-", "C-"], prefix: "C-x", columnNav: ["C-M-n"], captureMode }
  interceptor.configure(config)
  return { interceptor, config }
}

type Shortcuts = (typeof vectors.keymaps)[number]["shortcuts"]

const configOf = ({ digits, prefix, moves }: Shortcuts) => ({
  shortcuts: digits,
  prefix,
  columnNav: moves,
})

/** Brings a new interceptor to a stage of the vectors. */
const reach = (stage: number, shortcuts: Shortcuts) => {
  const interceptor = createInterceptor()
  const { digits, prefix, moves } = shortcuts
  interceptor.configure({ shortcuts: digits, prefix, columnNav: moves, captureMode: false })
  if (stage > 0) {
    const chord = prefix ?? ""
    expect(interceptor.handle(event("", chord.at(-1) ?? "", chord))).not.toBeNull()
  }
  if (stage > 1) interceptor.handle(event("Digit4", "4"))
  return interceptor
}

describe("interceptor", () => {
  const stageLetter = { IDLE: () => "i", LEVEL: () => "l", SLOT: (level: number) => String(level) }

  test("takes the same keys as the Lean core", () => {
    const names = ["C-", "M-", "S-", "s-"]
    let count = 0
    for (const { shortcuts, outcomes } of vectors.keymaps) {
      outcomes.forEach((keys, stage) => {
        keys.forEach((expected, index) => {
          const [code = "", key = ""] = vectors.keys[index] ?? []
          const actual = Array.from(expected, (_, bits) => {
            const interceptor = reach(stage, shortcuts)
            const modifiers = names.filter((__, bit) => bits & (1 << bit)).join("")
            const taken = interceptor.handle(
              event(code, key, modifiers, { altGraph: (bits & 16) !== 0 }),
            )
            if (!taken) return "-"
            // The next key reports the stage that this one left.
            interceptor.configure({ ...configOf(shortcuts), captureMode: false })
            const after = interceptor.handle(event("Escape", "Escape"))
            const { awaiting, level } = after?.key
              ? after.stage
              : { awaiting: "IDLE" as const, level: 0 }
            count += 1
            return stageLetter[awaiting](level)
          })
          expect(actual.join(""), `${stage} ${code} ${key}`).toBe(expected)
        })
      })
    }
    expect(count).toBeGreaterThan(1000)
  })

  test("sends the event with the stage before it", () => {
    const { interceptor } = intercept()
    const fields = { ctrl: true, alt: false, shift: false, meta: false, altGraph: false }
    expect(interceptor.handle(event("KeyX", "x", "C-"))).toEqual({
      stage: { awaiting: "IDLE", level: 0 },
      key: { code: "KeyX", key: "x", ...fields },
    })
    expect(interceptor.handle(event("Digit2", "2"))).toMatchObject({ stage: { awaiting: "LEVEL" } })
    expect(interceptor.handle(event("Digit3", "3"))).toMatchObject({
      stage: { awaiting: "SLOT", level: 2 },
    })
    expect(interceptor.handle(event("Digit3", "3"))).toBeNull()
  })

  test.each(["0", "9"])("ends a sequence at %s, which names no level", (digit) => {
    const { interceptor } = intercept()
    interceptor.handle(event("KeyX", "x", "C-"))
    expect(interceptor.handle(event(`Digit${digit}`, digit))).toHaveProperty("key")
    expect(interceptor.reset()).toBe(false)
  })

  test("swallows held keys, but repeats movements", () => {
    const { interceptor } = intercept()
    const held = { repeat: true }
    expect(interceptor.handle(event("Digit1", "1", "M-", held))).toEqual({})
    expect(interceptor.handle(event("KeyN", "n", "C-M-", held))).toHaveProperty("key")
    interceptor.handle(event("KeyX", "x", "C-"))
    expect(interceptor.handle(event("KeyX", "x", "C-", held))).toEqual({})
    expect(interceptor.reset()).toBe(true)
    expect(interceptor.reset()).toBe(false)
  })

  test("keeps a sequence when the same settings arrive again", () => {
    const { interceptor, config } = intercept()
    interceptor.handle(event("KeyX", "x", "C-"))
    interceptor.configure({ ...config })
    expect(interceptor.reset()).toBe(true)
    interceptor.handle(event("KeyX", "x", "C-"))
    interceptor.configure({ ...config, prefix: "C-c" })
    expect(interceptor.reset()).toBe(false)
  })

  test("takes nothing before the settings, during input methods, and everything for the tester", () => {
    expect(createInterceptor().handle(event("Digit1", "1", "M-"))).toBeNull()
    const composing = event("Digit1", "1", "M-", { isComposing: true })
    expect(intercept().interceptor.handle(composing)).toBeNull()
    expect(intercept(true).interceptor.handle(event("KeyQ", "q"))).toHaveProperty("key.key", "q")
  })

  test("tracks held shortcut modifiers across keydown, keyup and reset", () => {
    const interceptor = createInterceptor()
    expect(interceptor.trackKey(modifierEvent("keydown", "Control"))).toBe("C-")
    expect(interceptor.trackKey(modifierEvent("keydown", "Alt", "C-"))).toBe("C-M-")
    expect(interceptor.trackKey(modifierEvent("keydown", "1", "C-M-"))).toBe("C-M-")
    expect(interceptor.trackKey(modifierEvent("keyup", "Alt", "C-"))).toBe("C-")
    expect(interceptor.trackKey(modifierEvent("keyup", "Control"))).toBe("")
    // A stray modifier flag on a non-modifier key does not turn hints on.
    expect(interceptor.trackKey(modifierEvent("keydown", "v", "s-"))).toBe("")
    // AltGraph clears held modifiers instead of activating Ctrl+Alt.
    expect(interceptor.trackKey(modifierEvent("keydown", "Control"))).toBe("C-")
    expect(interceptor.trackKey(modifierEvent("keydown", "AltGraph", "C-M-", true))).toBe("")
    expect(interceptor.trackKey(modifierEvent("keydown", "Super"))).toBe("s-")
    expect(interceptor.clearModifiers()).toBe("")
  })
})

const folder = (id: string, folders: Folder[] = []): Folder => ({
  id,
  title: id.toUpperCase(),
  folders,
})

describe("folders", () => {
  const tree = [folder("a", [folder("b", [folder("c")]), folder("d")]), folder("e")]

  test("are listed with their paths", () => {
    expect(placed(tree).map(({ titles }) => titles.join(" / "))).toEqual([
      "A",
      "A / B",
      "A / B / C",
      "A / D",
      "E",
    ])
  })

  test("take a thread from every other directory", () => {
    const thread = { kind: "thread", id: "t", folderId: "b" } as const
    expect([null, "a", "b", "c"].map((id) => canDrop(tree, thread, id))).toEqual([
      true,
      true,
      false,
      true,
    ])
    expect(canDrop(tree, { ...thread, folderId: null }, null)).toBe(false)
  })

  test("take a folder that does not hold them", () => {
    const targets = [null, "a", "b", "c", "d", "e"]
    const allowed = (id: string) =>
      targets.filter((target) => canDrop(tree, { kind: "folder", id }, target))
    expect(allowed("a")).toEqual(["e"])
    expect(allowed("b")).toEqual([null, "d", "e"])
    expect(allowed("c")).toEqual([null, "a", "d", "e"])
    expect(allowed("e")).toEqual(["a", "b", "c", "d"])
    expect(allowed("gone")).toEqual([])
  })

  test("nest up to seven deep", () => {
    const names = ["f1", "f2", "f3", "f4", "f5", "f6", "f7"]
    const deep = names.reduceRight<Folder[]>((below, id) => [folder(id, below)], [])
    const all = [...deep, folder("one"), folder("two", [folder("below")])]
    expect(canDrop(all, { kind: "folder", id: "one" }, "f6")).toBe(true)
    expect(canDrop(all, { kind: "folder", id: "one" }, "f7")).toBe(false)
    expect(canDrop(all, { kind: "folder", id: "two" }, "f5")).toBe(true)
    expect(canDrop(all, { kind: "folder", id: "two" }, "f6")).toBe(false)
  })
})

test("a deletion names what it settles", () => {
  expect([0, 1, 12].map((count) => deletionQuestion("Work", count))).toEqual([
    'Delete "Work"?',
    'Delete "Work" and settle 1 thread?',
    'Delete "Work" and settle 12 threads?',
  ])
  const failed = ["Offline", "Refused", "Offline"].map((reason, index) => ({
    threadId: String(index),
    reason,
  }))
  expect(settleProblem(failed)).toBe("3 threads were not settled: Offline; Refused.")
  expect(settleProblem(failed.slice(1, 2))).toBe("1 thread was not settled: Refused.")
})

describe("hint", () => {
  const keybindings: Keybindings = {
    os: "LINUX",
    levels: ["C-", "M-", ""],
    prefix: "C-x",
    next: "",
    previous: "",
    parent: "",
    child: "",
  }

  test("prefers modifiers over the prefix", () => {
    expect([1, 2, 3, 7].map((level) => hint(keybindings, level))).toEqual([
      "C-",
      "M-",
      "C-x 3",
      "C-x 7",
    ])
    expect(hint({ ...keybindings, prefix: "" }, 3)).toBeNull()
  })

  test("shows slot numbers only for matching held modifiers or a pending prefix level", () => {
    const bindings: Keybindings = { ...keybindings, levels: ["C-", "M-", "M-C-", ""] }
    const shown = (held: string, pending: number | null) =>
      [1, 2, 3, 4].filter((level) => showSlots(bindings, level, held, pending))
    expect(shown("", null)).toEqual([])
    expect(shown("C-", null)).toEqual([1])
    expect(shown("M-", null)).toEqual([2])
    expect(shown("C-M-", null)).toEqual([3])
    expect(shown("", 4)).toEqual([4])
  })
})

const deckHost = (environmentId: string, label: string) => ({
  environmentId,
  label,
  primary: false,
  threadCount: 1,
})

describe("thread routes", () => {
  const thread: Thread = {
    id: "t1",
    environmentId: "far",
    host: "beta",
    title: "",
    indicator: "IDLE",
    pinned: false,
    settled: false,
    folderId: null,
  }
  const state = {
    hosts: [deckHost("env", "alpha"), deckHost("far", "beta")],
    columns: [{ threads: [] }, { threads: [thread] }],
  }

  test("name the host of the thread and are read back", () => {
    for (const environmentId of ["env", "far"]) {
      const path = threadPath(environmentId, "a/b")
      expect(path).toBe(`/${environmentId}/a%2Fb`)
      expect(threadOf(state, path)).toEqual({ environmentId, id: "a/b" })
    }
    expect(threadPath("", "a")).toBeNull()
    expect(threadPath(null, "a")).toBeNull()
  })

  test("without a host show a thread of the deck", () => {
    expect(threadOf(state, "/t1")).toMatchObject({ environmentId: "far", id: "t1" })
  })

  test.each([null, "/", "/pair", CONNECTIONS_PATH, "/other/a", "/env/a/b", "/env/%"])(
    "%s shows no thread",
    (path) => {
      expect(threadOf(state, path)).toBeNull()
    },
  )

  test.each([
    [
      ["dev-box-alpha", "dev-box-beta"],
      ["alpha", "beta"],
    ],
    [
      ["my-host", "my-host-2"],
      ["host", "host-2"],
    ],
    [
      ["alpha", "192.0.2.2"],
      ["alpha", "192.0.2.2"],
    ],
    [["a-b"], ["a-b"]],
    [[], []],
  ])("the hosts %o are called %o", (labels, expected) => {
    const aliases = hostAliases(labels.map((label) => deckHost(label, label)))
    expect([...aliases.values()]).toEqual(expected)
  })
})

describe("parseBridgeMessage", () => {
  const key = { code: "KeyX", key: "x", ctrl: true, alt: false, shift: false, meta: false }
  const stage = { awaiting: "SLOT", level: 3 }

  test.each([
    { type: "t3deck:ready" },
    { type: "t3deck:prefix-cancel" },
    { type: "t3deck:key", stage, key: { ...key, altGraph: false } },
    { type: "t3deck:modifiers", modifiers: "" },
    { type: "t3deck:modifiers", modifiers: "C-M-" },
    { type: "t3deck:location", pathname: "/a" },
    { type: "t3deck:session", authenticated: false },
    { type: "t3deck:hosts-sync", hosts: [] },
    {
      type: "t3deck:hosts-sync",
      hosts: [
        { environmentId: "a", label: "A", enabled: true, snapshotJson: "{}" },
        { environmentId: "b", label: "", enabled: false, snapshotJson: null },
      ],
    },
    { type: "t3deck:host-stream", environmentId: "a", itemsJson: ["{}"] },
    { type: "t3deck:settle-result", succeeded: [], failed: [] },
    {
      type: "t3deck:settle-result",
      succeeded: ["a"],
      failed: [{ threadId: "b", reason: "Host is not connected" }],
    },
  ])("accepts $type", (message) => {
    expect(parseBridgeMessage(message)).toEqual(message)
  })

  test.each([
    null,
    "x",
    {},
    { type: "other" },
    { type: "t3deck:location" },
    { type: "t3deck:key", key },
    { type: "t3deck:key", stage: { awaiting: "SLOT", level: 9 }, key },
    { type: "t3deck:key", stage, key: { code: 1, key: "x" } },
    { type: "t3deck:modifiers", modifiers: "M-C-" },
    { type: "t3deck:modifiers", modifiers: 1 },
    { type: "t3deck:hosts-sync" },
    { type: "t3deck:hosts-sync", hosts: [{ environmentId: "", label: "A", enabled: true }] },
    {
      type: "t3deck:hosts-sync",
      hosts: [{ environmentId: "a", label: "A", enabled: true, snapshotJson: null }, null],
    },
    { type: "t3deck:hosts-sync", hosts: [{ environmentId: "a", label: "A", enabled: true }] },
    { type: "t3deck:host-stream", environmentId: "a", itemsJson: [{}] },
    { type: "t3deck:host-stream", itemsJson: [] },
    { type: "t3deck:settle-result", succeeded: [] },
    { type: "t3deck:settle-result", succeeded: [1], failed: [] },
    { type: "t3deck:settle-result", succeeded: [], failed: [{ threadId: "b" }] },
  ])("rejects %o", (data) => {
    expect(parseBridgeMessage(data)).toBeNull()
  })

  test("drops unknown fields of a host", () => {
    const host = { environmentId: "a", label: "A", enabled: true, snapshotJson: null }
    const data = { type: "t3deck:hosts-sync", hosts: [{ ...host, token: "secret" }], token: "x" }
    expect(parseBridgeMessage(data)).toEqual({ type: "t3deck:hosts-sync", hosts: [host] })
  })
})
