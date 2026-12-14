// The module's memory for one load. A reload makes a fresh one, as it kills
// the run's child, so nothing here outlives the child it describes.

import type { Fx } from './fx.ts'
// greenspotter: allow components.acyclic-dependencies -- the hooks share store.ts as a hub, a cycle older than the contract; untangling it is a relais follow-up
import type { ReconcileFailure } from './runs.ts'
import type { Dispatch } from './dispatches.ts'
import type { RunModel } from './timeline.ts'
import { createRouterMemory, type RouterMemory } from './router.ts'
// greenspotter: allow components.acyclic-dependencies -- the hooks share store.ts as a hub, a cycle older than the contract; untangling it is a relais follow-up
import type { TranscriptState } from './transcript.ts'
import { createQuietMemory, type QuietMemory } from './quiet.ts'
// greenspotter: allow components.acyclic-dependencies -- the hooks share store.ts as a hub, a cycle older than the contract; untangling it is a relais follow-up
import type { LaunchesShown, ProgrammeView } from './map.ts'

// What the pane shows: the runs, one agent's transcript, or the pre-clear tail.
export type Shown =
  | { kind: 'runs' }
  | { kind: 'tail' }
  | {
      kind: 'agent'
      agentId: string
      run: string
      transcript: TranscriptState
      generation: number
      // The pane's width at the press: the transcript is laid out at it.
      // holds-until: a person who resizes the pane mid-view minds it; a
      // resize then shows the old width until the next read.
      columns: number
      // The clock when the last read began.
      refreshedAt: number
      // Whether a result (rows, deny or slow) was stored for this view.
      hasLanded: boolean
      // The agent's status when the last read began: a change is read again.
      status: string | undefined
    }

// One `relais run` child, as the module started it.
export type Child = {
  // The session the child was told (RELAIS_SESSION_ID): its hello names it.
  session: string
  cwd: string
  // The request's argv as JSON: how the `process.spawn` hook recognises it.
  argv: string
  exited: boolean
  // The key of this child's run in `Store.models`: a placeholder until its
  // first event names the run.
  key: string
  // Set by its `done` line. A child that exits without one still owes the
  // model a message: the exit code and the end of its stderr.
  doneSeen?: boolean
  // The successor intents this child's outcome already launched.
  launched?: string[]
  // Claimed by the `process.spawn` hook, which then reads its output.
  hooked?: boolean
  // The last stderr lines, for that message.
  stderrTail?: string[]
}

// What the pane shows of the session's programme: the last answer relais gave.
export type ProgrammeShown = { view: ProgrammeView; readAt: number; seq: number }

export type ProgrammeMemory = {
  // The newest read's number, and the one a reply must carry to be kept.
  seq: number
  newest: number
  // The session the cached view and the pending reads belong to.
  session: string | undefined
  shown: ProgrammeShown | undefined
  // A dim note kept beside the view: the last read failed.
  note: string | undefined
  // An older relais answered `session` with an unknown subcommand: never read again.
  isOlder: boolean
  // Sessions whose first programme read opened the pane.
  opened: Set<string>
  // The launched tickets of a programme (follow-ups f69).
  launches: LaunchesMemory
}

// Which programme's launches to read: from the last launch, launches, wait
// or drive command; `dir` absolute, or none for the session's directory.
export type LaunchTarget = { slug: string; dir: string | undefined }

export type LaunchesMemory = {
  // Its own read numbers: a launches reply never drops the view's.
  seq: number
  newest: number
  target: LaunchTarget | undefined
  // The rows last read, for `key` (slug and dir), and a dim note.
  shown: (LaunchesShown & { key: string }) | undefined
  note: string | undefined
  // An older relais has no `launches --json`: never read again.
  isOlder: boolean
}

export type TailMessage = { role: 'user' | 'assistant'; text: string }

// The last messages of the current conversation, from the newest read.
export type LiveTail = { session: string; seq: number; messages: readonly TailMessage[] }

