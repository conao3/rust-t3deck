/** `level` is 0 until a prefix sequence names one. */
export type KeyStage = { awaiting: "IDLE" | "LEVEL" | "SLOT"; level: number }

/** The `KeyInput` of the GraphQL API. */
export type KeyInput = {
  code: string
  key: string
  ctrl: boolean
  alt: boolean
  shift: boolean
  meta: boolean
  altGraph: boolean
}

export type InterceptorConfig = {
  /** Modifiers that take a digit from 1 to 9 */
  shortcuts: readonly string[]
  prefix: string | null
  columnNav: readonly string[]
  /** Takes every key, for the key tester */
  captureMode: boolean
}

type KeyEventLike = Pick<
  KeyboardEvent,
  | "code"
  | "key"
  | "ctrlKey"
  | "altKey"
  | "shiftKey"
  | "metaKey"
  | "repeat"
  | "isComposing"
  | "getModifierState"
>

type ModifierEventLike = Pick<
  KeyboardEvent,
  "type" | "key" | "ctrlKey" | "altKey" | "shiftKey" | "metaKey" | "getModifierState"
>

export type Interceptor = {
  configure(config: InterceptorConfig): void
  reset(): boolean
  trackKey(event: ModifierEventLike): string
  clearModifiers(): string
  handle(event: KeyEventLike): { stage: KeyStage; key: KeyInput } | { key?: undefined } | null
}

export function createInterceptor(): Interceptor
