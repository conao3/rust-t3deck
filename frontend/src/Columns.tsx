import {
  ChevronsLeft,
  ChevronsRight,
  Folder,
  FolderPen,
  MessageSquare,
  MoreHorizontal,
  Pin,
} from "lucide-react"
import type { ReactNode } from "react"
import { Button, Menu, MenuItem, MenuTrigger, Popover } from "react-aria-components"
import type { DeckState, GroupColumn, Indicator, Thread } from "./api.ts"
import { hostAliases } from "./deck.ts"
import { hint, placed, showSlots } from "./groups.ts"
import { IconButton } from "./ui.tsx"

const INDICATORS: Record<Indicator, { label: string; className: string }> = {
  INPUT: { label: "Needs input", className: "bg-tier" },
  WORKING: { label: "Working", className: "bg-leaf" },
  FAILED: { label: "Failed", className: "bg-alert" },
  DONE: { label: "Done", className: "bg-text" },
  IDLE: { label: "Idle", className: "border border-muted/60" },
}

const ROW =
  "flex min-w-0 flex-1 items-center gap-2 py-1.5 pl-2 text-left outline-none focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-tier"

function ColumnHeader(props: {
  title: string
  hint: string | null
  isActive: boolean
  children?: ReactNode
}) {
  return (
    <div
      className={`flex h-7 shrink-0 items-center gap-1.5 border-b px-2 text-xs ${
        props.isActive ? "border-tier text-text" : "border-line text-muted"
      }`}
    >
      <span className="min-w-0 flex-1 truncate font-medium" title={props.title}>
        {props.title}
      </span>
      {props.hint && (
        <kbd className="shrink-0 rounded border border-line px-1 font-mono text-[10px] text-muted">
          {props.hint}
        </kbd>
      )}
      {props.children}
    </div>
  )
}

function GroupIcon({ isManual }: { isManual: boolean }) {
  const Icon = isManual ? FolderPen : Folder
  return <Icon aria-hidden className="size-3.5 shrink-0 text-muted" />
}

