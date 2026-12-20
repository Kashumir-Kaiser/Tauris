import type { Project } from './api'

export type SidebarPreferences = { collapsed: boolean; pinned: string[]; recent: string[] }
const key = 'tauris-sidebar'

export function readSidebar(): SidebarPreferences {
  const ids = (list: unknown) =>
    Array.isArray(list) ? [...new Set(list.filter((id): id is string => typeof id === 'string'))] : []
  try {
    const data = JSON.parse(localStorage.getItem(key) || '{}')
    return { collapsed: data.collapsed === true, pinned: ids(data.pinned), recent: ids(data.recent) }
  } catch {
    return { collapsed: false, pinned: [], recent: [] }
  }
}

export function saveSidebar(preferences: SidebarPreferences) {
  try {
    localStorage.setItem(key, JSON.stringify(preferences))
  } catch {
    // The sidebar stays usable when browser storage is disabled.
  }
}

// Workspace projects can change independently of these device-local preferences.
export function shortcuts(projects: Project[], pinned: string[], recent: string[]) {
  const remaining = new Map(projects.map((p) => [p.id, p]))
  const result: Project[] = []
  for (const id of [...pinned, ...recent]) {
    const project = remaining.get(id)
    if (project) {
      result.push(project)
      remaining.delete(id)
    }
  }
  return result.concat([...remaining.values()])
}
