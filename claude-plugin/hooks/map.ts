// The programme window the pane draws: a pure function of the JSON that
// `greenlift programme session --json` answers. The map logic (standings,
// dependents, the ready order) is greenlift's; this file only lays it out.

import type { Row } from './pane.ts'
import { cellsOf, widthOf } from './transcript.ts'
import { cutLineTo } from './timeline.ts'

export type TicketStatus = 'closed' | 'frontier' | 'blocked' | 'waiting' | 'in_flight' | 'held' | 'out_of_scope'

export type ProgrammeTicket = {
  id: string
  name: string
  status: TicketStatus
  blocked_by: string[]
  open_blockers: string[]
  dependents: string[]
  due: string | null
  held: boolean
  // The unmet `waits_on` conditions of a waiting ticket.
  waits_on?: ProgrammeWait[]
}

export type ProgrammeWait = {
  condition: string
  state: 'unmet' | 'unknown' | 'not_checked' | 'invalid'
  latest: string | null
  reason: string | null
  checked_unix: number | null
}

export type ProgrammeCounts = {
  closed: number
  frontier: number
  blocked: number
  in_flight: number
  // An older relais answers neither.
  held?: number
  waiting?: number
  open: number
  out_of_scope: number
}

export type ProgrammeKind = 'work'

// A claimed ticket whose map was read.
export type ProgrammeMap = {
  repo: string
  slug: string
  ticket: string
  kind: ProgrammeKind
  holder: 'self'
  counts: ProgrammeCounts
  tickets: ProgrammeTicket[]
  ready: string[]
}

// A claimed ticket whose map could not be read.
export type ProgrammeFailed = { repo: string; slug: string; ticket: string; kind: ProgrammeKind; error: string }

export type ProgrammeView = ProgrammeMap | ProgrammeFailed

// The window at three heights: all of it, then head + current + counts, then
// the current ticket alone (what the pane keeps when the runs need the rows).
export type ProgrammeLayers = { full: Row[]; reduced: Row[]; current: Row[] }

export const MAX_DEPENDENTS = 4
const MAX_READY_ROWS = 2
const READY_INDENT = '       '

// `text` cut to `width` terminal cells, ending in `…` when cut.
export function cutToCells(text: string, width: number): string {
  const clean = cutLineTo(text, 10_000)
  if (widthOf(clean) <= width) return clean
  const chars = Array.from(clean)
  let cells = 0
  let out = ''
  for (const ch of chars) {
    const charCells = cellsOf(ch)
    if (cells + charCells > Math.max(1, width - 1)) break
    cells += charCells
    out += ch
  }
  return `${out}…`
}

const baseName = (path: string) => path.replace(/\/+$/, '').split('/').pop() || path

const isFailed = (view: ProgrammeView): view is ProgrammeFailed => 'error' in view

// `lead`, the name cut to what is left of `width`, then `tail`.
function named(lead: string, name: string, tail: string, width: number): string {
  const room = width - widthOf(lead) - widthOf(tail)
  const body = room >= 2 ? cutToCells(name, room) : ''
  return `${lead}${body}${tail}`
}

// What to run to see the reason the map could not be read.
export const FAILED_HINT = ' · greenlift programme session'

// When the answer was read, or that it never was.
function checkedText(wait: ProgrammeWait, nowMs: number): string {
  if (wait.state === 'invalid') return 'fix with greenlift programme check'
  if (wait.checked_unix === null) return 'not checked yet'
  const checked = `checked ${clockText(wait.checked_unix * 1000, nowMs)}`
  return wait.state === 'unknown' ? `unknown, ${checked}` : checked
}

// The first condition, and how many more: a row holds one.
function waitText(ticket: ProgrammeTicket, nowMs: number): string {
  const [first, ...rest] = ticket.waits_on ?? []
  if (!first) return ''
  const more = rest.length > 0 ? ` +${rest.length}` : ''
  return ` (waits on ${first.condition.replace('github-release:', '')}, ${checkedText(first, nowMs)}${more})`
}

