import type { DeckState, Project, Thread } from "./deck.ts"

/** An entry of the first tier. The group without a project holds every thread. */
export type Group = { id: string; title: string; threads: Thread[] }

export const ALL = "all"

export function buildGroups(projects: Project[], threads: Thread[]): Group[] {
  return [
    { id: ALL, title: "All", threads },
    ...projects.map((project) => ({
      id: `project:${project.id}`,
      title: project.title,
      threads: threads.filter((thread) => thread.projectId === project.id),
    })),
  ]
}

/** The route of a thread in the T3 Code web UI. */
export function threadPath(server: DeckState["server"], thread: Thread): string | null {
  if (!server?.environmentId) return null
  return `/${encodeURIComponent(server.environmentId)}/${encodeURIComponent(thread.id)}`
}
