import type { Dimension, Group, Keybindings, RuleKind } from "./api.ts"

export const MAX_TIERS = 8

/** A group with the names of the groups above it. */
export type Placed = { group: Group; depth: number; titles: string[] }

export function placed(groups: Group[], above: string[] = []): Placed[] {
  return groups.flatMap((group) => {
    const titles = [...above, group.title]
    return [{ group, depth: titles.length, titles }, ...placed(group.groups ?? [], titles)]
  })
}

/** Rebuilds every list of siblings from the last tier up. */
function rebuild(groups: Group[], change: (siblings: Group[]) => Group[]): Group[] {
  return change(groups.map((group) => ({ ...group, groups: rebuild(group.groups ?? [], change) })))
}

export function updateGroup(groups: Group[], id: string, change: Partial<Group>): Group[] {
  return rebuild(groups, (siblings) =>
    siblings.map((group) => (group.id === id ? { ...group, ...change } : group)),
  )
}

export function removeGroup(groups: Group[], id: string): Group[] {
  return rebuild(groups, (siblings) => siblings.filter((group) => group.id !== id))
}

/** Adds a group at the end of `parent`, or at the top without one. */
export function addGroup(groups: Group[], parent: string | null, added: Group): Group[] {
  if (parent === null) return [...groups, added]
  return rebuild(groups, (siblings) =>
    siblings.map((group) =>
      group.id === parent ? { ...group, groups: [...(group.groups ?? []), added] } : group,
    ),
  )
}

/** Swaps a group with the sibling before or after it. */
export function shiftGroup(groups: Group[], id: string, by: -1 | 1): Group[] {
  return rebuild(groups, (siblings) => {
    const from = siblings.findIndex((group) => group.id === id)
    const moved = siblings[from]
    const other = siblings[from + by]
    if (!moved || !other) return siblings
    return siblings.with(from, other).with(from + by, moved)
  })
}

export function newGroup(): Group {
  const bytes = crypto.getRandomValues(new Uint8Array(6))
  return {
    id: Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join(""),
    title: "New group",
    kind: "MANUAL",
    rule: null,
    threads: [],
    splits: [],
    groups: [],
  }
}

export const RULES: { kind: RuleKind; label: string; value: string | null }[] = [
  { kind: "ALL", label: "All threads", value: null },
  { kind: "UNASSIGNED", label: "Unassigned: in no manual group", value: null },
  { kind: "TAG", label: "Title has the #tag", value: "Tag, such as job" },
  { kind: "TITLE", label: "Title contains", value: "Text" },
  { kind: "PROJECT", label: "Project is", value: "Project title or id" },
  { kind: "HOST", label: "Host is", value: "Label of the T3 Code server" },
  { kind: "STATUS", label: "Status is", value: "Status" },
  { kind: "PINNED", label: "Pinned", value: null },
  { kind: "SETTLED", label: "Settled", value: null },
]

export const DIMENSIONS: Record<Dimension, string> = {
  PROJECT: "Project",
  HOST: "Host",
  STATUS: "Status",
}

/** How the keyboard reaches a column. Tier 0 is the thread column. */
export function hint(keybindings: Keybindings, tier: number): string | null {
  const direct = tier === 0 ? keybindings.leaf : keybindings.tiers[tier - 1]
  if (direct) return direct
  return keybindings.prefix ? `${keybindings.prefix} ${tier}` : null
}

const MODIFIER_ORDER = ["C-", "M-", "S-", "s-"] as const

function canonicalModifiers(notation: string): string {
  const parts = new Set(notation.match(/[CMSs]-/g) ?? [])
  return MODIFIER_ORDER.filter((part) => parts.has(part)).join("")
}

/** Whether a column should display its `1..9` slot numbers right now. Tier 0 is the thread column. */
export function showSlots(
  keybindings: Keybindings,
  tier: number,
  heldModifiers: string,
  pendingTier: number | null,
): boolean {
  if (pendingTier === tier) return true
  if (!heldModifiers) return false
  const binding = tier === 0 ? keybindings.leaf : (keybindings.tiers[tier - 1] ?? "")
  return binding !== "" && canonicalModifiers(binding) === heldModifiers
}