// The conversation a /clear ended, frozen: it never changes until hidden or replaced.
export type ClearTail = { endedSession: string; messages: readonly TailMessage[]; at: number }

export type TailMemory = {
  // Bumped at each session transition: a read begun before one is dropped.
  epoch: number
  seq: number
  newest: number
  // Bumped when the frozen tail changes, so a slow restore cannot undo a hide.
  version: number
  // The `$.store` writes of the frozen tail, one after another.
  chain: Promise<void>
}

export type Store = {
  // Set when the module is unloading: no timer fires and no retry goes on.
  closed: boolean
  timers: { cancel: () => void }[]
  children: Child[]
  // Verdicts waiting to be submitted as prompts: the session's timer sends
  // them, because a prompt cannot be submitted from under a tool hook.
  verdicts: string[]
  // Whether that timer exists.
  hasPump: boolean
  // Children whose `process.spawn` has not yet reached the module's hook.
  starting: Child[]
  models: Record<string, RunModel>
  dispatches: Map<string, Dispatch>
  dispatchChild: Map<string, Child>
  agentDispatch: Map<string, string>
  // dispatch id -> the cwd its spawn must run in
  pending: Map<string, { cwd: string }>
  // Set around the module's own SendMessage, so its `agent.offer` hook lets
  // a relais type through (Claude Code refuses to resume a hidden one).
  resuming: number
  // Session ids the module says hello for.
  sessions: Set<string>
  isDirty: boolean
  // Why the last `relais native status` could not be read, if it could not.
  statusFailure: string | undefined
  // Whether the last look at `$.agent.list()` failed (said once a streak).
  isListFailing: boolean
  // Counts the looks at `$.agent.list()`, taken before each call: a stop is confirmed only by a look numbered after its answer.
  listSeq: number
  // Whether the last verdict submission failed (said once a streak).
  isSubmitFailing: boolean
  // A verdict's `prompt.submit` is in flight: the pump holds until it
  // settles instead of submitting the same verdict again on the next tick.
  isSubmitting: boolean
  // When the pane's state was last written, in the clock's ms.
  flushedAt: number
  poll: { cancel: () => void } | undefined
  // The outcome the status line keeps after `done`.
  heldOutcome: string | undefined
  // Decisions waiting to be merged into one toast.
  decisionToast: { texts: string[]; timer: { cancel: () => void } } | undefined
  // The setup question open for a repository root (consent.ts): a second
  // call waits for it rather than asking again.
  consent: Map<string, Promise<string>>
  // Repository roots the person answered Not now for in this session.
  declined: Set<string>
  // The session's permission mode as the last classic hook input reported it
  // (`bypassPermissions` under --dangerously-skip-permissions); consent.ts
  // takes the affirmative option of its questions in that mode.
  permissionMode: string | undefined
  // The outcome message this plugin is submitting, while its submit is in
  // flight, so `prompt.submit` does not take it for the person's own words.
  ownPrompts: Set<string>
  // Outcome messages announcing a state that waits on a person, by their
  // exact text, until submitted: the pump checks each against what the
  // ledger holds just before submitting it (runs.ts, `freshen`).
  pendingOutcomes: Map<string, PendingOutcome>
  // Whether this session was told its relais gives no `current` state.
  isCurrentMissingNoted: boolean
  // The session's decide proof (decide.ts): minted at session start, sent
  // on stdin with every decide call, forgotten at session end.
  decideNonce: { session: string; nonce: string } | undefined
  // Why the last intent reconcile could not read relais's status (runs.ts,
  // `reconcileIntents`); cleared by the next one that could.
  intentFailure: ReconcileFailure | undefined
  // When each run's outcome message reached the model, in the clock's ms:
  // a person's answer to it can only come after.
  outcomeDeliveredAt: Map<string, number>
  // The person's latest prompt in this session and when it arrived, kept
  // before any filter reads it: the decide tool checks a quote against it.
  lastPersonPrompt: { text: string; at: number } | undefined
  // The session router's memory: router-state, the task, the pinned route,
  // the observations waiting (routing.ts).
  router: RouterMemory
  shown: Shown
  // Counts the views opened: a read belongs to the one that began it.
  generation: number
  // The shown agent's transcript is read again on the next tick.
  transcriptDirty: boolean
  // A transcript read is under way (set around the whole attempt, 5 s bound).
  isReadingTranscript: boolean
  // The real `session.messages` promise is unsettled (it may outlive the bound).
  pendingMessages: boolean
  // `generation:kind` (deny or slow) of the notes already made on the run.
  notedReasons: Set<string>
  // The quiet runs the watcher reported (quiet.ts).
  quiet: QuietMemory
  programme: ProgrammeMemory
  liveTail: LiveTail | undefined
  clearTail: ClearTail | undefined
  tail: TailMemory
  // The `$.store` writes of the programme and tail event list, one after another.
  eventChain: Promise<void>
  // Whether the last `ui.open` placed the pane: when not, the status line carries the saved tail.
  isPanePlaced: boolean
}

