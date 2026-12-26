// The session's programme: `greenlift programme session --json` is read on
// events only (never polled), outside the 100 ms flush, and the pane draws
// the answer (map.ts). greenlift owns the claims and the map; this module only
// asks, and keeps the newest answer for the session that asked.

import type { Fx } from './fx.ts'
import { recordEvent, withinBound } from './events.ts'
import { isLaunchState, type LaunchRow, type ProgrammeView } from './map.ts'
import type { LaunchTarget, Store } from './store.ts'
import { markDirty, openPane } from './ui.ts'

export const PROGRAMME_BOUND_MS = 5000
export const OLDER_GREENLIFT_ROW = 'programme view needs a newer greenlift · greenlift install'
const STALE_NOTE = 'programme view may be stale · greenlift programme session --session <id>'

// A main-chain Bash command that changes which ticket the session holds, or
// starts one (`launch`: the session's claim is handed over).
const PROGRAMME_COMMAND = /\bgreenlift\s+programme\s+(claim|release|next|launch)\b/

const isMainChainBash = (e: any): boolean => String(e?.tool) === 'Bash' && e?.agentId === undefined && typeof e?.command === 'string'

export const isProgrammeCommand = (e: any): boolean => isMainChainBash(e) && PROGRAMME_COMMAND.test(e.command)

// A main-chain Bash command after which the launched tickets are read again
// (follow-ups f69): an event, never a poll.
const LAUNCHES_COMMAND = /\bgreenlift\s+programme\s+(launch|launches|wait|drive)\b/

export const isLaunchesCommand = (e: any): boolean => isMainChainBash(e) && LAUNCHES_COMMAND.test(e.command)

