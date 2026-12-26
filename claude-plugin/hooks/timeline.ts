// The timeline model: what a run's event lines add up to. Pure; the stream
// handler folds each line into its run's model, the pane and the status line
// read it.

export const MAX_EVENTS = 200
export const MAX_OUTPUT_LINES = 40
export const MAX_STDERR_LINES = 10
// A step keeps the last lines of what its agent did (one per tool call).
export const MAX_ACTIVITY_LINES = 40
// A line is cut to this before it is stored, whatever width the pane gets.
export const MAX_LINE = 240
export const MAX_FAILURE_WINDOWS = 40
const FAILURE_CONTEXT_LINES = 2
// Failure lines a status reply carries ahead of the tail.
const MAX_FAILURE_OUTPUT_LINES = 30
// When failure lines are trimmed to fit, this share goes to the earliest ones
// (the root cause) and the rest to the latest (the summary).
const ROOT_CAUSE_SHARE = 1 / 3
const FAILURE_LINE = /\bFAIL(ED)?\b|^E\s|^error(\[E\d+\])?:|panicked at|^\s*[×✗]\s/

export type Check = {
  label: string
  argv: string[]
  running: boolean
  exit: number | null | undefined
  durationMs: number | undefined
  output: string[]
  // Whether the last stored output line is still being written.
  isOpen: boolean
  elidedBytes: number
  // When the check's last output event arrived; undefined before the first.
  lastOutputAt: number | undefined
  // Windows around the lines that look like a failure (first and most recent
  // MAX_FAILURE_WINDOWS/2 kept), so a root cause survives the tail.
  failures: FailureWindow[]
  // Context lines still to attach after the latest failure line.
  trailing: number
  // Lines started so far; the open line, if any, is number `lineCount`.
  lineCount: number
  // Whether the open line's text so far ended in a bare carriage return.
  pendingCr: boolean
  // The attempt that ran this check when its pass was carried over to this
  // verification instead of run again (`attempt1`).
  carried?: string
  // The gate ids an `amont run --stamp` passed under `warn`, when that is
  // why it exited 4: a pass despite the status (f167).
  passedUnderWarn?: string[]
}

// Whether a check ended as a failure: a non-zero or missing status, unless
// greenlift counted it a pass because its only unstamped gates passed under
// `warn` (f167). A check still running has no verdict.
export function checkFailed(check: Pick<Check, 'exit' | 'passedUnderWarn'>): boolean {
  const warnPass = check.exit === 4 && check.passedUnderWarn !== undefined && check.passedUnderWarn.length > 0
  return check.exit !== 0 && check.exit !== undefined && !warnPass
}

// A `check_ended` event's `passed_under_warn`, only beside exit 4 and as a
// non-empty array of strings; anything else reads as absent.
function passedUnderWarnOf(exit: unknown, field: unknown): string[] | undefined {
  if (exit !== 4 || !Array.isArray(field) || field.length === 0) return undefined
  return field.every(id => typeof id === 'string') ? (field as string[]) : undefined
}

export type NumberedLine = { no: number; text: string }
export type FailureWindow = NumberedLine[]

export type Step = {
  title: string
  phase: string
  state: 'active' | 'done' | 'fail'
  detail: string
  startedAt: number
  endedAt: number | undefined
  checks: Check[]
  // What the step's agent did, one line a tool call: shown while the step
  // runs no check.
  activity: string[]
}

export type AgentRow = {
  dispatch: string
  kind: string
  attempt: number | null
  model: string
  effort: string | null
  agentId: string | undefined
  // The subagent type of the spawn, once the spawn line named one.
  type: string | undefined
  status: string
}

export type Entry = { at: number; kind: string; text: string }

// `unpriced` is the model the pricing table could not price, when a cost
// event said so.
export type Cost = { booked: number | null; completeness: string; unpriced?: string }

// `answer` is the decision answered after the run stopped: the outcome state
// is then the state the ledger holds now, not the one the run ended as.
export type Answer = { resolution: string; actor: string | null }
export type Outcome = { state: string; receipt: string | null; changed: string; reason?: string; answer?: Answer }

export type RunModel = {
  run: string
  startedAt: number
  endedAt: number | undefined
  phase: string
  attempt: number
  maxAttempts: number | undefined
  steps: Step[]
  agents: AgentRow[]
  decisions: Entry[]
  cost: Cost | undefined
  outcome: Outcome | undefined
  events: Entry[]
  ledger: string | undefined
  // The Claude Code session greenlift bound the run to: its first stderr line
  // says so, which is metadata, not an error.
  session: string | undefined
  // Whether the run belongs to another Claude Code session: it is in memory
  // because it was asked for by id, and the pane and the list leave it out.
  foreign: boolean
  // The hint for a live run that has been silent a while ("no events for
  // 12m"): plain text, a hint and not a verdict.
  stalled: string | undefined
  // What the run waits on right now, as text: a heartbeat's "alive, no
  // progress for 14m", a queue for a slot or the disk, a resource limit.
  // Cleared when the wait ends.
  wait: string | undefined
  // What the next worker attempt is, after a `repairing`/`escalating`
  // transition: its step is titled by it.
  retry: 'repair' | 'escalation' | undefined
  // The revision of the last `greenlift native status` applied: the last
  // `seq` that status had read. A status no newer than this is stale.
  revision: number | undefined
}

