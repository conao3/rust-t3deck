import {
  ChevronsLeft,
  ChevronsRight,
  Folder as FolderIcon,
  FolderOpen,
  FolderPlus,
  MoreHorizontal,
  Pin,
} from "lucide-react"
import {
  useEffect,
  useEffectEvent,
  useRef,
  useState,
  type DragEvent,
  type MouseEvent,
  type ReactNode,
} from "react"
import { Button, Menu, MenuItem, MenuTrigger, Popover } from "react-aria-components"
import {
  api,
  type Column,
  type DeckState,
  type FolderItem,
  type Indicator,
  type Thread,
} from "./api.ts"
import { hostAliases } from "./deck.ts"
import { canDrop, deletionQuestion, hint, placed, showSlots, type Dragged } from "./folders.ts"
import { ConfirmDialog, IconButton } from "./ui.tsx"

const INDICATORS: Record<Indicator, { label: string; className: string }> = {
  INPUT: { label: "Needs input", className: "bg-tier" },
  WORKING: { label: "Working", className: "bg-leaf" },
  FAILED: { label: "Failed", className: "bg-alert" },
  DONE: { label: "Done", className: "bg-text" },
  IDLE: { label: "Idle", className: "border border-muted/60" },
}

const ROW =
  "flex min-w-0 flex-1 items-center gap-2 py-1.5 pl-2 text-left outline-none focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-tier"

const DROP = "bg-tier/15 ring-1 ring-tier ring-inset"

/** Names the dragged item for the browser. WebKitGTK starts no drag without data. */
const DRAG_TYPE = "application/x-t3deck-item"

type OpenThread = Pick<Thread, "id" | "environmentId">

/** A place where the dragged item can go. */
type Place = { kind: "folder"; id: string } | { kind: "column"; level: number }

type DragHandlers = Pick<
  React.HTMLAttributes<HTMLElement>,
  "onDragStart" | "onDragEnd" | "onDragOver" | "onDrop"
>

/** The leading box of a row. The slot number takes the place of the icon without moving the row. */
function Lead(props: { slot: number; isShown: boolean; tone: string; children: ReactNode }) {
  return (
    <span className="flex size-4 shrink-0 items-center justify-center">
      {props.isShown && props.slot <= 9 ? (
        <span data-slot-number className={`font-mono text-[11px] font-semibold ${props.tone}`}>
          {props.slot}
        </span>
      ) : (
        props.children
      )}
    </span>
  )
}

/** Enter confirms a name. Escape and leaving the field cancel. */
function NameInput(props: {
  label: string
  initial: string
  onSubmit: (name: string) => void
  onCancel: () => void
}) {
  const [name, setName] = useState(props.initial)
  const input = useRef<HTMLInputElement>(null)
  useEffect(() => {
    input.current?.focus()
    input.current?.select()
  }, [])
  return (
    <input
      ref={input}
      aria-label={props.label}
      placeholder={props.label}
      value={name}
      spellCheck={false}
      onChange={(event) => setName(event.target.value)}
      onBlur={props.onCancel}
      onKeyDown={(event) => {
        // Enter and Escape also belong to input methods. WebKit reports their last key as 229.
        if (event.nativeEvent.isComposing || event.keyCode === 229) return
        if (event.key === "Escape") props.onCancel()
        if (event.key !== "Enter") return
        const title = name.trim()
        if (title && title !== props.initial) props.onSubmit(title)
        else props.onCancel()
      }}
      className="min-w-0 flex-1 rounded border border-tier bg-ground px-1 outline-none"
    />
  )
}

type Entry = { id: string; label: string; isDanger?: boolean }