// The flags of `launch`, `launches`, `wait` and `drive` that take a value.
const VALUE_FLAGS = new Set(['--dir', '--driver', '--model', '--budget-cap', '--permission-mode', '--root'])
const SHELL_END = /^(&&|\|\||;|\||&|>|>>|<|2>|2>&1)$/
const UNSAFE = /[$'"`\\]/
// A programme slug as a map directory name is written: anything else (a
// redirect, `p;`) is not one, and is not remembered.
const SLUG = /^[A-Za-z0-9][A-Za-z0-9._-]*$/

// The programme a launches command names: its first positional after the
// subcommand and its `--dir`. Nothing for `--all`, a relative or unsafe
// `--dir`, or an unsafe slug: the remembered target then stays.
export function launchTargetOf(command: string): LaunchTarget | undefined {
  const found = LAUNCHES_COMMAND.exec(command)
  if (!found) return undefined
  const tokens = command.slice(found.index + found[0].length).split(/\s+/).filter(Boolean)
  let slug: string | undefined
  let dir: string | undefined
  let isOptionsEnd = false
  for (let i = 0; i < tokens.length; i++) {
    const token = tokens[i]
    if (SHELL_END.test(token) || token.startsWith('#')) break
    if (!isOptionsEnd && token === '--') {
      isOptionsEnd = true
      continue
    }
    if (!isOptionsEnd && token === '--all') return undefined
    if (!isOptionsEnd && token.startsWith('--')) {
      const eq = token.indexOf('=')
      const flag = eq < 0 ? token : token.slice(0, eq)
      if (!VALUE_FLAGS.has(flag)) continue
      const flagArgument = eq < 0 ? tokens[++i] : token.slice(eq + 1)
      if (flag === '--dir') dir = flagArgument
      continue
    }
    if (!isOptionsEnd && token.startsWith('-')) continue
    if (slug === undefined) slug = token
  }
  if (!slug || !SLUG.test(slug)) return undefined
  if (dir !== undefined && (!dir.startsWith('/') || UNSAFE.test(dir))) return undefined
  return { slug, dir }
}

export type ReadSource = 'start' | 'clear' | 'resume' | 'fork' | 'command'

const argvOf = (session: string, dir: string | undefined) => [
  'greenlift',
  'programme',
  'session',
  '--json',
  '--no-fetch',
  '--session',
  session,
  ...(dir ? ['--dir', dir] : []),
]

const oneLine = (text: unknown) => String(text ?? '').split('\n').find(line => line.trim() !== '')?.trim() ?? ''

const TICKET_STATUSES: ReadonlySet<string> = new Set(['closed', 'frontier', 'blocked', 'waiting', 'in_flight', 'held', 'out_of_scope'])
const COUNT_FIELDS = ['closed', 'frontier', 'blocked', 'in_flight', 'open', 'out_of_scope'] as const
// Counts an older relais does not answer.
const LATER_COUNT_FIELDS = ['held', 'waiting'] as const
const WAIT_STATES: ReadonlySet<string> = new Set(['unmet', 'unknown', 'not_checked', 'invalid'])

const isText = (field: unknown): field is string => typeof field === 'string'
const isTextList = (field: unknown): field is string[] => Array.isArray(field) && field.every(isText)
const isCount = (field: unknown) => typeof field === 'number' && Number.isInteger(field) && field >= 0

const isTextOrNull = (field: unknown) => field === null || isText(field)

function isWait(wait: any): boolean {
  return (
    wait !== null &&
    typeof wait === 'object' &&
    isText(wait.condition) &&
    WAIT_STATES.has(wait.state) &&
    isTextOrNull(wait.latest) &&
    isTextOrNull(wait.reason) &&
    (wait.checked_unix === null || isCount(wait.checked_unix))
  )
}

function isTicket(ticket: any): boolean {
  return (
    ticket !== null &&
    typeof ticket === 'object' &&
    isText(ticket.id) &&
    isText(ticket.name) &&
    TICKET_STATUSES.has(ticket.status) &&
    isTextList(ticket.blocked_by) &&
    isTextList(ticket.open_blockers) &&
    isTextList(ticket.dependents) &&
    (ticket.due === null || isText(ticket.due)) &&
    typeof ticket.held === 'boolean' &&
    (ticket.waits_on === undefined || (Array.isArray(ticket.waits_on) && ticket.waits_on.every(isWait)))
  )
}

// The view in a `programme` object, when every field the pane reads is there
// and of its type; anything else is not a view.
export function decodeView(programme: unknown): ProgrammeView | undefined {
  const view: any = programme
  if (view === null || typeof view !== 'object') return undefined
  const isKnown = isText(view.repo) && isText(view.slug) && isText(view.ticket) && view.kind === 'work'
  if (!isKnown) return undefined
  if (isText(view.error)) return view as ProgrammeView
  const isMap =
    view.holder === 'self' &&
    view.counts !== null &&
    typeof view.counts === 'object' &&
    COUNT_FIELDS.every(field => isCount(view.counts[field])) &&
    LATER_COUNT_FIELDS.every(field => view.counts[field] === undefined || isCount(view.counts[field])) &&
    Array.isArray(view.tickets) &&
    view.tickets.every(isTicket) &&
    isTextList(view.ready)
  return isMap ? (view as ProgrammeView) : undefined
}

function viewOf(stdout: string): { kind: 'none' } | { kind: 'view'; view: ProgrammeView } | { kind: 'unreadable' } {
  let parsed: any
  try {
    parsed = JSON.parse(stdout)
  } catch {
    return { kind: 'unreadable' }
  }
  if (parsed?.programme === null) return { kind: 'none' }
  const view = decodeView(parsed?.programme)
  return view ? { kind: 'view', view } : { kind: 'unreadable' }
}

// Reads the programme the session holds. Detached by every caller: it never
// delays a hook, and a reply that is older than the newest read, or belongs
// to another session, is dropped.
export async function readProgramme(fx: Fx, store: Store, _source: ReadSource = 'start') {
  const memory = store.programme
  if (store.closed || memory.isOlder) return
  let session: unknown
  try {
    session = await fx.session.id()
  } catch {
    return // Fail open: no session id, no read
  }
  if (typeof session !== 'string' || session === '') return // Fail open: no session id, no read
  if (memory.session !== session) {
    memory.session = session
    memory.shown = undefined
    memory.note = undefined
    markDirty(store)
  }
  memory.seq += 1
  const seq = memory.seq
  memory.newest = seq
  const reply = await withinBound(fx, PROGRAMME_BOUND_MS, () =>
    fx.process.run(argvOf(session as string, store.router.cwd), {
      ...(store.router.cwd ? { cwd: store.router.cwd } : {}),
      timeoutMs: PROGRAMME_BOUND_MS,
    }),
  )
  if (store.closed || memory.session !== session || memory.newest !== seq) return
  const now = await fx.clock.now()
  if (store.closed || memory.session !== session || memory.newest !== seq) return
  if (reply.kind !== 'ok') {
    // A timeout or a failed spawn keeps the view of this session.
    await recordEvent(fx, store, { at: now, kind: 'read', result: 'error' })
    return
  }
  const { exitCode, stdout, stderr } = reply.value ?? {}
  if (exitCode === 2 && /unrecognized subcommand\s+'?session'?/i.test(String(stderr ?? ''))) {
    memory.isOlder = true
    memory.shown = undefined
    memory.note = OLDER_GREENLIFT_ROW
    markDirty(store)
    await recordEvent(fx, store, { at: now, kind: 'read', result: 'error' })
    return
  }
  if (exitCode === 2) {
    memory.note = `programme view unavailable · ${oneLine(stderr) || 'usage error'}`
    markDirty(store)
    await recordEvent(fx, store, { at: now, kind: 'read', result: 'error' })
    return
  }
  // Exit 1, any other code and a signal: the answer cannot be trusted, the last view stays beside the note.
  const read = exitCode === 0 ? viewOf(String(stdout ?? '')) : ({ kind: 'unreadable' } as const)
  if (read.kind === 'unreadable') {
    memory.note = STALE_NOTE
    markDirty(store)
    await recordEvent(fx, store, { at: now, kind: 'read', result: 'error' })
    return
  }
  memory.note = undefined
  if (read.kind === 'none') {
    memory.shown = undefined
    markDirty(store)
    await recordEvent(fx, store, { at: now, kind: 'read', result: 'null' })
    return
  }
  memory.shown = { view: read.view, readAt: now, seq }
  markDirty(store)
  await recordEvent(fx, store, { at: now, kind: 'read', result: 'shown' })
  // Unasked, once per session, as quiet runs do: the pane opens without taking focus.
  if (!memory.opened.has(session)) {
    memory.opened.add(session)
    await openPane(fx, store)
  }
}

// A session ended: its view, its launch rows and every read still pending
// are dropped; a /clear keeps the launch target.
export function onProgrammeSessionEnd(store: Store, reason: string, _ended: string | undefined) {
  const memory = store.programme
  memory.session = undefined
  memory.shown = undefined
  memory.note = memory.isOlder ? OLDER_GREENLIFT_ROW : undefined
  memory.newest = memory.seq + 1
  memory.seq = memory.newest
  const launches = memory.launches
  launches.shown = undefined
  launches.note = launches.isOlder ? OLDER_LAUNCHES_ROW : undefined
  launches.newest = launches.seq + 1
  launches.seq = launches.newest
  if (reason !== 'clear') launches.target = undefined
  markDirty(store)
}

export const OLDER_LAUNCHES_ROW = 'launch rows need a newer greenlift · greenlift install'

const isFiniteNumber = (field: unknown): field is number => typeof field === 'number' && Number.isFinite(field)
const fieldOf = (value: unknown, key: string): unknown =>
  value !== null && typeof value === 'object' ? (value as Record<string, unknown>)[key] : undefined

// One row of `launches --json`, or nothing when a field the pane reads is
// missing or of another type.
function decodeLaunch(row: unknown): LaunchRow | undefined {
  const ticket = fieldOf(row, 'ticket')
  const state = fieldOf(row, 'state')
  if (!isText(ticket) || !isLaunchState(state)) return undefined
  const launchedAt = fieldOf(row, 'launched_at')
  const base = { ticket, launchedAt: isFiniteNumber(launchedAt) ? launchedAt : null }
  switch (state) {
    case 'running': {
      const beat = fieldOf(row, 'heartbeat')
      const tool = fieldOf(beat, 'tool')
      const at = fieldOf(beat, 'at')
      return { ...base, state, heartbeat: isText(tool) && isFiniteNumber(at) ? { tool, at } : null }
    }
    case 'done':
    case 'held': {
      const report = fieldOf(fieldOf(row, 'report'), 'text')
      return isText(report) ? { ...base, state, report } : undefined
    }
    case 'ended': {
      const reason = fieldOf(row, 'reason')
      return { ...base, state, reason: isText(reason) ? reason : null }
    }
    case 'unrecorded':
      return { ...base, state }
  }
}

function launchesOf(stdout: string): LaunchRow[] | undefined {
  let parsed: unknown
  try {
    parsed = JSON.parse(stdout)
  } catch {
    return undefined
  }
  if (!Array.isArray(parsed)) return undefined
  const rows = parsed.map(decodeLaunch)
  return rows.every((row): row is LaunchRow => row !== undefined) ? rows : undefined
}

const targetKey = (target: LaunchTarget) => `${target.slug}\u0000${target.dir ?? ''}`

// Remembers the programme a launches command names, when it names one.
export function noteLaunchTarget(store: Store, command: string) {
  const target = launchTargetOf(command)
  if (target) store.programme.launches.target = target
}

// Reads the launched tickets of the remembered programme, else of the
// view's. Detached by every caller; bound to the session, to the target and
// to the newest launches read, never to the view's reads.
export async function readLaunches(fx: Fx, store: Store) {
  const programme = store.programme
  const memory = programme.launches
  if (store.closed || memory.isOlder) return
  const viewSlug = programme.shown?.view.slug
  const target: LaunchTarget | undefined = memory.target ?? (viewSlug ? { slug: viewSlug, dir: undefined } : undefined)
  if (!target) return
  let session: unknown
  try {
    session = await fx.session.id()
  } catch {
    return // Fail open: no session id, no read
  }
  if (typeof session !== 'string' || session === '' || store.closed) return
  const key = targetKey(target)
  if (memory.shown && memory.shown.key !== key) {
    // A new target: the old rows and note go, and older replies are void.
    memory.shown = undefined
    memory.note = undefined
    markDirty(store)
  }
  memory.seq += 1
  const seq = memory.seq
  memory.newest = seq
  const dir = target.dir ?? store.router.cwd
  const argv = ['greenlift', 'programme', 'launches', target.slug, '--json', '--no-fetch', ...(dir ? ['--dir', dir] : [])]
  const reply = await withinBound(fx, PROGRAMME_BOUND_MS, () =>
    fx.process.run(argv, { ...(store.router.cwd ? { cwd: store.router.cwd } : {}), timeoutMs: PROGRAMME_BOUND_MS }),
  )
  const current = () => !store.closed && memory.newest === seq && programme.session === session
  if (!current()) return
  const now = await fx.clock.now()
  if (!current()) return
  const stale = `launches may be stale · greenlift programme launches ${target.slug}${target.dir ? ` --dir ${target.dir}` : ''}`
  if (reply.kind !== 'ok') {
    memory.note = stale
    markDirty(store)
    return
  }
  const { exitCode, stdout, stderr } = reply.value ?? {}
  if (exitCode === 2 && /unrecognized subcommand|unexpected argument/i.test(String(stderr ?? ''))) {
    memory.isOlder = true
    memory.shown = undefined
    memory.note = OLDER_LAUNCHES_ROW
    markDirty(store)
    return
  }
  const rows = exitCode === 0 ? launchesOf(String(stdout ?? '')) : undefined
  if (!rows) {
    memory.note = stale
    markDirty(store)
    return
  }
  memory.note = undefined
  memory.shown = rows.length > 0 ? { key, slug: target.slug, rows, readAt: now } : undefined
  markDirty(store)
  // A driver that holds no ticket still sees its launches: the pane opens
  // unasked, once per session, as the view's first read opens it.
  if (rows.length > 0 && !programme.opened.has(session)) {
    programme.opened.add(session)
    await openPane(fx, store)
  }
}

