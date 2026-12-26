// The session's own state, written as it changes (fleet-orchestrator t26).
// Claude Code's hooks report each transition; `greenlift native session-state`
// appends one line to `<greenlift state>/sessions/<session>.state`, which
// `greenlift programme watch` reads before any signal from outside the
// process: no timer decides a session is silent or waiting.

import type { Fx } from './fx.ts'
import { homeCwd } from './home-cwd.ts'

const CALL_TIMEOUT_MS = 10_000
const ASK_TOOL = 'AskUserQuestion'

export type StateLine = { state: 'working' | 'idle' | 'waiting' | 'ended'; kind?: string }

// What a classic hook event changes, or nothing. `last` is the state this
// module last wrote for the session: a tool that returns writes `working`
// unless the last line written was already `working` (after a restart of
// this module nothing is known, so one is written), so a run of tool calls costs no process each.
export function lineOf(event: string, hookInput: any, last: string | undefined): StateLine | undefined {
  switch (event) {
    case 'UserPromptSubmit':
    case 'SessionStart':
      return event === 'SessionStart' ? { state: 'idle' } : { state: 'working' }
    case 'Stop':
      return { state: 'idle' }
    case 'SessionEnd':
      return { state: 'ended' }
    case 'Notification':
      return {
        state: 'waiting',
        kind: typeof hookInput?.notification_type === 'string' ? hookInput.notification_type : 'other',
      }
    case 'PreToolUse':
      return hookInput?.tool_name === ASK_TOOL ? { state: 'waiting', kind: 'question' } : undefined
    case 'PostToolUse':
      return last !== 'working' ? { state: 'working' } : undefined
    default:
      return undefined
  }
}

// The longest the session's end waits for the lines still queued.
const END_WAIT_MS = 2_000

export type SessionStateWriter = {
  // Writes the line for one hook event; a failure is never the session's.
  note: (fx: Fx, event: string, hookInput: any) => Promise<void>
  // Queues `note` behind the lines already queued for the same session.
  queue: (fx: Fx, event: string, hookInput: any) => Promise<void>
  // What each `on('classic.<Event>', ...)` does (the host wants a function
  // literal there). The hook does not wait for its line, except at the
  // session's end: the process may go before a detached write.
  onEvent: (fx: Fx, event: string, hookInput: any, next: (hookInput: any) => any) => Promise<any>
  // Writes that failed in this writer's life, for a test or a debugger to read.
  failures: () => number
}

// The state the writer keeps between events: the last state written per
// session, one queue per session (lines of a session are written in the
// order its events came), and the failure count. Built once, in register().
export function sessionStateWriter(): SessionStateWriter {
  const lastBySession = new Map<string, string>()
  const queueBySession = new Map<string, Promise<void>>()
  let failureCount = 0

  async function note(fx: Fx, event: string, hookInput: any) {
    try {
      const session =
        typeof hookInput?.session_id === 'string' && hookInput.session_id !== '' ? hookInput.session_id : await fx.session.id()
      const line = lineOf(event, hookInput, lastBySession.get(session))
      if (!line) return
      const argv = ['greenlift', 'native', 'session-state', '--session', session, '--state', line.state]
      if (line.kind) argv.push('--kind', line.kind)
      if (typeof hookInput?.cwd === 'string' && hookInput.cwd !== '') argv.push('--cwd', hookInput.cwd)
      const call = await fx.process.run(argv, { ...(await homeCwd(fx)), timeoutMs: CALL_TIMEOUT_MS })
      if (call.exitCode !== 0) {
        failureCount += 1
        lastBySession.delete(session)
        return
      }
      if (line.state === 'ended') lastBySession.delete(session)
      else lastBySession.set(session, line.state)
    } catch {
      // A state line not written leaves watch on its other signals; the count says how often.
      failureCount += 1
    }
  }

  function queue(fx: Fx, event: string, hookInput: any) {
    const key = typeof hookInput?.session_id === 'string' ? hookInput.session_id : ''
    const queued = (queueBySession.get(key) ?? Promise.resolve()).then(() => note(fx, event, hookInput))
    queueBySession.set(key, queued)
    // A session's queue is forgotten once it drains, unless a later event took its place.
    void queued.then(() => {
      if (queueBySession.get(key) === queued) queueBySession.delete(key)
    })
    return queued
  }

  async function onEvent(fx: Fx, event: string, hookInput: any, next: (hookInput: any) => any) {
    const queued = queue(fx, event, hookInput)
    if (event === 'SessionEnd') await Promise.race([queued, new Promise<void>(done => fx.clock.after(END_WAIT_MS, done))])
    return next(hookInput)
  }

  return { note, queue, onEvent, failures: () => failureCount }
}