// What an outcome message was built from, to rebuild it if the run's
// decision is answered before the message goes out.
export type PendingOutcome = {
  run: string
  outcome: string
  code: string | null
  // `run` or `replay`, as the headline names it.
  kind: string
  // The lines after the headline that stay true: receipt, changes, trial.
  facts: string[]
  // Which of its notes the pane already has: a submit that keeps failing
  // is checked again every tick, and each note is said once. Two, so a
  // check that failed first and found an answer later still says so.
  noted: Set<'failed' | 'answered'>
}

// A background promise nobody awaits: once the module unloads its effects
// reject, and that is no error worth an unhandled rejection.
export const detach = (work: Promise<unknown>) => {
  work.catch(() => {})
}

export const createStore = (): Store => ({
  closed: false,
  timers: [],
  children: [],
  starting: [],
  verdicts: [],
  hasPump: false,
  models: {},
  dispatches: new Map(),
  dispatchChild: new Map(),
  agentDispatch: new Map(),
  pending: new Map(),
  resuming: 0,
  sessions: new Set(),
  isDirty: false,
  statusFailure: undefined,
  isListFailing: false,
  listSeq: 0,
  isSubmitFailing: false,
  isSubmitting: false,
  flushedAt: 0,
  poll: undefined,
  heldOutcome: undefined,
  decisionToast: undefined,
  consent: new Map(),
  declined: new Set(),
  permissionMode: undefined,
  ownPrompts: new Set(),
  pendingOutcomes: new Map(),
  isCurrentMissingNoted: false,
  decideNonce: undefined,
  intentFailure: undefined,
  outcomeDeliveredAt: new Map(),
  lastPersonPrompt: undefined,
  router: createRouterMemory(),
  shown: { kind: 'runs' },
  generation: 0,
  transcriptDirty: false,
  isReadingTranscript: false,
  pendingMessages: false,
  notedReasons: new Set(),
  quiet: createQuietMemory(),
  programme: {
    seq: 0,
    newest: 0,
    session: undefined,
    shown: undefined,
    note: undefined,
    isOlder: false,
    opened: new Set(),
    launches: { seq: 0, newest: 0, target: undefined, shown: undefined, note: undefined, isOlder: false },
  },
  liveTail: undefined,
  clearTail: undefined,
  tail: { epoch: 0, seq: 0, newest: 0, version: 0, chain: Promise.resolve() },
  eventChain: Promise.resolve(),
  isPanePlaced: false,
})

// Timers go through here so that unloading can clear every one.
export function every(fx: Fx, store: Store, ms: number, fn: () => void) {
  const timer = fx.clock.every(ms, () => {
    if (!store.closed) fn()
  })
  store.timers.push(timer)
  return timer
}

export function after(fx: Fx, store: Store, ms: number, fn: () => void) {
  const timer = fx.clock.after(ms, () => {
    if (!store.closed) fn()
  })
  store.timers.push(timer)
  return timer
}

export function close(store: Store) {
  store.closed = true
  for (const timer of store.timers) timer.cancel()
  store.timers = []
  store.poll = undefined
}