/** The menu at the end of a row. */
function RowMenu(props: {
  label: string
  title: string
  entries: Entry[]
  disabled?: string[]
  selected?: string | null
  isOpen: boolean
  onOpenChange: (isOpen: boolean) => void
  onAction: (id: string) => void
}) {
  return (
    <MenuTrigger isOpen={props.isOpen} onOpenChange={props.onOpenChange}>
      <Button
        aria-label={props.label}
        className="mr-1 flex size-5 shrink-0 items-center justify-center rounded text-muted opacity-0 outline-none group-hover:opacity-100 data-[focus-visible]:opacity-100 data-[focus-visible]:outline-2 data-[focus-visible]:outline-tier data-[hovered]:bg-ground data-[hovered]:text-text aria-expanded:opacity-100"
      >
        <MoreHorizontal aria-hidden className="size-3.5" />
      </Button>
      <Popover
        placement="right top"
        className="max-w-80 overflow-y-auto rounded border border-line bg-panel p-1 shadow-xl"
      >
        <p className="truncate px-2 py-1 text-xs text-muted">{props.title}</p>
        <Menu
          aria-label={props.title}
          items={props.entries}
          disabledKeys={props.disabled ?? []}
          selectionMode={props.selected === undefined ? "none" : "single"}
          selectedKeys={props.selected ? [props.selected] : []}
          onAction={(key) => props.onAction(String(key))}
          className="outline-none"
        >
          {(entry) => (
            <MenuItem
              id={entry.id}
              textValue={entry.label}
              className={`cursor-default truncate rounded px-2 py-1 outline-none data-[disabled]:opacity-40 data-[focused]:bg-line data-[selected]:text-tier ${
                entry.isDanger ? "text-alert" : ""
              }`}
            >
              {entry.label}
            </MenuItem>
          )}
        </Menu>
      </Popover>
    </MenuTrigger>
  )
}

/** Opens the menu of a row with the right button too. */
function useRowMenu() {
  const [isOpen, setIsOpen] = useState(false)
  const onContextMenu = (event: MouseEvent) => {
    event.preventDefault()
    setIsOpen(true)
  }
  return { menu: { isOpen, onOpenChange: setIsOpen }, onContextMenu }
}

function FolderRow(props: {
  folder: FolderItem
  slot: number
  showSlot: boolean
  isSelected: boolean
  isRail: boolean
  isRenaming: boolean
  isTarget: boolean
  isNested: boolean
  isLast: boolean
  /** Why the folder does not open, in the column on the right */
  note: string | null
  drag: DragHandlers
  onSelect: () => void
  onRename: (isRenaming: boolean) => void
  onDelete: () => void
  apply: (change: Promise<DeckState>) => void
}) {
  const { folder, apply } = props
  const { menu, onContextMenu } = useRowMenu()
  const Icon = props.isSelected ? FolderOpen : FolderIcon
  const lead = (
    <Lead slot={props.slot} isShown={props.showSlot} tone="text-tier">
      {props.isRail ? (
        <span
          className={`font-mono text-[11px] ${props.isSelected ? "font-bold text-tier" : "text-muted"}`}
        >
          {folder.title.slice(0, 1)}
        </span>
      ) : (
        <Icon aria-hidden className="size-3.5 text-muted" />
      )}
    </Lead>
  )
  const actions: Record<string, () => void> = {
    rename: () => props.onRename(true),
    up: () => apply(api.reorderFolder(folder.id, -1)),
    down: () => apply(api.reorderFolder(folder.id, 1)),
    root: () => apply(api.moveFolder(folder.id, null)),
    delete: props.onDelete,
  }
  return (
    <div
      {...props.drag}
      data-folder={folder.id}
      draggable={!props.isRenaming}
      onContextMenu={props.isRail || props.isRenaming ? undefined : onContextMenu}
      className={`group flex items-center hover:bg-line/60 ${props.isSelected ? "bg-line" : ""} ${
        props.isTarget ? DROP : ""
      }`}
    >
      {props.isRenaming ? (
        <span className={`${ROW} pr-2`}>
          {lead}
          <NameInput
            label={`New name of ${folder.title}`}
            initial={folder.title}
            onSubmit={(title) => {
              props.onRename(false)
              apply(api.renameFolder(folder.id, title))
            }}
            onCancel={() => props.onRename(false)}
          />
        </span>
      ) : (
        <>
          <button
            type="button"
            aria-current={props.isSelected}
            aria-label={props.isRail ? folder.title : undefined}
            title={[`${folder.title} (${folder.itemCount})`, props.note].filter(Boolean).join("\n")}
            onClick={props.onSelect}
            onDoubleClick={props.isRail ? undefined : () => props.onRename(true)}
            className={ROW}
          >
            {lead}
            {!props.isRail && (
              <>
                <span className="min-w-0 flex-1 truncate">{folder.title}</span>
                <span className="text-[11px] text-muted tabular-nums">{folder.itemCount}</span>
              </>
            )}
          </button>
          {!props.isRail && (
            <RowMenu
              {...menu}
              label={`Actions for ${folder.title}`}
              title={folder.title}
              entries={[
                { id: "rename", label: "Rename" },
                { id: "up", label: "Move up" },
                { id: "down", label: "Move down" },
                ...(props.isNested ? [{ id: "root", label: "Move to Root" }] : []),
                { id: "delete", label: "Delete", isDanger: true },
              ]}
              disabled={[...(props.slot === 1 ? ["up"] : []), ...(props.isLast ? ["down"] : [])]}
              onAction={(id) => actions[id]?.()}
            />
          )}
        </>
      )}
    </div>
  )
}

