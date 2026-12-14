// What the person sees: the pane, the status line and the toasts. One
// writer: the stream handler keeps the models in module memory and `flush`
// writes them to the pane's state once per tick; the `ui.render` hook only reads.

import type { Fx } from './fx.ts'
// greenspotter: allow components.acyclic-dependencies -- the hooks share store.ts as a hub, a cycle older than the contract; untangling it is a relais follow-up
import { after, type Store } from './store.ts'
// greenspotter: allow components.acyclic-dependencies -- the hooks share store.ts as a hub, a cycle older than the contract; untangling it is a relais follow-up
import { paneTree } from './pane.ts'
// greenspotter: allow components.acyclic-dependencies -- the hooks share store.ts as a hub, a cycle older than the contract; untangling it is a relais follow-up
import { recordEvent } from './events.ts'
import { drawnQuiet, hasLiveQuiet, quietStatus } from './quiet.ts'
// greenspotter: allow components.acyclic-dependencies -- the hooks share store.ts as a hub, a cycle older than the contract; untangling it is a relais follow-up
import { programmeState, programmeStatus } from './map.ts'
import {
  isLive,
  statusLine,
  timelineText,
  shortId,
  type RunModel,
} from './timeline.ts'

export const PANE_ID = 'relais'
const PANE_TITLE = 'relais'
export const FLUSH_MS = 100
// Redraw the elapsed time about once a second while a run is live.
const CLOCK_REDRAW_MS = 1000
const DECISION_MERGE_MS = 3000
const TAIL_STATUS = 'before /clear saved · open the relais pane'

// State is JSON data: a field left undefined is dropped.
const asJson = (value: unknown) => JSON.parse(JSON.stringify(value))

const runsOf = (store: Store): RunModel[] =>
  Object.values(store.models).filter(m => !m.foreign).sort((a, b) => a.startedAt - b.startedAt)

export const hasLiveRun = (store: Store) => runsOf(store).some(isLive) || hasLiveQuiet(store)

export const markDirty = (store: Store) => {
  store.isDirty = true
}

const isAgentShown = (store: Store) => store.shown.kind === 'agent'

// What the pane's state carries of the view: no generation, width or flags.
// A tail view with no tail left writes the runs view.
const viewOf = (shown: Store['shown'], tail: Store['clearTail']) =>
  shown.kind === 'agent'
    ? { kind: 'agent', agentId: shown.agentId, run: shown.run, transcript: shown.transcript }
    : shown.kind === 'tail' && tail !== undefined
      ? { kind: 'tail' }
      : { kind: 'runs' }

export async function flush(fx: Fx, store: Store) {
  if (store.closed || (!store.isDirty && !hasLiveRun(store) && !isAgentShown(store))) return
  const now = await fx.clock.now()
  const isStale = (hasLiveRun(store) || isAgentShown(store)) && now - store.flushedAt >= CLOCK_REDRAW_MS
  if (!store.isDirty && !isStale) return
  store.isDirty = false
  store.flushedAt = now
  const quiet = { runs: drawnQuiet(store, now), down: store.quiet.watcher === 'down' }
  const tail = store.clearTail ? { at: store.clearTail.at, messages: store.clearTail.messages } : undefined
  await fx.pane.write(
    asJson({ runs: runsOf(store), now, shown: viewOf(store.shown, store.clearTail), quiet, programme: programmeState(store.programme), tail }),
  )
  fx.ui.status(statusText(store, now))
}

// The run's status and the router's, side by side, then the session's ticket
// when no run is live, then the saved tail when the pane is not placed; any
// may be absent.
export function statusText(store: Store, now: number): string | undefined {
  const shown = store.programme.shown
  const parts = [
    statusLine(store.models, now, store.heldOutcome),
    quietStatus(drawnQuiet(store, now), now),
    store.router.status,
    shown && !hasLiveRun(store) ? programmeStatus(shown.view) : undefined,
    store.clearTail && !store.isPanePlaced ? TAIL_STATUS : undefined,
  ].filter(Boolean)
  return parts.length > 0 ? parts.join(' · ') : undefined
}

// Opens the pane. Unasked it is placed only on a wide terminal, and asked
// (by `/relais-status`) at any width; `isPlaced` says which, never a width.
export async function openPane(fx: Fx, store: Store) {
  store.heldOutcome = undefined
  store.isDirty = true
  const opened = await fx.ui.open({ id: PANE_ID, title: PANE_TITLE })
  store.isPanePlaced = opened.isPlaced === true
  return opened
}

export async function announceRun(fx: Fx, store: Store) {
  const opened = await openPane(fx, store)
  if (!opened.isPlaced) fx.ui.toast('relais run started: /relais-status')
}

// A decision that needs the person is toasted; those within 3 s merge.
export function toastDecision(fx: Fx, store: Store, text: string) {
  const waiting = store.decisionToast
  if (waiting) {
    waiting.texts.push(text)
    return
  }
  const texts = [text]
  const timer = after(fx, store, DECISION_MERGE_MS, () => {
    store.decisionToast = undefined
    fx.ui.toast(`relais · ${texts.join(' · ')}`)
  })
  store.decisionToast = { texts, timer }
}

export function toastOutcome(fx: Fx, run: string, outcome: string, receipt: string | null) {
  const suffix = receipt ? ` · receipt ${receipt}` : ''
  fx.ui.toast(`relais run ${shortId(run)}: ${outcome}${suffix}`)
}

// The timeline in the transcript, for a pane that cannot be placed.
export function timelineLines(store: Store, now: number): string[] {
  return runsOf(store).flatMap(m => [...timelineText(m, now), ''])
}

// `ui.render` for the pane: reads the state the flush wrote, writes nothing.
export async function renderPane(fx: Fx, store: Store, e: any, hide: () => unknown) {
  const { value } = await fx.pane.read()
  return paneTree(fx, e, value, {
    openAgent: (agentId, run, columns) => openAgent(fx, store, agentId, run, columns),
    back: () => back(fx, store),
    hide,
    openTail: (rows, bodyRows) => openTail(fx, store, rows, bodyRows),
  })
}

// `[ open ]`: the tail view at once, as a new view (a pending agent read
// belongs to an older one), and an `open` event for the count.
export async function openTail(fx: Fx, store: Store, rows: number, bodyRows: number) {
  store.generation += 1
  store.shown = { kind: 'tail' }
  store.transcriptDirty = false
  markDirty(store)
  await flush(fx, store)
  await recordEvent(fx, store, { at: await fx.clock.now(), kind: 'open', rows, bodyRows })
}

// A press on an agent row: the view changes at once, the read follows on the
// next tick. A view opened while an older read is pending draws `slow` (not
// stored as a result) until that call settles.
export async function openAgent(fx: Fx, store: Store, agentId: string, run: string, columns: number) {
  store.generation += 1
  store.shown = {
    kind: 'agent',
    agentId,
    run,
    generation: store.generation,
    columns,
    refreshedAt: 0,
    hasLanded: false,
    status: undefined,
    transcript: store.pendingMessages ? { kind: 'slow' } : { kind: 'loading' },
  }
  store.transcriptDirty = true
  markDirty(store)
  await flush(fx, store)
}

export async function back(fx: Fx, store: Store) {
  store.generation += 1
  store.shown = { kind: 'runs' }
  store.transcriptDirty = false
  markDirty(store)
  await flush(fx, store)
}
