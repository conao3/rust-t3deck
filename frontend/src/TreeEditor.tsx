import { useQuery } from "@tanstack/react-query"
import { ArrowDown, ArrowUp, FolderPlus, Plus, Trash2, X } from "lucide-react"
import { useState } from "react"
import { api, type DeckState, type Dimension, type Group, type RuleKind } from "./api.ts"
import {
  addGroup,
  DIMENSIONS,
  MAX_TIERS,
  newGroup,
  placed,
  removeGroup,
  RULES,
  shiftGroup,
  updateGroup,
} from "./groups.ts"
import { ActionButton, Choice, DialogFrame, IconButton, Problems, TextInput } from "./ui.tsx"

const KINDS = [
  { id: "AUTO", label: "Automatic: threads that match a rule" },
  { id: "MANUAL", label: "Manual: threads that you move here" },
] as const

const STATUSES = [
  { id: "input", label: "Needs input" },
  { id: "working", label: "Working" },
  { id: "failed", label: "Failed" },
  { id: "done", label: "Done" },
  { id: "idle", label: "Idle" },
] as const

const DIMENSION_OPTIONS = (["PROJECT", "HOST", "STATUS"] as const).map((id) => ({
  id,
  label: DIMENSIONS[id],
}))

function RuleFields(props: {
  group: Group
  state: DeckState
  onChange: (change: Partial<Group>) => void
}) {
  const rule = props.group.rule ?? { kind: "ALL" as const, value: "" }
  const label = RULES.find(({ kind }) => kind === rule.kind)?.value
  const setValue = (value: string) => props.onChange({ rule: { ...rule, value } })
  const projects = props.state.projects.map(({ id, title }) => ({ id, label: title }))
  return (
    <>
      <Choice
        label="Rule"
        value={rule.kind}
        options={RULES.map(({ kind, label: text }) => ({ id: kind, label: text }))}
        onChange={(kind: RuleKind) =>
          props.onChange({ rule: { kind, value: kind === "STATUS" ? "working" : "" } })
        }
      />
      {rule.kind === "STATUS" ? (
        <Choice
          label="Status"
          value={STATUSES.find(({ id }) => id === rule.value)?.id ?? null}
          options={STATUSES}
          onChange={setValue}
        />
      ) : (
        label && <TextInput label={label} value={rule.value} onChange={setValue} />
      )}
      {rule.kind === "PROJECT" && projects.length > 0 && (
        <Choice
          label="Choose a project"
          value={projects.find(({ id }) => id === rule.value)?.id ?? null}
          options={projects}
          onChange={setValue}
        />
      )}
      {rule.kind === "SETTLED" && !props.state.config.preferences.showSettled && (
        <p className="text-xs text-muted">Settled threads are hidden in Settings.</p>
      )}
    </>
  )
}

function SplitFields(props: {
  splits: Dimension[]
  room: number
  onChange: (splits: Dimension[]) => void
}) {
  const { splits } = props
  return (
    <fieldset className="flex flex-col gap-2">
      <legend className="mb-1 text-xs text-muted">Generated tiers below this group</legend>
      {splits.map((split, index) => (
        // The tiers have no identity besides their place.
        // oxlint-disable-next-line react/no-array-index-key
        <div key={index} className="flex items-end gap-1">
          <div className="flex-1">
            <Choice
              label={`One group per value, level ${index + 1}`}
              value={split}
              options={DIMENSION_OPTIONS}
              onChange={(next) => props.onChange(splits.with(index, next))}
            />
          </div>
          <IconButton
            label={`Remove generated level ${index + 1}`}
            onPress={() => props.onChange(splits.toSpliced(index, 1))}
          >
            <X aria-hidden className="size-3.5" />
          </IconButton>
        </div>
      ))}
      <span>
        <ActionButton
          isDisabled={props.room <= 0}
          onPress={() =>
            props.onChange([...splits, splits.includes("PROJECT") ? "STATUS" : "PROJECT"])
          }
        >
          <Plus aria-hidden className="size-3.5" />
          Add generated tier
        </ActionButton>
      </span>
    </fieldset>
  )
}