export const emptyRun = (run: string, startedAt: number): RunModel => ({
  run,
  startedAt,
  endedAt: undefined,
  phase: '',
  attempt: 0,
  maxAttempts: undefined,
  steps: [],
  agents: [],
  decisions: [],
  cost: undefined,
  outcome: undefined,
  events: [],
  ledger: undefined,
  session: undefined,
  foreign: false,
  stalled: undefined,
  wait: undefined,
  retry: undefined,
  revision: undefined,
})

const FAILED_STATES = ['failed', 'blocked', 'cancelled', 'interrupted', 'budget_exhausted']
const isFailing = (state: string) => FAILED_STATES.includes(state)

export const isLive = (m: RunModel) => m.outcome === undefined

// The states whose outcome message asks a person for something, as the
// `done` line spells them (`State::awaits_a_person` in greenlift).
const AWAITS_STATES = new Set(['needs_decision', 'needs_review', 'interrupted'])
export const awaitsState = (state: string) => AWAITS_STATES.has(state)
export const awaitsAPerson = (m: RunModel) => m.outcome !== undefined && awaitsState(m.outcome.state)

// An OSC sequence (a terminal hyperlink or title): ESC ] ... BEL, or ending in ESC \.
// Built from character codes so the source holds no control-character literal.
const ESC = String.fromCharCode(27)
const BEL = String.fromCharCode(7)
const OSC_SEQUENCE = new RegExp(`${ESC}\\][^${BEL}${ESC}]*(?:${BEL}|${ESC}\\\\)`, 'g')

