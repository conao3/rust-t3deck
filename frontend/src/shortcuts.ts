export type KeyInput = {
  code: string
  ctrlKey: boolean
  altKey: boolean
  shiftKey: boolean
  metaKey: boolean
}

export type Modifier = "M-" | "C-" | "C-M-"

export type Shortcut = { modifier: Modifier; slot: number }

/** Reads the physical digit key, because Alt and Option change the typed character. */
export function matchShortcut(input: KeyInput): Shortcut | null {
  const digit = /^Digit([1-9])$/.exec(input.code)?.[1]
  if (!digit || input.shiftKey || input.metaKey) return null
  const slot = Number(digit)
  if (input.ctrlKey) return { modifier: input.altKey ? "C-M-" : "C-", slot }
  return input.altKey ? { modifier: "M-", slot } : null
}

export function shortcutLabel({ modifier, slot }: Shortcut): string {
  return `${modifier}${slot}`
}