function Editor(props: {
  state: DeckState
  onSaved: (state: DeckState) => void
  onClose: () => void
}) {
  const [groups, setGroups] = useState(props.state.config.groups)
  const [selectedId, setSelectedId] = useState(groups[0]?.id ?? null)
  const [failure, setFailure] = useState<string | null>(null)
  const templates = useQuery({ queryKey: ["templates"], queryFn: api.templates })
  const check = useQuery({
    queryKey: ["check-groups", groups],
    queryFn: () => api.checkGroups(groups),
    placeholderData: (previous) => previous,
    gcTime: 0,
  })
  const rows = placed(groups)
  const selected = rows.find(({ group }) => group.id === selectedId)
  const change = (values: Partial<Group>) =>
    selected && setGroups(updateGroup(groups, selected.group.id, values))
  const add = (parent: string | null) => {
    const added = newGroup()
    setGroups(addGroup(groups, parent, added))
    setSelectedId(added.id)
  }
  const save = async () => {
    try {
      props.onSaved(await api.saveGroups(groups))
      props.onClose()
    } catch (error) {
      setFailure(error instanceof Error ? error.message : String(error))
    }
  }
  const room = selected ? MAX_TIERS - selected.depth - selected.group.splits.length : 0
  return (
    <DialogFrame
      title="Groups"
      isOpen
      onClose={props.onClose}
      footer={
        <>
          <Problems texts={[check.data, failure].filter((text) => typeof text === "string")} />
          <span className="ml-auto flex shrink-0 gap-2">
            <ActionButton onPress={props.onClose}>Cancel</ActionButton>
            <ActionButton
              tone="primary"
              isDisabled={typeof check.data === "string"}
              onPress={() => void save()}
            >
              Save groups
            </ActionButton>
          </span>
        </>
      }
    >
      <section className="mb-4 flex flex-wrap items-center gap-2">
        <span className="text-xs text-muted">Start from a template:</span>
        {templates.data?.map((template) => (
          <ActionButton
            key={template.id}
            onPress={() => {
              setGroups(template.groups)
              setSelectedId(template.groups[0]?.id ?? null)
            }}
          >
            {template.title}
          </ActionButton>
        ))}
        <span className="w-full text-xs text-muted">
          A template replaces the whole tree and its manual assignments when you save.
        </span>
      </section>
      <div className="grid grid-cols-2 gap-4">
        <div className="flex min-w-0 flex-col gap-2">
          <ul aria-label="Group tree" className="rounded border border-line">
            {rows.map(({ group, depth }) => (
              <li key={group.id}>
                <button
                  type="button"
                  aria-current={group.id === selected?.group.id}
                  onClick={() => setSelectedId(group.id)}
                  style={{ paddingLeft: `${depth * 0.875}rem` }}
                  className="flex w-full items-center gap-2 py-1 pr-2 text-left outline-none hover:bg-line/60 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-tier aria-[current=true]:bg-line"
                >
                  <span className="font-mono text-[11px] text-tier">{depth}</span>
                  <span className="min-w-0 flex-1 truncate">{group.title || "No name"}</span>
                  <span className="shrink-0 text-[11px] text-muted">
                    {group.splits.length > 0
                      ? `by ${group.splits.map((split) => DIMENSIONS[split].toLowerCase()).join(", ")}`
                      : group.kind === "MANUAL"
                        ? "manual"
                        : ""}
                  </span>
                </button>
              </li>
            ))}
            {rows.length === 0 && <li className="p-3 text-muted">The tree is empty.</li>}
          </ul>
          <span>
            <ActionButton onPress={() => add(null)}>
              <FolderPlus aria-hidden className="size-3.5" />
              Add top group
            </ActionButton>
          </span>
        </div>
        {selected ? (
          <div className="flex min-w-0 flex-col gap-3">
            <div className="flex items-center gap-1">
              <span className="mr-auto truncate text-xs text-muted">
                Tier {selected.depth}: {selected.titles.join(" / ")}
              </span>
              <IconButton
                label="Move up"
                onPress={() => setGroups(shiftGroup(groups, selected.group.id, -1))}
              >
                <ArrowUp aria-hidden className="size-3.5" />
              </IconButton>
              <IconButton
                label="Move down"
                onPress={() => setGroups(shiftGroup(groups, selected.group.id, 1))}
              >
                <ArrowDown aria-hidden className="size-3.5" />
              </IconButton>
            </div>
            <TextInput
              label="Name"
              value={selected.group.title}
              onChange={(title) => change({ title })}
            />
            <Choice
              label="Kind"
              value={selected.group.kind}
              options={KINDS}
              onChange={(kind) =>
                change({ kind, rule: kind === "AUTO" ? { kind: "ALL", value: "" } : null })
              }
            />
            {selected.group.kind === "AUTO" ? (
              <RuleFields group={selected.group} state={props.state} onChange={change} />
            ) : (
              <p className="text-xs text-muted">
                {selected.group.threads.length} assigned. Use the menu of a thread in the sidebar to
                move it here. The groups below also add their threads.
              </p>
            )}
            <SplitFields
              splits={selected.group.splits}
              room={room}
              onChange={(splits) => change({ splits })}
            />
            <div className="flex gap-2">
              <ActionButton
                isDisabled={selected.depth >= MAX_TIERS}
                onPress={() => add(selected.group.id)}
              >
                <FolderPlus aria-hidden className="size-3.5" />
                Add group below
              </ActionButton>
              <ActionButton
                tone="danger"
                onPress={() => {
                  setGroups(removeGroup(groups, selected.group.id))
                  setSelectedId(null)
                }}
              >
                <Trash2 aria-hidden className="size-3.5" />
                Delete with groups below
              </ActionButton>
            </div>
          </div>
        ) : (
          <p className="text-muted">Choose a group to change it.</p>
        )}
      </div>
    </DialogFrame>
  )
}

/** Mounts with every opening, so that each one starts from the stored tree. */
export function TreeEditor(props: {
  isOpen: boolean
  state: DeckState
  onSaved: (state: DeckState) => void
  onClose: () => void
}) {
  return props.isOpen ? (
    <Editor state={props.state} onSaved={props.onSaved} onClose={props.onClose} />
  ) : null
}