const ROOT = "root"

function ThreadRow(props: {
  thread: Thread
  slot: number
  showSlot: boolean
  /** The short name of the host, when there are several */
  alias: string | null
  isOpen: boolean
  isRail: boolean
  /** Every folder with its path */
  targets: Entry[]
  drag: DragHandlers
  onOpen: () => void
  onMove: (folderId: string | null) => void
}) {
  const { thread, isRail } = props
  const { menu, onContextMenu } = useRowMenu()
  const entries = [
    ...(thread.folderId ? [{ id: ROOT, label: "Move to Root" }] : []),
    ...props.targets,
  ]
  return (
    <div
      {...props.drag}
      data-thread={thread.id}
      draggable
      onContextMenu={isRail ? undefined : onContextMenu}
      className={`group flex items-center hover:bg-line/60 ${props.isOpen ? "bg-line" : ""} ${
        thread.settled ? "opacity-60" : ""
      }`}
    >
      <button
        type="button"
        title={thread.title}
        aria-label={isRail ? thread.title : undefined}
        aria-current={props.isOpen}
        onClick={props.onOpen}
        className={ROW}
      >
        <Lead slot={props.slot} isShown={props.showSlot} tone="text-leaf">
          <span
            role="img"
            aria-label={INDICATORS[thread.indicator].label}
            className={`size-2 rounded-full ${INDICATORS[thread.indicator].className}`}
          />
        </Lead>
        {!isRail && (
          <>
            <span className="min-w-0 flex-1 truncate">{thread.title}</span>
            {props.alias !== null && (
              <span
                title={thread.host}
                className="max-w-16 shrink-0 truncate rounded bg-line px-1 text-[10px] text-muted"
              >
                {props.alias}
              </span>
            )}
            {thread.pinned && <Pin aria-label="Pinned" className="size-3 shrink-0 text-muted" />}
          </>
        )}
      </button>
      {!isRail && (
        <RowMenu
          {...menu}
          label={`Move ${thread.title}`}
          title={entries.length > 0 ? "Move to" : "Create a folder with the button above first."}
          entries={entries}
          selected={thread.folderId}
          onAction={(id) => props.onMove(id === ROOT ? null : id)}
        />
      )}
    </div>
  )
}

function ColumnHeader(props: {
  column: Column
  hint: string | null
  isActive: boolean
  isRail: boolean
  onCreate: () => void
  onToggle: () => void
}) {
  const { column, isRail } = props
  const name = `Level ${column.level}: ${column.isOpen ? column.title : "no folder selected"}`
  const border = props.isActive ? "border-tier text-text" : "border-line text-muted"
  // The column on the right is always wide, because the threads that it shows need their titles.
  const toggle = column.level > 1 && (
    <IconButton
      label={isRail ? `Expand level ${column.level}` : `Shrink level ${column.level}`}
      aria-expanded={!isRail}
      onPress={props.onToggle}
    >
      {isRail ? (
        <ChevronsRight aria-hidden className="size-3.5" />
      ) : (
        <ChevronsLeft aria-hidden className="size-3.5" />
      )}
    </IconButton>
  )
  if (isRail) {
    return (
      <div
        title={props.hint ? `${name} (${props.hint})` : name}
        className={`flex h-7 shrink-0 items-center justify-center border-b ${border}`}
      >
        {toggle}
      </div>
    )
  }
  return (
    <div className={`flex h-7 shrink-0 items-center gap-1.5 border-b px-2 text-xs ${border}`}>
      <span className="min-w-0 flex-1 truncate font-medium" title={name}>
        {column.title}
      </span>
      {props.hint && (
        <kbd className="shrink-0 rounded border border-line px-1 font-mono text-[10px] text-muted">
          {props.hint}
        </kbd>
      )}
      <span className="flex shrink-0 items-center">
        {column.isOpen && column.level > 1 && (
          <IconButton label={`New folder in ${column.title}`} onPress={props.onCreate}>
            <FolderPlus aria-hidden className="size-3.5" />
          </IconButton>
        )}
        {toggle}
      </span>
    </div>
  )
}