// The claimed ticket's own conditions, one row each, under its row.
const waitRows = (ticket: ProgrammeTicket | undefined, width: number, nowMs: number): Row[] =>
  (ticket?.waits_on ?? []).map(wait => ({
    text: cutToCells(`  waits on ${wait.condition.replace('github-release:', '')} · ${checkedText(wait, nowMs)}`, width),
    dim: true,
  }))

const dueText = (due: string | null) => (due ? ` (due ${due.slice(5)})` : '')

function readyRows(view: ProgrammeMap, width: number): Row[] {
  const byId = new Map(view.tickets.map(t => [t.id, t]))
  const items = view.ready.map(id => `${id}${dueText(byId.get(id)?.due ?? null)}`)
  if (items.length === 0) return []
  const rows: string[] = []
  const lead = () => (rows.length === 0 ? 'ready: ' : READY_INDENT)
  let row = ''
  let shown = 0
  for (const item of items) {
    const candidate = row === '' ? `${lead()}${item}` : `${row} · ${item}`
    if (row === '' || widthOf(candidate) <= width) {
      row = candidate
      shown += 1
    } else if (rows.length + 1 < MAX_READY_ROWS) {
      rows.push(row)
      row = `${lead()}${item}`
      shown += 1
    } else break
  }
  rows.push(row)
  const hidden = items.length - shown
  if (hidden > 0) rows[rows.length - 1] = cutToCells(`${rows[rows.length - 1]} · +${hidden}`, width)
  return rows.map(text => ({ text: cutToCells(text, width), dim: true }))
}

function dependentRow(ticket: ProgrammeTicket, connector: string, width: number, nowMs: number): Row {
  const lead = `${connector} `
  switch (ticket.status) {
    case 'frontier':
      return { text: named(`${lead}○ ${ticket.id} `, ticket.name, '', width) }
    case 'blocked': {
      const needs = ticket.open_blockers.length > 0 ? ` (needs ${ticket.open_blockers.join(', ')})` : ''
      return { text: named(`${lead}· ${ticket.id} `, ticket.name, needs, width), dim: true }
    }
    case 'waiting':
      return { text: cutToCells(named(`${lead}◷ ${ticket.id} `, ticket.name, waitText(ticket, nowMs), width), width), dim: true }
    case 'held':
      return { text: named(`${lead}· ${ticket.id} `, ticket.name, ' (held)', width), dim: true }
    case 'in_flight':
      return { text: named(`${lead}▶ ${ticket.id} `, ticket.name, ' (in flight)', width), bold: true }
    case 'closed':
      return { text: named(`${lead}✓ ${ticket.id} `, ticket.name, '', width), dim: true }
    case 'out_of_scope':
      return { text: named(`${lead}– ${ticket.id} `, ticket.name, ' (out of scope)', width), dim: true }
  }
}

const OPEN_PARTS = (counts: ProgrammeCounts) => [
  `${counts.open} open`,
  `${counts.frontier} ready`,
  `${counts.blocked} blocked`,
  `${counts.in_flight} in flight`,
  ...(counts.held ? [`${counts.held} held`] : []),
  ...(counts.waiting ? [`${counts.waiting} waiting`] : []),
]
const OUT_OF_SCOPE_PARTS = (counts: ProgrammeCounts) => (counts.out_of_scope > 0 ? [`${counts.out_of_scope} out of scope`] : [])

// The open counts, for the full window, whose `✓ N closed` row already says closed.
function openCountsText(counts: ProgrammeCounts): string {
  return [...OPEN_PARTS(counts), ...OUT_OF_SCOPE_PARTS(counts)].join(' · ')
}

// Every count, for the reduced window, which has no closed row.
function allCountsText(counts: ProgrammeCounts): string {
  return [...OPEN_PARTS(counts), `${counts.closed} closed`, ...OUT_OF_SCOPE_PARTS(counts)].join(' · ')
}

