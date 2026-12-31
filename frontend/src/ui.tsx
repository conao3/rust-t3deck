import { Check, ChevronDown, X } from "lucide-react"
import type { ReactNode } from "react"
import {
  Button,
  Dialog,
  Heading,
  Input,
  Label,
  ListBox,
  ListBoxItem,
  Modal,
  ModalOverlay,
  Popover,
  Select,
  SelectValue,
  Switch,
  TextField,
  type ButtonProps,
} from "react-aria-components"

export const FOCUS =
  "outline-none data-[focus-visible]:outline-2 data-[focus-visible]:outline-offset-1 data-[focus-visible]:outline-tier"

export function IconButton({ label, ...props }: ButtonProps & { label: string }) {
  return (
    <Button
      {...props}
      aria-label={label}
      className={`flex size-6 shrink-0 items-center justify-center rounded text-muted data-[hovered]:bg-line data-[hovered]:text-text data-[disabled]:opacity-30 ${FOCUS}`}
    />
  )
}

const TONES = {
  plain: "border border-line data-[hovered]:bg-line",
  primary: "bg-tier font-medium text-ground data-[hovered]:brightness-110",
  danger: "bg-alert font-medium text-ground data-[hovered]:brightness-110",
}

export function ActionButton({
  tone = "plain",
  ...props
}: ButtonProps & { tone?: keyof typeof TONES }) {
  return (
    <Button
      {...props}
      className={`flex items-center gap-1.5 rounded px-2.5 py-1 data-[disabled]:opacity-50 ${TONES[tone]} ${FOCUS}`}
    />
  )
}

export function DialogFrame(props: {
  title: string
  isOpen: boolean
  onClose: () => void
  children: ReactNode
  footer: ReactNode
}) {
  return (
    <ModalOverlay
      isOpen={props.isOpen}
      onOpenChange={(open) => !open && props.onClose()}
      className="fixed inset-0 z-10 flex items-center justify-center bg-black/60 p-6"
    >
      <Modal className="flex max-h-full w-full max-w-4xl flex-col rounded-lg border border-line bg-panel shadow-2xl">
        <Dialog className="flex min-h-0 flex-1 flex-col outline-none">
          <div className="flex shrink-0 items-center border-b border-line px-4 py-2.5">
            <Heading slot="title" className="text-sm font-semibold">
              {props.title}
            </Heading>
            <span className="ml-auto">
              <IconButton label="Close" onPress={props.onClose}>
                <X aria-hidden className="size-4" />
              </IconButton>
            </span>
          </div>
          <div className="min-h-0 flex-1 overflow-y-auto p-4">{props.children}</div>
          <div className="flex shrink-0 items-center gap-2 border-t border-line px-4 py-2.5">
            {props.footer}
          </div>
        </Dialog>
      </Modal>
    </ModalOverlay>
  )
}

/** Asks before something that cannot be taken back. Escape and the first button keep everything. */
export function ConfirmDialog(props: {
  question: string
  children: ReactNode
  action: string
  onConfirm: () => void
  onCancel: () => void
}) {
  return (
    <ModalOverlay
      isOpen
      onOpenChange={(open) => !open && props.onCancel()}
      className="fixed inset-0 z-10 flex items-center justify-center bg-black/60 p-6"
    >
      <Modal className="w-full max-w-sm rounded-lg border border-line bg-panel shadow-2xl">
        <Dialog role="alertdialog" className="flex flex-col gap-3 p-4 outline-none">
          <Heading slot="title" className="text-sm font-semibold break-words">
            {props.question}
          </Heading>
          <p className="text-xs text-muted">{props.children}</p>
          <div className="flex justify-end gap-2">
            {/* The safe choice comes first for the keyboard. */}
            {/* oxlint-disable-next-line jsx-a11y/no-autofocus */}
            <ActionButton autoFocus onPress={props.onCancel}>
              Cancel
            </ActionButton>
            <ActionButton tone="danger" onPress={props.onConfirm}>
              {props.action}
            </ActionButton>
          </div>
        </Dialog>
      </Modal>
    </ModalOverlay>
  )
}

const FIELD = `w-full rounded border border-line bg-ground px-2 py-1 ${FOCUS}`

export function TextInput(props: {
  label: string
  value: string
  onChange: (value: string) => void
  mono?: boolean
  numeric?: boolean
}) {
  return (
    <TextField value={props.value} onChange={props.onChange} className="flex flex-col gap-1">
      <Label className="text-xs text-muted">{props.label}</Label>
      <Input
        spellCheck={false}
        inputMode={props.numeric ? "numeric" : "text"}
        className={`${FIELD} ${props.mono ? "font-mono" : ""}`}
      />
    </TextField>
  )
}

export function Choice<T extends string>(props: {
  label: string
  value: T | null
  options: readonly { id: T; label: string }[]
  onChange: (value: T) => void
  placeholder?: string
}) {
  return (
    <Select
      value={props.value}
      onChange={(key) => {
        const option = props.options.find(({ id }) => id === key)
        if (option) props.onChange(option.id)
      }}
      placeholder={props.placeholder ?? "Choose"}
      className="flex flex-col gap-1"
    >
      <Label className="text-xs text-muted">{props.label}</Label>
      <Button className={`${FIELD} flex items-center gap-2 text-left`}>
        <SelectValue className="min-w-0 flex-1 truncate data-[placeholder]:text-muted" />
        <ChevronDown aria-hidden className="size-3.5 shrink-0 text-muted" />
      </Button>
      <Popover className="min-w-(--trigger-width) overflow-y-auto rounded border border-line bg-panel p-1 shadow-xl">
        <ListBox items={props.options} className="outline-none">
          {(option) => (
            <ListBoxItem
              id={option.id}
              textValue={option.label}
              className="flex cursor-default items-center gap-2 rounded px-2 py-1 outline-none data-[focused]:bg-line"
            >
              {({ isSelected }) => (
                <>
                  <span className="flex-1">{option.label}</span>
                  {isSelected && <Check aria-hidden className="size-3.5 text-tier" />}
                </>
              )}
            </ListBoxItem>
          )}
        </ListBox>
      </Popover>
    </Select>
  )
}

export function Toggle(props: {
  label: string
  isSelected: boolean
  onChange: (value: boolean) => void
}) {
  return (
    <Switch
      isSelected={props.isSelected}
      onChange={props.onChange}
      className="group flex items-center gap-2"
    >
      <span
        className={`flex h-4 w-7 shrink-0 items-center rounded-full border border-line bg-ground p-0.5 group-data-[selected]:bg-tier group-data-[focus-visible]:outline-2 group-data-[focus-visible]:outline-offset-1 group-data-[focus-visible]:outline-tier`}
      >
        <span className="size-2.5 rounded-full bg-muted transition-transform group-data-[selected]:translate-x-3 group-data-[selected]:bg-ground motion-reduce:transition-none" />
      </span>
      {props.label}
    </Switch>
  )
}

export function Problems({ texts }: { texts: string[] }) {
  if (texts.length === 0) return null
  return (
    <ul role="alert" className="flex min-w-0 flex-col gap-0.5 text-alert">
      {texts.map((text) => (
        <li key={text}>{text}</li>
      ))}
    </ul>
  )
}