// Escape sequences and control characters out; tabs become two spaces.
export function cleanLine(line: string): string {
  return line
    .replace(OSC_SEQUENCE, '')
    // eslint-disable-next-line no-control-regex
    .replace(/\u001b\[[0-9;?]*[ -/]*[@-~]/g, '')
    // eslint-disable-next-line no-control-regex
    .replace(/[\u0000-\u0008\u000b-\u001f\u007f]/g, '')
    .replace(/\t/g, '  ')
}

// Cleaned and cut: a stored line is never wider than `width`.
export function cutLineTo(line: string, width: number): string {
  const clean = cleanLine(line)
  return clean.length > width ? clean.slice(0, width - 1) + '…' : clean
}

// Cut at MAX_LINE. One argument on purpose: callers pass it to `.map`, which would hand it an index.
export function cutLine(line: string): string {
  return cutLineTo(line, MAX_LINE)
}

// Records a finished line (number `no`, stored text `text`) in the failure
// windows: a matching line opens a window with its leading context, a line
// within the trailing count joins the latest window.
function recordLine(check: Check, no: number, text: string): Check {
  if (FAILURE_LINE.test(text)) {
    const before = check.output
      .slice(0, Math.max(0, check.output.length - 1))
      .map((previous, i, earlier) => ({ no: no - (earlier.length - i), text: previous }))
      .slice(-FAILURE_CONTEXT_LINES)
    const failures = [...check.failures, [...before, { no, text }]]
    if (failures.length > MAX_FAILURE_WINDOWS) failures.splice(MAX_FAILURE_WINDOWS / 2, 1)
    return { ...check, failures, trailing: FAILURE_CONTEXT_LINES }
  }
  if (check.trailing > 0 && check.failures.length > 0) {
    const failures = [...check.failures]
    failures[failures.length - 1] = [...failures[failures.length - 1], { no, text }]
    return { ...check, failures, trailing: check.trailing - 1 }
  }
  return check
}

// The output lines of `text` appended to a check's tail, which keeps only
// the last MAX_OUTPUT_LINES, and to its failure windows.
export function appendOutput(check: Check, text: string): Check {
  // An empty chunk is no output: it must not close the line still being written.
  if (text === '') return check
  const pieces = text.split('\n')
  const endsLine = pieces[pieces.length - 1] === ''
  if (endsLine) pieces.pop()
  let state: Check = { ...check, output: [...check.output] }
  pieces.forEach((piece, i) => {
    const terminated = i < pieces.length - 1 || endsLine
    const continues = i === 0 && state.isOpen && state.output.length > 0
    let raw = continues
      ? state.output[state.output.length - 1] + (state.pendingCr ? '\r' : '') + piece
      : piece
    if (!continues) state = { ...state, lineCount: state.lineCount + 1 }
    let pendingCr = false
    if (raw.endsWith('\r')) {
      raw = raw.slice(0, -1)
      pendingCr = !terminated
    }
    const stored = cutLine(raw.slice(raw.lastIndexOf('\r') + 1))
    if (continues) state.output[state.output.length - 1] = stored
    else state.output.push(stored)
    state = { ...state, pendingCr, isOpen: !terminated }
    if (terminated) state = recordLine(state, state.lineCount, stored)
  })
  if (pieces.length === 0 && endsLine && state.isOpen) {
    state = recordLine({ ...state, isOpen: false }, state.lineCount, state.output[state.output.length - 1])
  }
  return { ...state, output: state.output.slice(-MAX_OUTPUT_LINES) }
}

// A heartbeat whose progress is older than this reads as "no progress".
export const NO_PROGRESS_AFTER_MS = 5 * 60_000

const SIGNAL_NAMES: Record<string, string> = {
  log_bytes: 'log output',
  worker_event: 'worker activity',
  cpu: 'cpu time',
}

// What one `heartbeat` event says, as text: the runner is alive (its timer
// thread spoke at `alive_at`); whether the wait is moving is `progress_at`.
export function heartbeatText(event: any): string {
  const alive = Date.parse(event.alive_at)
  const progress = Date.parse(event.progress_at)
  const signal = typeof event.signal === 'string' ? (SIGNAL_NAMES[event.signal] ?? event.signal) : undefined
  if (Number.isNaN(alive) || Number.isNaN(progress)) return 'alive'
  const idle = Math.max(0, alive - progress)
  if (idle >= NO_PROGRESS_AFTER_MS) {
    const last = signal ? ` (last ${signal})` : ''
    return `alive, no progress for ${Math.floor(idle / 60_000)}m${last}`
  }
  return signal ? `alive, progressing (${signal})` : 'alive, waiting'
}

const minutesOrSeconds = (s: number): string => (s >= 120 ? `${Math.floor(s / 60)}m` : `${s}s`)

const gib = (bytes: number): string => `${(bytes / 2 ** 30).toFixed(1)} GiB`

const pushEntry = (list: Entry[], entry: Entry): Entry[] => [...list, entry].slice(-MAX_EVENTS)

function titleOfState(state: string, attempt: number): string {
  switch (state) {
    case 'prepared':
      return 'preflight'
    case 'running':
      return `attempt ${attempt || 1}`
    case 'verifying':
      return 'verification'
    case 'repairing':
      return 'repair'
    case 'escalating':
      return 'escalation'
    default:
      return state.replace(/_/g, ' ')
  }
}

const lastStep = (m: RunModel): Step | undefined => m.steps[m.steps.length - 1]

const replaceLast = (steps: Step[], step: Step): Step[] => [...steps.slice(0, -1), step]

function closeStep(m: RunModel, at: number, state: 'done' | 'fail'): RunModel {
  const step = lastStep(m)
  if (!step || step.state !== 'active') return m
  // A verification whose check failed is a failed step, whatever comes
  // next (a repair, an escalation); a red baseline is expected and is not.
  const anyFailed = step.phase === 'verifying' && step.checks.some(checkFailed)
  return { ...m, steps: replaceLast(m.steps, { ...step, state: anyFailed ? 'fail' : state, endedAt: at }) }
}

function openStep(m: RunModel, title: string, phase: string, at: number): RunModel {
  const step: Step = {
    title,
    phase,
    state: 'active',
    detail: '',
    startedAt: at,
    endedAt: undefined,
    checks: [],
    activity: [],
  }
  return { ...m, steps: [...m.steps, step] }
}

function mapLast(m: RunModel, fn: (s: Step) => Step): RunModel {
  const step = lastStep(m)
  return step ? { ...m, steps: replaceLast(m.steps, fn(step)) } : m
}

function lastIndexOfLabel(checks: Check[], label: string): number {
  for (let i = checks.length - 1; i >= 0; i--) if (checks[i].label === label) return i
  return -1
}

function mapCheck(m: RunModel, label: string, fn: (c: Check) => Check): RunModel {
  return mapLast(m, s => ({
    ...s,
    checks: s.checks.map((c, i) => (c.label === label && i === lastIndexOfLabel(s.checks, label) ? fn(c) : c)),
  }))
}

const maxAttemptsOf = (detail: any): number | undefined => {
  const value = detail?.max_attempts ?? detail?.attempts?.max ?? detail?.budget?.max_attempts
  return typeof value === 'number' ? value : undefined
}

const agentStatusOf = (outcome: string) =>
  outcome === 'completed' || outcome === 'ok' || outcome === 'exit 0' ? 'completed' : outcome

export const MAX_DETAIL_CHARS = 60

// A detail as the pane shows it: one line, control characters escaped, cut to
// 60 code points with the last one `…`.
export function shownDetail(detail: string): string {
  const oneLine = detail
    .replace(/\s+/g, ' ')
    .trim()
    .replace(/[\u0000-\u001f\u007f]/g, c => `\\x${c.charCodeAt(0).toString(16).padStart(2, '0')}`)
  const points = [...oneLine]
  return points.length <= MAX_DETAIL_CHARS ? oneLine : `${points.slice(0, MAX_DETAIL_CHARS - 1).join('')}…`
}

// One event line (`{greenlift:'event', run, at, event}`) folded into the model.
export function applyEvent(model: RunModel, event: any, at: number): RunModel {
  let m = model
  switch (event.kind) {
    case 'phase': {
      const attempt = m.attempt
      m = closeStep(m, at, isFailing(event.state) ? 'fail' : 'done')
      m = { ...m, phase: event.state, maxAttempts: maxAttemptsOf(event.detail) ?? m.maxAttempts }
      const isTerminal = m.outcome !== undefined
      // A repair or an escalation is the next attempt's kind, not a step:
      // the decision row says why, the next attempt's title says what.
      if (event.state === 'repairing' || event.state === 'escalating') {
        m = { ...m, retry: event.state === 'repairing' ? 'repair' : 'escalation' }
      } else if (!isTerminal && !FINAL_STATES.includes(event.state)) {
        m = openStep(m, titleOfState(event.state, attempt + 1), event.state, at)
        m = mapLast(m, s => ({ ...s, detail: event.reason ?? '' }))
      }
      return withEntry(m, at, 'phase', `${event.state}${event.reason ? ` · ${event.reason}` : ''}`)
    }
    case 'step': {
      // A step that is not a transition (preflight, baseline, the task
      // worktree, review, receipt); the same name again updates its detail.
      const current = lastStep(m)
      m = { ...m, maxAttempts: typeof event.max_attempts === 'number' ? event.max_attempts : m.maxAttempts }
      if (current && current.state === 'active' && current.title === event.name) {
        m = mapLast(m, s => ({ ...s, detail: event.detail ? shownDetail(String(event.detail)) : s.detail }))
      } else {
        m = closeStep(m, at, 'done')
        m = openStep(m, event.name, m.phase, at)
        m = mapLast(m, s => ({ ...s, detail: shownDetail(String(event.detail ?? '')) }))
      }
      return withEntry(m, at, 'step', `${event.name}${event.detail ? ` · ${event.detail}` : ''}`)
    }
    case 'dispatch_started': {
      const attempt = typeof event.attempt === 'number' ? event.attempt : m.attempt
      const row: AgentRow = {
        dispatch: event.dispatch,
        kind: event.agent_kind,
        attempt: event.attempt ?? null,
        model: event.model,
        effort: event.effort ?? null,
        agentId: undefined,
        type: undefined,
        status: 'running',
      }
      const route = `${event.model}${event.effort ? `@${event.effort}` : ''}`
      m = { ...m, attempt, agents: [...m.agents, row], maxAttempts: maxAttemptsOf(event) ?? m.maxAttempts }
      if (event.agent_kind === 'worker') {
        const kind = m.retry ?? 'worker'
        m = mapLast(m, s => ({ ...s, title: `attempt ${attempt} · ${kind}`, detail: route }))
        m = { ...m, retry: undefined }
      } else {
        m = mapLast(m, s => ({ ...s, detail: `${event.agent_kind} · ${route}` }))
      }
      return withEntry(m, at, 'dispatch', `${event.agent_kind} ${route}`)
    }
    case 'dispatch_ended': {
      const status = agentStatusOf(event.outcome)
      const agentId = typeof event.agent === 'string' ? event.agent : undefined
      m = {
        ...m,
        agents: m.agents.map(a =>
          a.dispatch === event.dispatch ? { ...a, status, agentId: a.agentId ?? agentId } : a,
        ),
      }
      return withEntry(m, at, 'dispatch', `ended · ${event.outcome}`)
    }
    case 'cost': {
      const prior = m.cost
      const booked =
        event.booked === null || event.booked === undefined || (prior && prior.booked === null)
          ? null
          : (prior?.booked ?? 0) + event.booked
      const completeness = worseCompleteness(prior?.completeness, event.completeness)
      const unpriced = unpricedModel(event.unpriced_reason) ?? prior?.unpriced
      const cost: Cost = { booked, completeness, ...(unpriced ? { unpriced } : {}) }
      return withEntry({ ...m, cost }, at, 'cost', formatCost(cost))
    }
    case 'check_started': {
      const check: Check = {
        label: event.label,
        argv: event.argv ?? [],
        running: true,
        exit: undefined,
        durationMs: undefined,
        output: [],
        isOpen: false,
        elidedBytes: 0,
        lastOutputAt: undefined,
        failures: [],
        trailing: 0,
        lineCount: 0,
        pendingCr: false,
      }
      m = { ...m, wait: undefined }
      m = mapLast(m, s => ({ ...s, checks: [...s.checks, check], detail: (event.argv ?? []).join(' ') }))
      return withEntry(m, at, 'check', `start · ${event.label}`)
    }
    case 'check_carried': {
      // A carried pass belongs to the verification still open; one that
      // arrives with no such step has nothing to join and never reopens a
      // closed step.
      const step = lastStep(m)
      if (!step || step.state !== 'active' || step.phase !== 'verifying') return m
      // An event with no label or no source attempt names nothing: it is
      // dropped, so a carried check always has both.
      if (typeof event.label !== 'string' || typeof event.from !== 'string') return m
      const check: Check = {
        label: event.label,
        argv: [],
        running: false,
        exit: 0,
        durationMs: undefined,
        output: [],
        isOpen: false,
        elidedBytes: 0,
        lastOutputAt: undefined,
        failures: [],
        trailing: 0,
        lineCount: 0,
        pendingCr: false,
        carried: event.from,
      }
      m = mapLast(m, s => ({ ...s, checks: [...s.checks, check] }))
      return withEntry(m, at, 'check', `carried · ${event.label} · from ${event.from}`)
    }
    case 'output': {
      const elided = typeof event.elided_bytes === 'number' ? event.elided_bytes : 0
      return mapCheck(m, event.label, c => ({
        ...appendOutput(c, event.text ?? ''),
        elidedBytes: Math.max(c.elidedBytes, elided),
        lastOutputAt: at,
      }))
    }
    case 'check_ended': {
      m = { ...m, wait: undefined }
      const passedUnderWarn = passedUnderWarnOf(event.exit, event.passed_under_warn)
      m = mapCheck(m, event.label, c => ({
        ...c,
        running: false,
        exit: event.exit,
        durationMs: event.duration_ms,
        ...(passedUnderWarn ? { passedUnderWarn } : {}),
      }))
      const warned = passedUnderWarn ? ` · passed under warn: ${passedUnderWarn.join(', ')}` : ''
      const failed = checkFailed({ exit: event.exit, passedUnderWarn })
      return withEntry(m, at, 'check', `${failed ? 'FAIL ' : ''}${event.label} · exit ${event.exit ?? 'none'}${warned}`)
    }
    case 'decision': {
      // The rules a prompt gave as one line each (ADR-0066) are a record for
      // the audit, not news: a dozen rule ids on every attempt would bury the
      // decisions a person reads the timeline for.
      if (event.what === 'guidance_index') return m
      const entry = { at, kind: 'decision', text: `${event.what} · ${event.reason}` }
      return withEntry({ ...m, decisions: pushEntry(m.decisions, entry) }, at, 'decision', entry.text)
    }
    case 'heartbeat': {
      const text = heartbeatText(event)
      m = { ...m, wait: text }
      // Only a stale wait is worth a row of its own; a healthy minute is not news.
      return text.includes('no progress') ? withEntry(m, at, 'heartbeat', text) : m
    }
    case 'waiting_for_slot': {
      if (event.class === 'coordinator_unreachable') {
        const text = `coordinator unreachable, retrying · ${minutesOrSeconds(Number(event.waited_s) || 0)}`
        return withEntry({ ...m, wait: text }, at, 'waiting', text)
      }
      const where = event.class === 'host_slot' ? 'a host slot' : `a ${String(event.class ?? 'heavy').replace(/_/g, ' ')} slot`
      const place = typeof event.position === 'number' && event.position > 0 ? `, position ${event.position}` : ''
      const behind = typeof event.behind === 'string' && event.behind ? ` behind ${event.behind}` : ''
      const text = `waiting for ${where}${place}${behind} · ${minutesOrSeconds(Number(event.waited_s) || 0)}`
      return withEntry({ ...m, wait: text }, at, 'waiting', text)
    }
    case 'waiting_for_disk': {
      const text = `waiting for disk · ${gib(Number(event.available) || 0)} free of ${gib(Number(event.floor) || 0)} floor on ${event.volume ?? 'the volume'}`
      return withEntry({ ...m, wait: text }, at, 'waiting', text)
    }
    case 'flaky': {
      const text = `flaky · ${event.label} passed after ${event.attempts} attempts`
      return withEntry(m, at, 'flaky', text)
    }
    case 'resource_exhausted': {
      const detail = event.detail ?? event.reason
      const text = `resource exhausted${event.label ? ` · ${event.label}` : ''}${detail ? ` · ${typeof detail === 'string' ? detail : JSON.stringify(detail)}` : ''}`
      return withEntry({ ...m, wait: undefined }, at, 'resource_exhausted', text)
    }
    case 'environment_warning':
      return withEntry(m, at, 'warning', `warning · ${event.what ?? 'environment'} · ${event.detail ?? ''}`)
    case 'outcome': {
      m = closeStep(m, at, isFailing(event.state) ? 'fail' : 'done')
      const changed = changedText(event.summary)
      m = {
        ...m,
        phase: event.state,
        endedAt: at,
        stalled: undefined,
        wait: undefined,
        outcome: {
          state: event.state,
          receipt: event.receipt ?? null,
          changed,
          ...(typeof event.reason === 'string' && event.reason ? { reason: event.reason } : {}),
        },
      }
      return withEntry(m, at, 'outcome', `${event.state}${changed ? ` · ${changed}` : ''}${event.receipt ? ` · ${event.receipt}` : ''}`)
    }
    case 'stderr':
      return withEntry(m, at, 'stderr', event.text ?? '')
    case 'session':
      return { ...m, session: event.id }
    case 'activity':
      // Only a running step's agent is shown working.
      return lastStep(m)?.state === 'active'
        ? mapLast(m, s => ({ ...s, activity: [...s.activity, cutLine(event.text ?? '')].slice(-MAX_ACTIVITY_LINES) }))
        : m
    default:
      return m
  }
}

// States where the run is over: the `outcome` event follows and names them.
const FINAL_STATES = ['accepted', 'accepted_by_person', 'needs_review', 'needs_decision', ...FAILED_STATES]

const withEntry = (m: RunModel, at: number, kind: string, text: string): RunModel => ({
  ...m,
  events: pushEntry(m.events, { at, kind, text: cutLine(text) }),
})

// The model an `unpriced_reason` sentence names ("<model> has no
// [[pricing.models]] entry", "<model>'s price has no …"): its
// first word. Control characters are stripped and the name capped at 40.
export function unpricedModel(reason: unknown): string | undefined {
  if (typeof reason !== 'string') return undefined
  // eslint-disable-next-line no-control-regex
  const clean = reason.replace(/\u001b\[[0-9;?]*[ -/]*[@-~]/g, '').replace(/[\u0000-\u001f\u007f]/g, '')
  const word = /^\s*(\S+)/.exec(clean)?.[1]?.replace(/'s$/, '')
  return word ? word.slice(0, 40) : undefined
}

const ORDER = ['actual', 'estimated', 'incomplete_lower_bound', 'unknown']
function worseCompleteness(a: string | undefined, b: string): string {
  if (a === undefined) return b
  return ORDER.indexOf(a) >= ORDER.indexOf(b) ? a : b
}

export const isoMs = (at: unknown, fallback: number): number => {
  const t = typeof at === 'string' ? Date.parse(at) : NaN
  return Number.isNaN(t) ? fallback : t
}

// Folds one protocol line into the models, creating the run's on first sight.
export function applyLine(
  models: Record<string, RunModel>,
  line: { run?: string; at?: string; seq?: number; event?: unknown },
  now: number,
): Record<string, RunModel> {
  if (typeof line.run !== 'string' || typeof line.event !== 'object' || line.event === null) return models
  const at = isoMs(line.at, now)
  const model = models[line.run] ?? emptyRun(line.run, at)
  // A cost the applied status had already read is in the ledger total it
  // put in place: adding it again would count it twice.
  if (
    (line.event as any).kind === 'cost' &&
    typeof line.seq === 'number' &&
    model.revision !== undefined &&
    line.seq <= model.revision
  ) {
    return models
  }
  return { ...models, [line.run]: applyEvent(model, line.event, at) }
}

export function mmss(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000))
  const minutes = Math.floor(total / 60)
  const seconds = String(total % 60).padStart(2, '0')
  return `${minutes}:${seconds}`
}

export function elapsedOf(m: RunModel, now: number): number {
  return (m.endedAt ?? now) - m.startedAt
}

// Micro-USD as the pane shows it: cents under a dollar, dollars above.
export function formatCost(cost: Cost | undefined): string {
  if (cost?.unpriced && (cost.booked === null || cost.completeness === 'unknown')) {
    return `unpriced (${cost.unpriced})`
  }
  if (!cost || cost.booked === null || cost.completeness === 'unknown') return 'unknown'
  const dollars = cost.booked / 1_000_000
  const tag = cost.completeness === 'actual' ? '' : cost.completeness === 'estimated' ? ' est' : ' ≥'
  return dollars < 1 ? `¢${(dollars * 100).toFixed(2)}${tag}` : `$${dollars.toFixed(2)}${tag}`
}

export const shortId = (id: string): string =>
  id.length > 10 ? `${id.slice(0, 4)}…${id.slice(-4)}` : id

export function attemptText(m: RunModel): string {
  if (m.attempt === 0) return ''
  return m.maxAttempts ? `attempt ${m.attempt}/${m.maxAttempts}` : `attempt ${m.attempt}`
}

// The output a status reply and the transcript carry: the latest step's
// running or last check, else what its agent did; else an earlier step's.
export function latestOutput(m: RunModel, limit: number): string[] {
  for (let i = m.steps.length - 1; i >= 0; i--) {
    const step = m.steps[i]
    const lines = stepOutput(step)
    if (lines.length === 0) continue
    const check = lastRanCheck(step)
    return check ? failureFirst(check, limit) : lines.slice(-limit)
  }
  return []
}

const ELLIPSIS = '…'

// Numbered lines in order, an ellipsis wherever numbers skip.
function renderWindows(lines: NumberedLine[]): string[] {
  const rendered: string[] = []
  lines.forEach((line, i) => {
    if (i > 0 && line.no !== lines[i - 1].no + 1) rendered.push(ELLIPSIS)
    rendered.push(line.text)
  })
  return rendered
}

// The failure lines (at most MAX_FAILURE_OUTPUT_LINES, first and most recent
// kept) followed by the tail, `limit` lines in all; the plain tail when the
// check has no failure lines.
function failureFirst(check: Check, limit: number): string[] {
  const tail = check.output
  const settled = check.isOpen && tail.length > 0
    ? recordLine({ ...check, isOpen: false }, check.lineCount, tail[tail.length - 1])
    : check
  const byNumber = new Map<number, NumberedLine>()
  for (const window of settled.failures) for (const line of window) byNumber.set(line.no, line)
  const all = [...byNumber.values()].sort((a, b) => a.no - b.no)
  if (all.length === 0) return tail.slice(-limit)
  let failures = all
  const failureCap = Math.min(MAX_FAILURE_OUTPUT_LINES, limit)
  for (let keep = failures.length; keep > 0 && renderWindows(failures).length > failureCap; keep--) {
    const head = Math.floor(keep * ROOT_CAUSE_SHARE)
    failures = all.slice(0, head).concat(all.slice(all.length - (keep - head)))
  }
  const failureNumbers = new Set(failures.map(line => line.no))
  const tailLines = tail.map((text, i) => ({ no: check.lineCount - (tail.length - 1 - i), text }))
  let chosen = failures
  for (let i = tailLines.length - 1; i >= 0; i--) {
    if (failureNumbers.has(tailLines[i].no)) continue
    const candidate = [...chosen, tailLines[i]].sort((a, b) => a.no - b.no)
    if (renderWindows(candidate).length > limit) break
    chosen = candidate
  }
  return renderWindows(chosen)
}

// The last check that ran in this step: a carried pass ran nothing here, so
// the output of what just failed is not its empty one.
function lastRanCheck(step: Step): Check | undefined {
  for (let i = step.checks.length - 1; i >= 0; i--) {
    if (step.checks[i].carried === undefined) return step.checks[i]
  }
  return undefined
}

// A step's own lines: the output of the last check that ran in it, else its
// agent's activity (a step with no check, or only carried ones).
export function stepOutput(step: Step): string[] {
  return lastRanCheck(step)?.output ?? step.activity
}

// What a run's candidate changed, from greenlift's summary object
// `{files_changed, insertions, deletions}`: `1 file, +3 -1`, or nothing.
export function changedText(summary: unknown): string {
  if (typeof summary !== 'object' || summary === null) return ''
  const { files_changed: files, insertions, deletions } = summary as Record<string, unknown>
  if (typeof files !== 'number') return ''
  const plus = typeof insertions === 'number' ? insertions : 0
  const minus = typeof deletions === 'number' ? deletions : 0
  return `${files} file${files === 1 ? '' : 's'}, +${plus} -${minus}`
}

// An outcome as one line: the state, what changed, the receipt.
export function outcomeText(outcome: Outcome): string {
  const changed = outcome.changed ? ` · ${outcome.changed}` : ''
  const receipt = outcome.receipt ? ` · receipt ${outcome.receipt}` : ''
  const answer = outcome.answer
    ? ` (decided: ${outcome.answer.resolution}${outcome.answer.actor ? ` by ${outcome.answer.actor}` : ''})`
    : ''
  return `${outcome.state}${answer}${changed}${receipt}`
}

// The status line: the live runs, or the outcome kept after `done`.
export function statusLine(
  models: Record<string, RunModel>,
  now: number,
  heldOutcome: string | undefined,
): string | undefined {
  const live = Object.values(models).filter(m => isLive(m) && !m.foreign)
  // Claude Code draws the line under the plugin's name, so it does not repeat it.
  if (live.length === 0) return heldOutcome ? `${heldOutcome} · /greenlift-status` : undefined
  const latest = live[live.length - 1]
  const count = live.length === 1 ? '1 run' : `${live.length} runs`
  const parts = [count, latest.phase || 'starting', attemptText(latest), mmss(elapsedOf(latest, now))]
  return `${parts.filter(Boolean).join(' · ')} · /greenlift-status`
}

// The same timeline as text, for the transcript and the `status` tool.
export function timelineText(m: RunModel, now: number): string[] {
  const head = [`greenlift run ${m.run}`, m.phase || 'starting', attemptText(m), mmss(elapsedOf(m, now))]
  const lines = [head.filter(Boolean).join(' · ')]
  for (const step of m.steps) {
    const mark = step.state === 'done' ? '✓' : step.state === 'fail' ? 'FAIL' : '▸'
    const span = step.endedAt ? ` · ${mmss(step.endedAt - step.startedAt)}` : ''
    lines.push(`${mark} ${step.title}${step.detail ? ` · ${step.detail}` : ''}${span}`)
  }
  for (const d of m.decisions) lines.push(`decision · ${d.text}`)
  lines.push(`cost ${formatCost(m.cost)}`)
  if (m.wait && isLive(m)) lines.push(m.wait)
  if (m.stalled && isLive(m)) lines.push(m.stalled)
  if (m.outcome) lines.push(`outcome ${outcomeText(m.outcome)}`)
  if (m.outcome?.reason) lines.push(m.outcome.reason)
  return lines
}

// What the `status` tool returns: phases, decisions, cost and the outcome,
// and the last 40 output lines of a run only when asked. Those lines are
// mostly a check's own log: four status calls in one session carried
// about 12K tokens of `cargo test` lines nobody read (2026-10-10).
export function statusReply(m: RunModel, now: number, opts: { output?: boolean } = {}) {
  return {
    run: m.run,
    phase: m.phase,
    attempt: m.attempt,
    ...(m.maxAttempts != null ? { maxAttempts: m.maxAttempts } : {}),
    elapsed_s: Math.round(elapsedOf(m, now) / 1000),
    // "<state>: <title> · <detail> · <secs>s", empty parts dropped. The state leads, because
    // titles and details already contain ' · ' and could not be told from it.
    phases: m.steps.map(s =>
      `${s.state}: ${[s.title, s.detail, s.endedAt ? `${Math.round((s.endedAt - s.startedAt) / 1000)}s` : ''].filter(Boolean).join(' · ')}`,
    ),
    decisions: m.decisions.map(d => d.text),
    cost: formatCost(m.cost),
    outcome: m.outcome ?? null,
    ...(m.stalled && isLive(m) ? { stalled: m.stalled } : {}),
    ...(m.wait && isLive(m) ? { waiting: m.wait } : {}),
    ...(m.foreign ? { session: m.session, foreign: true } : {}),
    ...(opts.output ? { output: latestOutput(m, MAX_OUTPUT_LINES) } : {}),
    // greenlift's own human lines and the plugin's failures, the latest few.
    stderr: m.events.filter(e => e.kind === 'stderr').slice(-MAX_STDERR_LINES).map(e => e.text),
  }
}

const SUMMARY_TEXT_MAX = 120
const short = (text: string) => (text.length > SUMMARY_TEXT_MAX ? `${text.slice(0, SUMMARY_TEXT_MAX - 1)}…` : text)

// One run as the bounded list shows it: identity, progress, cost, the
// outcome's state alone, and the hints that say it needs a look.
export function statusSummaryEntry(m: RunModel) {
  return {
    run: m.run,
    phase: m.phase,
    attempt: m.attempt,
    cost: formatCost(m.cost),
    outcome: m.outcome?.state ?? null,
    ...(m.stalled && isLive(m) ? { stalled: short(m.stalled) } : {}),
    ...(m.wait && isLive(m) ? { waiting: short(m.wait) } : {}),
    ...(m.foreign ? { foreign: true } : {}),
  }
}

// The hint a live run's `current` gives when it has been silent a while.
export function stalledHint(current: any): string | undefined {
  if (current?.stalled !== true) return undefined
  const seconds = current.silent_seconds
  return typeof seconds === 'number' ? `no events for ${Math.floor(seconds / 60)}m` : 'no events for a while'
}

// One timeline (what `native status --run` prints, or one entry of
// `--session`'s `runs`) folded into `models`: its events as the stream's
// would be, then what the ledger's `current` adds. A terminal
// `current.state` with no outcome event among the events is an outcome:
// the driver died or was reaped without writing one.
function rebuildOne(models: Record<string, RunModel>, timeline: any, now: number): Record<string, RunModel> {
  const lines = Array.isArray(timeline?.events) ? timeline.events : []
  let out = models
  for (const line of lines) {
    const run = line.run ?? timeline.run
    out = applyLine(out, { run, at: line.at, seq: line.seq, event: line.event ?? line }, now)
  }
  const run = typeof timeline?.run === 'string' ? timeline.run : undefined
  if (run && out[run]) out = { ...out, [run]: reconcileStatus(out[run], timeline) }
  const current = timeline?.current
  if (!run || !current || typeof current !== 'object') return out
  let model = out[run] ?? emptyRun(run, now)
  if (typeof current.session === 'string' && current.session) model = { ...model, session: current.session }
  if (isLive(model) && typeof current.state === 'string' && FINAL_STATES.includes(current.state)) {
    model = applyEvent(model, { kind: 'outcome', state: current.state, receipt: null, reason: current.reason }, now)
  } else if (isLive(model)) {
    model = { ...model, stalled: stalledHint(current) }
  }
  model = answeredModel(model, current)
  return { ...out, [run]: model }
}

// A run whose decision was answered after it stopped: the ledger's state
// replaces the outcome's, and the answer is kept beside it.
function answeredModel(model: RunModel, current: any): RunModel {
  const decision = current.decision
  if (!model.outcome || typeof current.state !== 'string' || current.state === model.outcome.state) return model
  if (!decision || typeof decision.resolution !== 'string') return model
  const actor = typeof decision.actor === 'string' ? decision.actor : null
  const answer: Answer = { resolution: decision.resolution, actor }
  return { ...model, phase: current.state, outcome: { ...model.outcome, state: current.state, answer } }
}

// What a `greenlift native status` reply says about the cost, applied to the
// model: the ledger's total REPLACES the cost, never adds to it, so events
// replayed or a reconnect converge to the ledger. Only a reply whose
// revision (the last `seq` it read) is newer than the model's is applied;
// an older one, or one with no revision or total, leaves the model as it is.
export function reconcileStatus(model: RunModel, timeline: any): RunModel {
  const revision = timeline?.revision
  const total = timeline?.current?.cost_total
  if (typeof revision !== 'number' || typeof total?.completeness !== 'string') return model
  if (model.revision !== undefined && revision <= model.revision) return model
  const booked = total.completeness === 'unknown' || typeof total.micros !== 'number' ? null : total.micros
  const cost: Cost = { booked, completeness: total.completeness, ...(model.cost?.unpriced ? { unpriced: model.cost.unpriced } : {}) }
  return { ...model, cost, revision }
}

// Runs rebuilt from `greenlift native status`: one timeline object (`--run`),
// or `{runs: [timeline…]}` (`--session`).
export function rebuildRuns(timeline: unknown, now: number): Record<string, RunModel> {
  const entries = Array.isArray((timeline as any)?.runs) ? (timeline as any).runs : [timeline]
  let models: Record<string, RunModel> = {}
  for (const entry of entries) models = rebuildOne(models, entry, now)
  return models
}