export function programmeLayers(view: ProgrammeView, width: number, nowMs = Date.now()): ProgrammeLayers {
  const columns = Math.max(8, width)
  if (isFailed(view)) {
    const row: Row = { text: named(`programme ${view.slug} · `, view.error, FAILED_HINT, columns), dim: true }
    return { full: [row], reduced: [row], current: [row] }
  }
  const head: Row = {
    text: cutToCells(`programme ${view.slug} · ${baseName(view.repo)}`, columns),
    bold: true,
  }
  const byId = new Map(view.tickets.map(t => [t.id, t]))
  const current = byId.get(view.ticket)
  const currentRow: Row = {
    text: named('▶ ', `${view.ticket} ${current?.name ?? ''}`.trim(), ' ◀ you', columns),
    bold: true,
  }
  const reducedCounts: Row = { text: cutToCells(allCountsText(view.counts), columns), dim: true }
  const reduced = [head, currentRow, reducedCounts]

  const rows: Row[] = [head]
  if (view.counts.closed > 0) rows.push({ text: `✓ ${view.counts.closed} closed`, dim: true })
  const blocker = (current?.blocked_by ?? [])
    .map(id => byId.get(id))
    .filter((t): t is ProgrammeTicket => t !== undefined && t.status === 'closed')
    .pop()
  if (blocker) {
    rows.push({ text: named(`✓ ${blocker.id} `, blocker.name, '', columns), dim: true })
    rows.push({ text: '│', dim: true })
  }
  rows.push(currentRow, ...waitRows(current, columns, nowMs))
  const dependents = (current?.dependents ?? [])
    .map(id => byId.get(id))
    .filter((t): t is ProgrammeTicket => t !== undefined)
  const shown = dependents.slice(0, MAX_DEPENDENTS)
  const more = dependents.length - shown.length
  shown.forEach((ticket, i) => {
    const isLast = i === shown.length - 1 && more === 0
    rows.push(dependentRow(ticket, isLast ? '└─' : '├─', columns, nowMs))
  })
  if (more > 0) rows.push({ text: `└─ +${more} more`, dim: true })
  rows.push(...readyRows(view, columns))
  rows.push({ text: cutToCells(openCountsText(view.counts), columns), dim: true })
  return { full: rows, reduced, current: [currentRow] }
}

export const programmeRows = (view: ProgrammeView, width: number, nowMs = Date.now()): Row[] => programmeLayers(view, width, nowMs).full

// One launched ticket, as `greenlift programme launches --json` lists it
// (follow-ups f69), one case per state; `heartbeat.at` is unix seconds.
export const LAUNCH_STATES = ['running', 'done', 'held', 'ended', 'unrecorded'] as const
export type LaunchState = (typeof LAUNCH_STATES)[number]
export type Heartbeat = { tool: string; at: number }
type LaunchBase = { ticket: string; launchedAt: number | null }
export type LaunchRow = LaunchBase &
  (
    | { state: 'running'; heartbeat: Heartbeat | null }
    | { state: 'done' | 'held'; report: string }
    | { state: 'ended'; reason: string | null }
    | { state: 'unrecorded' }
  )

export const isLaunchState = (value: unknown): value is LaunchState => (LAUNCH_STATES as readonly unknown[]).includes(value)

// The launches the pane last read: their programme, and when (ms).
export type LaunchesShown = { slug: string; rows: LaunchRow[]; readAt: number }

export const MAX_LAUNCH_ROWS = 4
// The order rows are drawn in: a state left out fails to compile.
const LAUNCH_RANK: Record<LaunchState, number> = { running: 0, held: 1, unrecorded: 2, ended: 3, done: 4 }
const RANKED = [...LAUNCH_STATES].sort((a, b) => LAUNCH_RANK[a] - LAUNCH_RANK[b])

// `HH:MM` local time of `atMs`, `MM-DD HH:MM` when it is not the day of
// `nowMs`: a clock time stays true between redraws, an age would not.
export function clockText(atMs: number, nowMs: number): string {
  const at = new Date(atMs)
  const now = new Date(nowMs)
  const two = (n: number) => String(n).padStart(2, '0')
  const time = `${two(at.getHours())}:${two(at.getMinutes())}`
  const sameDay = at.getFullYear() === now.getFullYear() && at.getMonth() === now.getMonth() && at.getDate() === now.getDate()
  return sameDay ? time : `${two(at.getMonth() + 1)}-${two(at.getDate())} ${time}`
}