function emptyText(column: Column): string | null {
  if (!column.isOpen) return "Select a folder"
  if (column.folders.length + column.threads.length > 0) return null
  return column.directoryId === null ? "No open threads" : "Empty folder. Drag threads here."
}

/** The sidebar: one column for every level, with Root on the left and level 1 on the right. */
export function Columns(props: {
  state: DeckState
  openThread: OpenThread | null
  heldModifiers: string
  pendingLevel: number | null
  /** Shows the state that a change leads to, or its error. */
  apply: (change: Promise<DeckState>) => void
  onOpen: (level: number, thread: Thread) => void
  onToggleLevel: (level: number) => void
  onDeleteFolder: (id: string) => void
  /** Tells whether a dialog is open, which takes the keys. */
  onAsking: (isAsking: boolean) => void
  onDragging: (isDragging: boolean) => void
}) {
  const { state, apply, onDragging } = props
  const { keybindings, preferences, folders } = state.config
  const [creating, setCreating] = useState<Pick<Column, "level" | "directoryId"> | null>(null)
  const [renaming, setRenaming] = useState<string | null>(null)
  const [deleting, setDeleting] = useState<string | null>(null)
  // Browsers hide the data of a drag until the drop, so that the place is checked with this.
  const dragged = useRef<Dragged | null>(null)
  const [place, setPlace] = useState<Place | null>(null)

  const endDrag = useEffectEvent(() => {
    if (!dragged.current) return
    dragged.current = null
    setPlace(null)
    onDragging(false)
  })
  useEffect(() => {
    // The rows and columns stop the events that they take, so these are outside of every place.
    const leave = () => setPlace(null)
    const end = () => endDrag()
    document.addEventListener("dragover", leave)
    document.addEventListener("dragend", end)
    // A row can go while it is dragged, and then no `dragend` follows, but the next press does. A move
    // of the pointer does not end a drag, because WebKitGTK reports one after `dragstart`.
    document.addEventListener("pointerdown", end)
    return () => {
      document.removeEventListener("dragover", leave)
      document.removeEventListener("dragend", end)
      document.removeEventListener("pointerdown", end)
    }
  }, [])

  const dragSource = (item: Dragged): DragHandlers => ({
    onDragStart: (event) => {
      const text = JSON.stringify({ kind: item.kind, id: item.id })
      event.dataTransfer.setData(DRAG_TYPE, text)
      event.dataTransfer.setData("text/plain", text)
      event.dataTransfer.effectAllowed = "move"
      dragged.current = item
      onDragging(true)
    },
  })
  const dropPlace = (next: Place, directoryId: string | null): DragHandlers => ({
    onDragOver: (event: DragEvent) => {
      if (!dragged.current) return
      event.stopPropagation()
      const isAllowed = canDrop(folders, dragged.current, directoryId)
      if (isAllowed) {
        event.preventDefault()
        event.dataTransfer.dropEffect = "move"
      }
      setPlace(isAllowed ? next : null)
    },
    onDrop: (event: DragEvent) => {
      const item = dragged.current
      if (!item) return
      event.preventDefault()
      event.stopPropagation()
      endDrag()
      if (!canDrop(folders, item, directoryId)) return
      apply(
        item.kind === "thread"
          ? api.moveThread(item.id, directoryId)
          : api.moveFolder(item.id, directoryId),
      )
    },
  })

  // The question follows the live count, and goes with its folder.
  const asked = state.columns
    .flatMap((column) => column.folders)
    .find((folder) => folder.id === deleting)
  const isAsking = asked !== undefined
  const reportAsking = useEffectEvent((next: boolean) => props.onAsking(next))
  useEffect(() => {
    if (!isAsking) return undefined
    reportAsking(true)
    return () => reportAsking(false)
  }, [isAsking])

  const targets = placed(folders).map(({ folder, titles }) => ({
    id: folder.id,
    label: titles.join(" / "),
  }))
  const aliases = state.hosts.length > 1 ? hostAliases(state.hosts) : null
  return (
    <div className="flex max-w-[75%] shrink-0 overflow-x-auto">
      {state.columns.map((column) => {
        const { level, directoryId } = column
        const isRail =
          level > 1 &&
          (preferences.compactRails && level > 2) !== preferences.toggledLevels.includes(level)
        const isShowingSlots = showSlots(
          keybindings,
          level,
          props.heldModifiers,
          props.pendingLevel,
        )
        const isCreating =
          !isRail && creating?.level === level && creating.directoryId === directoryId
        const isTarget = place?.kind === "column" && place.level === level
        const empty = isCreating || isRail ? null : emptyText(column)
        const width = isRail ? "w-8" : level === 1 ? "w-64" : "w-60"
        return (
          <nav
            key={level}
            aria-label={`Level ${level}: ${column.title}`}
            data-level={level}
            {...(column.isOpen ? dropPlace({ kind: "column", level }, directoryId) : {})}
            className={`flex shrink-0 flex-col border-r border-line ${width} ${isTarget ? DROP : ""}`}
          >
            <ColumnHeader
              column={column}
              hint={hint(keybindings, level)}
              isActive={state.focus === level}
              isRail={isRail}
              onCreate={() => setCreating({ level, directoryId })}
              onToggle={() => props.onToggleLevel(level)}
            />
            <div className="min-h-0 flex-1 overflow-y-auto">
              {column.folders.map((folder, index) => (
                <FolderRow
                  key={folder.id}
                  folder={folder}
                  slot={index + 1}
                  showSlot={isShowingSlots}
                  isSelected={folder.id === column.selectedFolderId}
                  isRail={isRail}
                  isRenaming={!isRail && renaming === folder.id}
                  isTarget={place?.kind === "folder" && place.id === folder.id}
                  isNested={directoryId !== null}
                  isLast={index === column.folders.length - 1}
                  note={level === 1 ? "Drag this folder to a column on the left to open it" : null}
                  drag={{
                    ...dragSource({ kind: "folder", id: folder.id }),
                    ...dropPlace({ kind: "folder", id: folder.id }, folder.id),
                  }}
                  onSelect={() => apply(api.selectFolder(level, folder.id))}
                  onRename={(isRenaming) => setRenaming(isRenaming ? folder.id : null)}
                  onDelete={() => {
                    if (folder.subtreeUnsettledCount > 0) setDeleting(folder.id)
                    else props.onDeleteFolder(folder.id)
                  }}
                  apply={apply}
                />
              ))}
              {isCreating && (
                <div className={`${ROW} pr-2`}>
                  <span className="flex size-4 shrink-0 items-center justify-center">
                    <FolderPlus aria-hidden className="size-3.5 text-tier" />
                  </span>
                  <NameInput
                    label="Name of the new folder"
                    initial=""
                    onSubmit={(title) => {
                      setCreating(null)
                      apply(api.createFolder(directoryId, title))
                    }}
                    onCancel={() => setCreating(null)}
                  />
                </div>
              )}
              {column.folders.length > 0 && column.threads.length > 0 && (
                <hr className="my-1 border-line" />
              )}
              {column.threads.map((thread, index) => (
                <ThreadRow
                  key={thread.id}
                  thread={thread}
                  slot={column.folders.length + index + 1}
                  showSlot={isShowingSlots}
                  alias={aliases && (aliases.get(thread.environmentId) ?? thread.host)}
                  isOpen={
                    thread.id === props.openThread?.id &&
                    thread.environmentId === props.openThread.environmentId
                  }
                  isRail={isRail}
                  targets={targets}
                  drag={dragSource({ kind: "thread", id: thread.id, folderId: thread.folderId })}
                  onOpen={() => props.onOpen(level, thread)}
                  onMove={(folderId) => apply(api.moveThread(thread.id, folderId))}
                />
              ))}
              {empty && <p className="p-3 text-muted">{empty}</p>}
            </div>
          </nav>
        )
      })}
      {asked && (
        <ConfirmDialog
          question={deletionQuestion(asked.title, asked.subtreeUnsettledCount)}
          action={asked.subtreeUnsettledCount > 0 ? "Delete & settle" : "Delete"}
          onCancel={() => setDeleting(null)}
          onConfirm={() => {
            setDeleting(null)
            props.onDeleteFolder(asked.id)
          }}
        >
          The folders in it go too. Settled threads are kept: the setting &quot;Show settled
          threads&quot; lists them.
        </ConfirmDialog>
      )}
    </div>
  )
}
