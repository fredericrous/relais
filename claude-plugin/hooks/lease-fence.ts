// The hook fence of a ticket session's lease (ADR-0122, jade-grouse), in a
// session `greenlift programme launch` started (GREENLIFT_SESSION_ID). A tick
// may take over a lapsed lease while this session sleeps with its laptop: the
// first tool call after 30 minutes of wall clock without a confirmed renewal
// asks `greenlift native lease-fence`, which resumes the lease. Another holder
// (26) or a shared state that did not answer for a tick launch (27) denies
// the call; a lost lease in a session with a terminal (28) is only warned.
// Every other answer, a spawn failure or a run past the timeout lets the call
// run: the command bounds the primary itself. The check never throws, since a
// throwing hook lets the call reach the tool.

import type { Fx } from './fx.ts'

// How long a confirmed renewal holds before the next call asks again: the
// lease's own TTL on the primary.
export const CONFIRM_MS = 30 * 60 * 1000
const CALL_TIMEOUT_MS = 10_000

const LEASE_LOST = 26
const LEASE_UNREAD = 27
const LEASE_LOST_WARNED = 28

type FenceAnswer = { deny: string } | undefined

type LeaseFence = {
  // `undefined` lets the call run; `{ deny }` refuses it with the line.
  // `cwd` is the session's directory, from its `session.start`.
  check: (fx: Fx, cwd: string | undefined) => Promise<FenceAnswer>
}

// The command's one stderr line, without its `greenlift: ` prefix.
function lineOf(stderr: unknown, fallback: string): string {
  const text = typeof stderr === 'string' ? stderr.trim().split('\n').pop() ?? '' : ''
  const line = text.replace(/^greenlift: /, '')
  return line === '' ? fallback : line
}

// The fence keeps, per session, when its lease was last confirmed by this
// module. A loaded module has confirmed nothing, so its first call asks.
export function leaseFence(): LeaseFence {
  const confirmedAt = new Map<string, number>()
  // One check per session at a time: calls made while it runs (parallel tool
  // calls, subagents) take its answer instead of renewing the lease again.
  const inFlight = new Map<string, Promise<FenceAnswer>>()

  async function check(fx: Fx, cwd: string | undefined): Promise<FenceAnswer> {
    try {
      // Only a session `greenlift programme launch` started holds a ticket
      // lease: it carries its id in the environment. Any other spawns nothing.
      const session = await fx.env.launchedSession()
      if (typeof session !== 'string' || session === '') return undefined
      const running = inFlight.get(session)
      if (running) return await running
      const asked = ask(fx, session, cwd)
      inFlight.set(session, asked)
      try {
        return await asked
      } finally {
        inFlight.delete(session)
      }
    } catch {
      return undefined
    }
  }

  async function ask(fx: Fx, session: string, cwd: string | undefined): Promise<FenceAnswer> {
    try {
      const now = await fx.clock.now()
      const last = confirmedAt.get(session)
      if (last !== undefined && now - last < CONFIRM_MS) return undefined
      if (typeof cwd !== 'string' || cwd === '') return undefined
      let call: { exitCode?: unknown; stderr?: unknown } | undefined
      try {
        call = await fx.process.run(['greenlift', 'native', 'lease-fence', '--session', session, '--cwd', cwd], {
          cwd,
          timeoutMs: CALL_TIMEOUT_MS,
        })
      } catch {
        // Not spawned, or past the timeout: the call runs, and the next one asks.
        return undefined
      }
      switch (call?.exitCode) {
        case 0:
          confirmedAt.set(session, now)
          return undefined
        case LEASE_LOST:
          return { deny: lineOf(call?.stderr, 'lease lost: another holder has this ticket; this session must stop working on it') }
        case LEASE_UNREAD:
          return { deny: lineOf(call?.stderr, 'lease unconfirmed: the shared state did not answer') }
        case LEASE_LOST_WARNED:
          // Warned once per 30 minutes: the person at the terminal decides.
          confirmedAt.set(session, now)
          fx.ui.toast(`greenlift · ${lineOf(call?.stderr, 'lease lost')}`)
          return undefined
        default:
          return undefined
      }
    } catch {
      return undefined
    }
  }

  return { check }
}
