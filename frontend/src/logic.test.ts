import { describe, expect, test } from "vite-plus/test"
import type { Thread } from "./deck.ts"
import { buildGroups, threadPath } from "./groups.ts"
import { parseBridgeMessage } from "./protocol.ts"
import { matchShortcut, shortcutLabel, type KeyInput } from "./shortcuts.ts"

const key = (code: string, modifiers: Partial<KeyInput> = {}): KeyInput => ({
  code,
  ctrlKey: false,
  altKey: false,
  shiftKey: false,
  metaKey: false,
  ...modifiers,
})

const thread = (id: string, projectId: string): Thread => ({
  id,
  projectId,
  title: id,
  indicator: "idle",
  pinned: false,
})

describe("matchShortcut", () => {
  test.each([
    [key("Digit1", { altKey: true }), "M-1"],
    [key("Digit9", { ctrlKey: true }), "C-9"],
    [key("Digit3", { ctrlKey: true, altKey: true }), "C-M-3"],
  ])("reads %o as %s", (input, label) => {
    const shortcut = matchShortcut(input)
    expect(shortcut && shortcutLabel(shortcut)).toBe(label)
  })

  test.each([
    key("Digit1"),
    key("Digit0", { ctrlKey: true }),
    key("Numpad1", { ctrlKey: true }),
    key("KeyB", { ctrlKey: true }),
    key("Digit1", { ctrlKey: true, shiftKey: true }),
    key("Digit1", { altKey: true, metaKey: true }),
  ])("ignores %o", (input) => {
    expect(matchShortcut(input)).toBeNull()
  })
})

describe("buildGroups", () => {
  test("puts every thread in the first group and splits the rest by project", () => {
    const threads = [thread("a", "p"), thread("b", "q"), thread("c", "p")]
    const groups = buildGroups(
      [
        { id: "p", title: "P" },
        { id: "q", title: "Q" },
      ],
      threads,
    )
    expect(groups.map((group) => [group.title, group.threads.map(({ id }) => id)])).toEqual([
      ["All", ["a", "b", "c"]],
      ["P", ["a", "c"]],
      ["Q", ["b"]],
    ])
  })
})

describe("threadPath", () => {
  test("encodes both ids and needs an environment", () => {
    const server = { url: "", version: null, environmentId: "env", label: null }
    expect(threadPath(server, thread("a/b", "p"))).toBe("/env/a%2Fb")
    expect(threadPath({ ...server, environmentId: null }, thread("a", "p"))).toBeNull()
    expect(threadPath(null, thread("a", "p"))).toBeNull()
  })
})

describe("parseBridgeMessage", () => {
  test("accepts the messages of the bridge", () => {
    const shortcut = { type: "t3deck:shortcut", ...key("Digit1", { ctrlKey: true }) }
    expect(parseBridgeMessage(shortcut)).toEqual(shortcut)
    expect(parseBridgeMessage({ type: "t3deck:location", pathname: "/a" })).toEqual({
      type: "t3deck:location",
      pathname: "/a",
    })
  })

  test.each([null, "x", {}, { type: "other" }, { type: "t3deck:location" }])(
    "rejects %o",
    (data) => {
      expect(parseBridgeMessage(data)).toBeNull()
    },
  )
})
