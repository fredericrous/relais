// The session's own state, written as it changes (fleet-orchestrator t26).
// Claude Code's hooks report each transition; `relais native session-state`
// appends one line to `<relais state>/sessions/<session>.state`, which
// `relais programme watch` reads before any signal from outside the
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
export function lineOf(event: string, e: any, last: string | undefined): StateLine | undefined {
  switch (event) {
    case 'UserPromptSubmit':
    case 'SessionStart':
      return event === 'SessionStart' ? { state: 'idle' } : { state: 'working' }
    case 'Stop':
      return { state: 'idle' }
    case 'SessionEnd':
      return { state: 'ended' }
    case 'Notification':
      return { state: 'waiting', kind: typeof e?.notification_type === 'string' ? e.notification_type : 'other' }
    case 'PreToolUse':
      return e?.tool_name === ASK_TOOL ? { state: 'waiting', kind: 'question' } : undefined
    case 'PostToolUse':
      return last !== 'working' ? { state: 'working' } : undefined
    default:
      return undefined
  }
}

const lastBySession = new Map<string, string>()

// Writes that failed in this module's life, for a test or a debugger to read.
export let failures = 0
// The longest the session's end waits for the lines still queued.
const END_WAIT_MS = 2_000

// Writes the line for one hook event; a failure is never the session's.
export async function noteState(fx: Fx, event: string, e: any) {
  try {
    const session = typeof e?.session_id === 'string' && e.session_id !== '' ? e.session_id : await fx.session.id()
    const line = lineOf(event, e, lastBySession.get(session))
    if (!line) return
    const argv = ['relais', 'native', 'session-state', '--session', session, '--state', line.state]
    if (line.kind) argv.push('--kind', line.kind)
    if (typeof e?.cwd === 'string' && e.cwd !== '') argv.push('--cwd', e.cwd)
    const result = await fx.process.run(argv, { ...(await homeCwd(fx)), timeoutMs: CALL_TIMEOUT_MS })
    if (result.exitCode !== 0) {
      failures += 1
      lastBySession.delete(session)
      return
    }
    if (line.state === 'ended') lastBySession.delete(session)
    else lastBySession.set(session, line.state)
  } catch {
    // A state line not written leaves watch on its other signals; the count says how often.
    failures += 1
  }
}

// Lines are written in the order the events came: one chain.
let chain: Promise<void> = Promise.resolve()

// What each `on('classic.<Event>', ...)` does (the host wants a function
// literal there). The hook does not wait for its line, except at the
// session's end: the process may go before a detached write.
export const queueState = (fx: Fx, event: string, e: any) => (chain = chain.then(() => noteState(fx, event, e)))

export async function noteStateEvent(fx: Fx, event: string, e: any, next: (e: any) => any) {
  queueState(fx, event, e)
  if (event === 'SessionEnd') await Promise.race([chain, new Promise<void>(done => fx.clock.after(END_WAIT_MS, done))])
  return next(e)
}