function Groups(props: {
  column: GroupColumn
  hint: string | null
  showSlots: boolean
  isActive: boolean
  isRail: boolean
  manual: ReadonlySet<string>
  onSelect: (id: string) => void
  onToggle: () => void
}) {
  const { column, isRail } = props
  const title = column.title ?? "Groups"
  const toggle = (
    <IconButton
      label={isRail ? `Expand ${title}` : `Shrink ${title}`}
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
  return (
    <nav
      aria-label={`Tier ${column.tier}: ${title}`}
      className={`flex shrink-0 flex-col border-r border-line ${isRail ? "w-8" : "w-44"}`}
    >
      {isRail ? (
        <div
          title={props.hint ? `${title} (${props.hint})` : title}
          className={`flex h-7 shrink-0 items-center justify-center border-b ${
            props.isActive ? "border-tier" : "border-line"
          }`}
        >
          {toggle}
        </div>
      ) : (
        <ColumnHeader title={title} hint={props.hint} isActive={props.isActive}>
          {toggle}
        </ColumnHeader>
      )}
      <div className="min-h-0 flex-1 overflow-y-auto">
        {column.groups.map((group, index) => {
          const slot = index + 1
          const isSelected = slot === column.selected
          return (
            <button
              key={group.id}
              type="button"
              aria-current={isSelected}
              aria-label={isRail ? group.title : undefined}
              title={isRail ? `${group.title} (${group.count})` : group.title}
              onClick={() => props.onSelect(group.id)}
              className={`${ROW} w-full pr-2 hover:bg-line/60 ${isSelected ? "bg-line" : ""}`}
            >
              {isRail ? (
                <span
                  className={`w-4 shrink-0 truncate text-center font-mono text-[11px] ${
                    props.showSlots && slot <= 9
                      ? "font-semibold text-tier"
                      : isSelected
                        ? "font-bold text-tier"
                        : "text-muted"
                  }`}
                >
                  {props.showSlots && slot <= 9 ? slot : group.title.slice(0, 1)}
                </span>
              ) : (
                <>
                  <span className="flex size-4 shrink-0 items-center justify-center">
                    {props.showSlots && slot <= 9 ? (
                      <span className="font-mono text-[11px] font-semibold text-tier">{slot}</span>
                    ) : (
                      <GroupIcon isManual={props.manual.has(group.id)} />
                    )}
                  </span>
                  <span className="min-w-0 flex-1 truncate">{group.title}</span>
                  <span className="text-[11px] text-muted tabular-nums">{group.count}</span>
                </>
              )}
            </button>
          )
        })}
      </div>
    </nav>
  )
}

type Target = { id: string; label: string }

type OpenThread = Pick<Thread, "id" | "environmentId">

const NOWHERE = "remove"

function ThreadMenu(props: {
  thread: Thread
  targets: Target[]
  onMove: (groupId: string | null) => void
}) {
  const { thread } = props
  const items = [
    ...props.targets,
    ...(thread.groupId ? [{ id: NOWHERE, label: "Remove from its group" }] : []),
  ]
  return (
    <MenuTrigger>
      <Button
        aria-label={`Move ${thread.title}`}
        className="mr-1 flex size-5 shrink-0 items-center justify-center rounded text-muted opacity-0 outline-none group-hover:opacity-100 data-[focus-visible]:opacity-100 data-[focus-visible]:outline-2 data-[focus-visible]:outline-tier data-[hovered]:bg-ground data-[hovered]:text-text aria-expanded:opacity-100"
      >
        <MoreHorizontal aria-hidden className="size-3.5" />
      </Button>
      <Popover
        placement="right top"
        className="max-w-80 overflow-y-auto rounded border border-line bg-panel p-1 shadow-xl"
      >
        <p className="px-2 py-1 text-xs text-muted">
          {props.targets.length > 0
            ? "Move to a manual group"
            : "Add a manual group in the tree editor first."}
        </p>
        <Menu
          aria-label="Manual groups"
          items={items}
          selectionMode="single"
          selectedKeys={thread.groupId ? [thread.groupId] : []}
          onAction={(key) => props.onMove(key === NOWHERE ? null : String(key))}
          className="outline-none"
        >
          {(item) => (
            <MenuItem
              id={item.id}
              textValue={item.label}
              className={`cursor-default truncate rounded px-2 py-1 outline-none data-[focused]:bg-line data-[selected]:text-tier ${
                item.id === NOWHERE ? "text-alert" : ""
              }`}
            >
              {item.label}
            </MenuItem>
          )}
        </Menu>
      </Popover>
    </MenuTrigger>
  )
}

function Threads(props: {
  threads: Thread[]
  /** Names of the hosts by environment id, when there are several */
  aliases: ReadonlyMap<string, string> | null
  title: string
  hint: string | null
  showSlots: boolean
  isActive: boolean
  openThread: OpenThread | null
  targets: Target[]
  onOpen: (thread: Thread) => void
  onMove: (threadId: string, groupId: string | null) => void
}) {
  return (
    <nav aria-label="Threads" className="flex w-64 shrink-0 flex-col border-r border-line">
      <ColumnHeader title={props.title} hint={props.hint} isActive={props.isActive}>
        <MessageSquare aria-hidden className="size-3.5 shrink-0" />
      </ColumnHeader>
      <div className="min-h-0 flex-1 overflow-y-auto">
        {props.threads.map((thread, index) => {
          const slot = index + 1
          const isOpen =
            thread.id === props.openThread?.id &&
            thread.environmentId === props.openThread.environmentId
          return (
            <div
              key={thread.id}
              className={`group flex items-center hover:bg-line/60 ${isOpen ? "bg-line" : ""} ${
                thread.settled ? "opacity-60" : ""
              }`}
            >
              <button
                type="button"
                title={thread.title}
                aria-current={isOpen}
                onClick={() => props.onOpen(thread)}
                className={ROW}
              >
                <span className="flex size-4 shrink-0 items-center justify-center">
                  {props.showSlots && slot <= 9 ? (
                    <span className="font-mono text-[11px] font-semibold text-leaf">{slot}</span>
                  ) : (
                    <span
                      role="img"
                      aria-label={INDICATORS[thread.indicator].label}
                      className={`size-2 shrink-0 rounded-full ${INDICATORS[thread.indicator].className}`}
                    />
                  )}
                </span>
                <span className="min-w-0 flex-1 truncate">{thread.title}</span>
                {props.aliases && (
                  <span
                    title={thread.host}
                    className="max-w-16 shrink-0 truncate rounded bg-line px-1 text-[10px] text-muted"
                  >
                    {props.aliases.get(thread.environmentId) ?? thread.host}
                  </span>
                )}
                {thread.pinned && (
                  <Pin aria-label="Pinned" className="size-3 shrink-0 text-muted" />
                )}
              </button>
              <ThreadMenu
                thread={thread}
                targets={props.targets}
                onMove={(groupId) => props.onMove(thread.id, groupId)}
              />
            </div>
          )
        })}
        {props.threads.length === 0 && (
          <p className="p-3 text-muted">No open threads in this group.</p>
        )}
      </div>
    </nav>
  )
}

/** The sidebar: one column per tier and the threads of the selected group. */
export function Columns(props: {
  state: DeckState
  openThread: OpenThread | null
  heldModifiers: string
  pendingTier: number | null
  onSelect: (tier: number, id: string) => void
  onOpen: (thread: Thread) => void
  onMove: (threadId: string, groupId: string | null) => void
  onToggleTier: (tier: number) => void
}) {
  const { state } = props
  const { keybindings, preferences, groups } = state.config
  const manual = placed(groups).filter(({ group }) => group.kind === "MANUAL")
  const last = state.columns.at(-1)
  const selected = state.columns
    .map((column) => (column.selected ? column.groups[column.selected - 1]?.title : undefined))
    .findLast((title) => title !== undefined)
  return (
    <div className="flex max-w-[75%] shrink-0 overflow-x-auto">
      {state.columns.map((column) => {
        const shrinks = preferences.compactRails && column !== last
        return (
          <Groups
            key={column.tier}
            column={column}
            hint={hint(keybindings, column.tier)}
            showSlots={showSlots(keybindings, column.tier, props.heldModifiers, props.pendingTier)}
            isActive={state.focus === column.tier}
            isRail={shrinks !== preferences.toggledTiers.includes(column.tier)}
            manual={new Set(manual.map(({ group }) => group.id))}
            onSelect={(id) => props.onSelect(column.tier, id)}
            onToggle={() => props.onToggleTier(column.tier)}
          />
        )
      })}
      <Threads
        threads={state.threads}
        aliases={state.hosts.length > 1 ? hostAliases(state.hosts) : null}
        title={selected ?? "Threads"}
        hint={hint(keybindings, 0)}
        showSlots={showSlots(keybindings, 0, props.heldModifiers, props.pendingTier)}
        isActive={state.focus > state.columns.length}
        openThread={props.openThread}
        targets={manual.map(({ group, titles }) => ({ id: group.id, label: titles.join(" / ") }))}
        onOpen={props.onOpen}
        onMove={props.onMove}
      />
    </div>
  )
}
