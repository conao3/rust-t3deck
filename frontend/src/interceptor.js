const IDLE = { awaiting: "IDLE", level: 0 }
const LAST_LEVEL = 8
const SHIFTED = "!@#$%^&*("
const MODIFIERS =
  /^(Shift|Control|Alt|Meta|AltGraph|CapsLock|NumLock|Super|Hyper|OS|Fn|FnLock|ScrollLock|Symbol|SymbolLock)$/
// Some browsers on macOS report Option as AltGraph.
const isMac = (globalThis.navigator?.platform ?? "").startsWith("Mac")

// The physical key comes first. A virtual keyboard can leave `code` empty.
const digitOf = ({ code, key, shiftKey }) => {
  const physical = /^Digit([0-9])$/.exec(code)
  if (physical) return Number(physical[1])
  if (/^[0-9]$/.test(key)) return Number(key)
  const shifted = shiftKey && key.length === 1 ? SHIFTED.indexOf(key) : -1
  return shifted < 0 ? null : shifted + 1
}

const characterOf = ({ code, key }) => {
  if (/^[!-0:-~]$/.test(key)) return key.toLowerCase()
  const letter = /^Key([A-Z])$/.exec(code)
  return letter ? letter[1].toLowerCase() : null
}

const modifiersOf = ({ ctrlKey, altKey, shiftKey, metaKey }) =>
  (ctrlKey ? "C-" : "") + (altKey ? "M-" : "") + (shiftKey ? "S-" : "") + (metaKey ? "s-" : "")

const heldNotation = ({ ctrl, alt, shift, meta }) =>
  (ctrl ? "C-" : "") + (alt ? "M-" : "") + (shift ? "S-" : "") + (meta ? "s-" : "")

const modifierField = (key) => {
  switch (key) {
    case "Control":
      return "ctrl"
    case "Alt":
    case "Option":
      return "alt"
    case "Shift":
      return "shift"
    case "Meta":
    case "OS":
    case "Command":
    case "Super":
      return "meta"
    default:
      return null
  }
}

/**
 * Decides which keys leave the page. The bridge inside T3 Code and the deck page run this same code.
 * What a taken key does is decided by the Lean core in `src/keys.rs`, and `key-vectors.json` checks
 * that both agree.
 */
export function createInterceptor() {
  let config = { shortcuts: [], prefix: null, columnNav: [], captureMode: false }
  let stage = IDLE
  let held = { ctrl: false, alt: false, shift: false, meta: false }

  /** The stage after a key that the deck takes, or null for a key of the page. */
  const next = (event, altGraph) => {
    const digit = digitOf(event)
    if (stage.awaiting === "LEVEL") {
      return digit && digit <= LAST_LEVEL ? { awaiting: "SLOT", level: digit } : IDLE
    }
    if (stage.awaiting === "SLOT") return IDLE
    if (altGraph) return null
    const modifiers = modifiersOf(event)
    if (digit) return config.shortcuts.includes(modifiers) ? IDLE : null
    const character = characterOf(event)
    if (character === null) return null
    const chord = modifiers + character
    if (chord === config.prefix) return { awaiting: "LEVEL", level: 0 }
    return config.columnNav.includes(chord) ? IDLE : null
  }

  return {
    configure(values) {
      const before = JSON.stringify(config)
      config = {
        shortcuts: values.shortcuts ?? [],
        prefix: values.prefix ?? null,
        columnNav: values.columnNav ?? [],
        captureMode: values.captureMode === true,
      }
      // The same settings can arrive again in the middle of a prefix sequence.
      if (JSON.stringify(config) !== before) stage = IDLE
    },

    /** Drops a started prefix sequence and returns whether there was one. */
    reset() {
      const pending = stage !== IDLE
      stage = IDLE
      return pending
    },

    /** Updates held shortcut modifiers from a keydown or keyup event. */
    trackKey(event) {
      const altGraph = !isMac && (event.key === "AltGraph" || event.getModifierState("AltGraph"))
      if (altGraph) {
        held = { ctrl: false, alt: false, shift: false, meta: false }
        return ""
      }
      const field = modifierField(event.key)
      const down = event.type === "keydown"
      held = {
        ctrl: field === "ctrl" ? down : held.ctrl && event.ctrlKey,
        alt: field === "alt" ? down : held.alt && event.altKey,
        shift: field === "shift" ? down : held.shift && event.shiftKey,
        meta: field === "meta" ? down : held.meta && event.metaKey,
      }
      return heldNotation(held)
    },

    /** Clears held shortcut modifiers, e.g. on blur or paste. */
    clearModifiers() {
      held = { ctrl: false, alt: false, shift: false, meta: false }
      return ""
    },

    /**
     * Returns null for a key that the page keeps. Otherwise the caller stops the event, and sends
     * `key` with the `stage` before it when there is one.
     */
    handle(event) {
      if (event.isComposing) return null
      const altGraph = !isMac && event.getModifierState("AltGraph")
      const key = {
        code: event.code,
        key: event.key,
        ctrl: event.ctrlKey,
        alt: event.altKey,
        shift: event.shiftKey,
        meta: event.metaKey,
        altGraph,
      }
      if (config.captureMode) return event.repeat ? {} : { stage: IDLE, key }
      if (MODIFIERS.test(event.key)) return null
      // A held key repeats a movement, but it neither continues nor cancels a prefix sequence.
      if (event.repeat && stage !== IDLE) return {}
      const before = stage
      const after = next(event, altGraph)
      if (after === null) return null
      if (event.repeat && digitOf(event)) return {}
      stage = after
      return { stage: before, key }
    },
  }
}
