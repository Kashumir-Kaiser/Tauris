import { dateKey, type Deadline, type Session } from '../api'

export type View = 'Month' | 'Week' | 'Agenda'

// Use local noon for calendar arithmetic. Adding 24 hours skips or repeats
// calendar days across daylight saving transitions.
export function day(key: string) {
  return new Date(key.slice(0, 10) + 'T12:00:00')
}

export function shift(key: string, days: number) {
  const value = day(key)
  value.setDate(value.getDate() + days)
  return dateKey(value)
}

export function moveMonth(key: string, months: number) {
  const value = day(key)
  const selected = value.getDate()
  value.setMonth(value.getMonth() + months, 1)
  const end = new Date(value.getFullYear(), value.getMonth() + 1, 0)
  value.setDate(Math.min(selected, end.getDate()))
  return dateKey(value)
}

function monday(key: string) {
  return shift(key, -((day(key).getDay() + 6) % 7))
}

export function visibleDays(key: string, view: View) {
  const first = key.slice(0, 8) + '01'
  const last = shift(moveMonth(first, 1), -1)
  const from = view === 'Week' ? monday(key) : view === 'Month' ? monday(first) : first
  const to = view === 'Week' ? shift(from, 6) : view === 'Month' ? shift(monday(last), 6) : last
  const days: string[] = []
  for (let date = from; date <= to; date = shift(date, 1)) days.push(date)
  return days
}

export function timeOf(minutes: number) {
  return String(Math.floor(minutes / 60)).padStart(2, '0') + ':' + String(minutes % 60).padStart(2, '0')
}

export function localTimestamp(value: Date) {
  return dateKey(value) + 'T' + timeOf(value.getHours() * 60 + value.getMinutes())
}

export function toInstant(local: string) {
  const date = new Date(local)
  if (!Number.isFinite(+date) || localTimestamp(date) !== local) {
    throw new Error('Choose a valid date and time in your local time zone.')
  }
  // JS picks the earlier instant during a clock rollback. Check for a
  // second matching wall time before committing an absolute reminder.
  const nextDay = new Date(date)
  nextDay.setDate(nextDay.getDate() + 1)
  const rollback = nextDay.getTimezoneOffset() - date.getTimezoneOffset()
  if (rollback > 0 && localTimestamp(new Date(+date + rollback * 60000)) === local) {
    throw new Error('That time occurs twice when the clocks change. Choose a different time.')
  }
  return date.toISOString()
}

export type SessionDetail = Session & Pick<Deadline, 'project' | 'color' | 'status'>

export type CalendarItem = {
  id: string
  start: number
  end: number
  time: string
  column: number
  columns: number
} & ({ deadline: Deadline; session?: never } | { session: SessionDetail; deadline?: never })

// Assign lanes per cluster of overlapping intervals. A deadline has no
// duration, but needs enough room for a readable one-line label.
function position(items: CalendarItem[]) {
  const lanes: number[] = []
  let group = 0
  for (let i = 0; i <= items.length; i++) {
    const item = items[i]
    if (item && item.start < 0) {
      group = i + 1
      continue
    }
    if (!item || lanes.every((end) => end <= item.start)) {
      for (let j = group; j < i; j++) items[j].columns = lanes.length
      lanes.length = 0
      group = i
    }
    if (!item) continue
    const lane = lanes.findIndex((end) => end <= item.start)
    item.column = lane === -1 ? lanes.length : lane
    lanes[item.column] = Math.max(item.start + 30, item.end)
  }
}

export function organize(days: string[], deadlines: Deadline[], sessions: SessionDetail[]) {
  const byDay = new Map<string, CalendarItem[]>(days.map((key) => [key, []]))
  for (const deadline of deadlines) {
    const [key, time] = deadline.due_local.split('T')
    const start = time ? Number(time.slice(0, 2)) * 60 + Number(time.slice(3, 5)) : -1
    byDay
      .get(key)
      ?.push({ id: deadline.id, deadline, start, end: start, time: time || '', column: 0, columns: 1 })
  }
  for (const session of sessions) {
    const a = new Date(session.start)
    const b = new Date(session.end)
    const first = dateKey(a)
    const last = dateKey(b)
    for (
      let key = first < days[0] ? days[0] : first;
      key <= last && key <= days[days.length - 1];
      key = shift(key, 1)
    ) {
      const start = key === first ? a.getHours() * 60 + a.getMinutes() : 0
      const end = key === last ? b.getHours() * 60 + b.getMinutes() : 1440
      if (end === 0 && key !== first) break
      const time = timeOf(start) + '–' + timeOf(end)
      byDay.get(key)?.push({ id: session.id, session, start, end, time, column: 0, columns: 1 })
    }
  }
  for (const items of byDay.values()) {
    items.sort((a, b) => a.start - b.start || b.end - a.end)
    position(items)
  }
  return byDay
}
