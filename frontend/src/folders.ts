import type { Folder, Keybindings } from "./api.ts"

/** Root is one of the levels, so folders nest up to seven deep. */
export const MAX_LEVELS = 8
export const MIN_LEVELS = 1

/** A folder with the ids and names from Root down to it. */
export type Placed = { folder: Folder; ids: string[]; titles: string[] }

export function placed(folders: Folder[], ids: string[] = [], titles: string[] = []): Placed[] {
  return folders.flatMap((folder) => {
    const own = { folder, ids: [...ids, folder.id], titles: [...titles, folder.title] }
    return [own, ...placed(folder.folders ?? [], own.ids, own.titles)]
  })
}

const height = (folder: Folder): number => 1 + Math.max(0, ...(folder.folders ?? []).map(height))

/** What the user drags. `folderId` is where a thread is now. */
export type Dragged =
  | { kind: "thread"; id: string; folderId: string | null }
  | { kind: "folder"; id: string }

/** Whether a drop on a directory (null: Root) changes something that the deck accepts. */
export function canDrop(folders: Folder[], dragged: Dragged, directoryId: string | null): boolean {
  if (dragged.kind === "thread") return dragged.folderId !== directoryId
  const all = placed(folders)
  const moved = all.find(({ folder }) => folder.id === dragged.id)
  const above = directoryId === null ? [] : all.find(({ folder }) => folder.id === directoryId)?.ids
  if (!moved || !above) return false
  return (
    (moved.ids.at(-2) ?? null) !== directoryId &&
    !above.includes(dragged.id) &&
    above.length + height(moved.folder) < MAX_LEVELS
  )
}

/** How the keyboard reaches a column. */
export function hint(keybindings: Keybindings, level: number): string | null {
  const direct = keybindings.levels[level - 1]
  if (direct) return direct
  return keybindings.prefix ? `${keybindings.prefix} ${level}` : null
}

/** Asks before a deletion that settles threads. */
export function deletionQuestion(title: string, count: number): string {
  if (count === 0) return `Delete "${title}"?`
  return `Delete "${title}" and settle ${count} ${count === 1 ? "thread" : "threads"}?`
}

const MODIFIER_ORDER = ["C-", "M-", "S-", "s-"] as const

function canonicalModifiers(notation: string): string {
  const parts = new Set(notation.match(/[CMSs]-/g) ?? [])
  return MODIFIER_ORDER.filter((part) => parts.has(part)).join("")
}

/** Whether a column should display its `1..9` slot numbers right now. */
export function showSlots(
  keybindings: Keybindings,
  level: number,
  heldModifiers: string,
  pendingLevel: number | null,
): boolean {
  if (pendingLevel === level) return true
  if (!heldModifiers) return false
  const binding = keybindings.levels[level - 1] ?? ""
  return binding !== "" && canonicalModifiers(binding) === heldModifiers
}