function launchTail(row: LaunchRow, nowMs: number): string {
  switch (row.state) {
    case 'running':
      return row.heartbeat ? ` · ${row.heartbeat.tool} at ${clockText(row.heartbeat.at * 1000, nowMs)}` : ''
    case 'done':
    case 'held':
      return ` · ${row.report}`
    case 'ended':
      return row.reason ? ` · ${row.reason}` : ''
    case 'unrecorded':
      return ' · claim held, no record'
  }
}

function launchRow(row: LaunchRow, nowMs: number, width: number): Row {
  const text = cutToCells(`⇢ ${row.ticket} ${row.state}${launchTail(row, nowMs)}`, width)
  return row.state === 'running' ? { text } : { text, dim: true }
}

// Running first, then held, unrecorded, ended, done; newest launch first in each.
export function orderedLaunches(rows: LaunchRow[]): LaunchRow[] {
  return [...rows].sort((a, b) => {
    const byState = LAUNCH_RANK[a.state] - LAUNCH_RANK[b.state]
    if (byState !== 0) return byState
    const byTime = (b.launchedAt ?? -Infinity) - (a.launchedAt ?? -Infinity)
    if (byTime !== 0 && !Number.isNaN(byTime)) return byTime
    return a.ticket < b.ticket ? -1 : a.ticket > b.ticket ? 1 : 0
  })
}

// `launches: 2 running · 1 done · as of HH:MM`, every state present
// counted.
export function launchesSummary(shown: LaunchesShown, width: number, nowMs: number): Row {
  return summaryRow(shown, width, nowMs, [])
}

// The summary of rows the last read could not refresh: `· may be stale`.
export function staleLaunchesSummary(shown: LaunchesShown, width: number, nowMs: number): Row {
  return summaryRow(shown, width, nowMs, ['may be stale'])
}

function summaryRow(shown: LaunchesShown, width: number, nowMs: number, trailing: string[]): Row {
  const counts = RANKED.map(state => [state, shown.rows.filter(r => r.state === state).length] as const)
    .filter(([, n]) => n > 0)
    .map(([state, n]) => `${n} ${state}`)
  const parts = [`launches: ${counts.length > 0 ? counts.join(' · ') : 'none'}`, `as of ${clockText(shown.readAt, nowMs)}`, ...trailing]
  return { text: cutToCells(parts.join(' · '), width), dim: true }
}

// The launch rows under a head: `launches <slug> · as of HH:MM`, then one
// row per launch, at most MAX_LAUNCH_ROWS, then `+N more`.
export function launchRows(shown: LaunchesShown, width: number, nowMs: number): Row[] {
  const columns = Math.max(8, width)
  const head: Row = { text: cutToCells(`launches ${shown.slug} · as of ${clockText(shown.readAt, nowMs)}`, columns), dim: true }
  const ordered = orderedLaunches(shown.rows)
  const kept = ordered.length > MAX_LAUNCH_ROWS ? ordered.slice(0, MAX_LAUNCH_ROWS - 1) : ordered
  const rows = kept.map(row => launchRow(row, nowMs, columns))
  if (kept.length < ordered.length) rows.push({ text: cutToCells(`+${ordered.length - kept.length} more`, columns), dim: true })
  return [head, ...rows]
}

// The status line's share of a programme.
export const programmeStatus = (view: ProgrammeView): string => `▶ ${view.slug} ${view.ticket}`

// What the pane's state carries of the programme, or nothing.
export function programmeState(memory: {
  shown: { view: ProgrammeView } | undefined
  note: string | undefined
  launches?: { shown: LaunchesShown | undefined; note: string | undefined }
}): { view?: ProgrammeView; note?: string; launches?: LaunchesShown; launchesNote?: string } | undefined {
  const view = memory.shown?.view
  const launches = memory.launches?.shown
  const launchesNote = memory.launches?.note
  if (view === undefined && memory.note === undefined && launches === undefined && launchesNote === undefined) return undefined
  return {
    ...(view ? { view } : {}),
    ...(memory.note ? { note: memory.note } : {}),
    ...(launches ? { launches } : {}),
    ...(launchesNote ? { launchesNote } : {}),
  }
}
