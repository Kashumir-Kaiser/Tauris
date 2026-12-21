import type { Deadline, Project, Session, Theme } from './api'

export function lastOpen(): string | null {
  try {
    return localStorage.getItem('last-open')
  } catch {
    // Storage may be restricted. The service can choose the latest draft.
    return null
  }
}

export type TodayData = {
  day: string
  month: string
  items: Deadline[]
  recent: Deadline | null
  alarms: { title: string; deadline_id: string; at: string; status: string }[]
  sessions: Session[]
  initialized: boolean
  dots: Record<string, string>
}

export type Bootstrap = {
  recovery_only?: boolean
  workspace_id: string
  workspace_epoch: string
  projects: Project[]
  focus: { kind: string; id: string; title: string } | null
  theme: Theme | null
  today: TodayData | null
}
