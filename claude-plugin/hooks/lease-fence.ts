// The hook fence of a ticket session's lease (ADR-0122, jade-grouse), in a
// session `greenlift programme launch` started (GREENLIFT_SESSION_ID). A tick
// may take over a lapsed lease while this session sleeps with its laptop: the
// first tool call after 30 minutes of wall clock without a confirmed renewal
// asks `greenlift native lease-fence`, which resumes the lease. Another holder
// (26) or a shared state that did not answer for a tick launch (27) denies
// the call; a lost lease in a session with a terminal (28) is only warned.
// Every other answer, a spawn failure or a run past the timeout lets the call
// run: the command bounds the primary itself. A check that failed says why in
// one `$.ui.log` line; the host puts the plugin's name before it. The check never throws, since a throwing hook lets the
// call reach the tool.

import { escapeDisplay } from './consent.ts'
import type { Fx } from './fx.ts'

// How long a confirmed renewal holds before the next call asks again: the
// lease's own TTL on the primary.
export const CONFIRM_MS = 30 * 60 * 1000
const CALL_TIMEOUT_MS = 10_000
// A longer cause keeps its start, where an error chain says what failed and
// why, and some of its end. The fence's own words are never part of the cut.
const CAUSE_CAP = 160
const CAUSE_HEAD = 100
const CAUSE_TAIL = CAUSE_CAP - CAUSE_HEAD - 1
// CSI, OSC and two-character escape sequences.
const ANSI = /\x1b(?:\[[0-?]*[ -/]*[@-~]|\][^\x07\x1b]*(?:\x07|\x1b\\)|[@-_])/g

// How the command starts its own stderr lines.
const OWN_LINE = /^greenlift(?: native lease-fence)?: /
const LEASE_LOST = 26
const LEASE_UNREAD = 27
const LEASE_LOST_WARNED = 28

type FenceAnswer = { deny: string } | undefined

// Each kind of failure has its own throttle.
type FailureKind = 'environment' | 'clock' | 'no directory' | 'did not run' | 'toast' | `exit ${string}`

type LeaseFence = {
  // `undefined` lets the call run; `{ deny }` refuses it with the line.
  // `cwd` is the session's directory, from its `session.start`.
  check: (fx: Fx, cwd: string | undefined) => Promise<FenceAnswer>
}

// A deny or warning line: the command writes it as one line (exits 26 to 28),
// so its last line, without its `greenlift: ` prefix.
function lineOf(stderr: unknown, fallback: string): string {
  const text = typeof stderr === 'string' ? stderr.trim().split('\n').pop() ?? '' : ''
  const line = text.replace(/^greenlift: /, '')
  return line === '' ? fallback : line
}

// The characters `text` shows as, on one line.
const shown = (text: string): string[] => Array.from(escapeDisplay(text.replace(ANSI, '').replace(/\s+/g, ' ').trim()))

// What the session's directory is written as in a cause too long to show whole.
const CWD_MARK = '<cwd>'

// `cause` with each whole path `cwd` written `CWD_MARK` when it would be cut:
// git names the directory more than once, and a long one pushes the reason
// into the cut. The path of a `safe.directory` command stays, to be run.
function shortenCwd(cause: string, cwd: string): string {
  if (cwd.length <= CWD_MARK.length || shown(cause).length <= CAUSE_CAP) return cause
  const path = cwd.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')
  const whole = new RegExp(`(?<=^|[\\s'"(=:])(?<!safe\\.directory '?)${path}(?=$|[/\\s'"):,;])`, 'g')
  return cause.replace(whole, CWD_MARK)
}

// One displayed line of at most `CAUSE_CAP` characters, whatever `text` holds.
function flatten(text: string): string {
  const flat = shown(text)
  if (flat.length <= CAUSE_CAP) return flat.join('')
  return `${flat.slice(0, CAUSE_HEAD).join('')}…${flat.slice(-CAUSE_TAIL).join('')}`
}

const messageOf = (error: unknown): string => (error instanceof Error ? error.message : String(error))

// `words` are the fence's own, kept whole before the capped `cause`.
const notChecked = (cause: string, words = ''): string =>
  `lease not checked: ${words}${flatten(cause)}; the tool call runs, the next one asks again`

// What an exit the fence does not know says, as `notChecked` takes it: the
// command's own line and the lines after it, or else the first line of a
// usage error or a panic.
// An ordinary error may continue below its first line (git's stderr from the
// repository read); the lines before the command's own line are not its own.
function exitCause(exitCode: unknown, stderr: unknown, cwd: string): [cause: string, words: string] {
  const lines = typeof stderr === 'string' ? stderr.split('\n').map(line => line.trim()).filter(Boolean) : []
  const at = lines.findLastIndex(line => OWN_LINE.test(line))
  const line = at < 0 ? lines[0] : [lines[at]!.replace(OWN_LINE, ''), ...lines.slice(at + 1)].join(' ')
  const words = `lease-fence exited ${String(exitCode)}`
  return line === undefined ? ['', words] : [shortenCwd(line, cwd), `${words}: `]
}

// The fence keeps, per session, when its lease was last confirmed by this
// module. A loaded module has confirmed nothing, so its first call asks.
export function leaseFence(): LeaseFence {
  const confirmedAt = new Map<string, number>()
  // One check per session at a time: calls made while it runs (parallel tool
  // calls, subagents) take its answer instead of renewing the lease again.
  const inFlight = new Map<string, Promise<FenceAnswer>>()
  // When each kind of failure was last said. Kept apart from `confirmedAt`:
  // a line not said again never holds back a check.
  const saidAt = new Map<string, number>()

  // Says `line` once per `CONFIRM_MS` for each `kind` in the session of `at`,
  // or once per module load where there is no session or no time to compare.
  async function say(fx: Fx, kind: FailureKind, line: () => string, at: { session: string; now: number } | 'per load'): Promise<void> {
    const key = at === 'per load' ? kind : `${at.session} ${kind}`
    const last = saidAt.get(key)
    if (last !== undefined && (at === 'per load' || at.now - last < CONFIRM_MS)) return
    saidAt.set(key, at === 'per load' ? 0 : at.now)
    try {
      await fx.ui.log(line())
    } catch {
      // Nowhere left to say it, and the fence never throws.
    }
  }

  async function check(fx: Fx, cwd: string | undefined): Promise<FenceAnswer> {
    let session: unknown
    try {
      // Only a session `greenlift programme launch` started holds a ticket
      // lease: it carries its id in the environment. Any other spawns nothing.
      session = await fx.env.launchedSession()
    } catch (error) {
      await say(fx, 'environment', () => notChecked(messageOf(error)), 'per load')
      return undefined
    }
    if (typeof session !== 'string' || session === '') return undefined
    const running = inFlight.get(session)
    if (running) return running
    const asked = ask(fx, session, cwd)
    inFlight.set(session, asked)
    try {
      return await asked
    } finally {
      inFlight.delete(session)
    }
  }

  async function ask(fx: Fx, session: string, cwd: string | undefined): Promise<FenceAnswer> {
    let now: number
    try {
      now = await fx.clock.now()
    } catch (error) {
      await say(fx, 'clock', () => notChecked(messageOf(error)), 'per load')
      return undefined
    }
    const last = confirmedAt.get(session)
    if (last !== undefined && now - last < CONFIRM_MS) return undefined
    if (typeof cwd !== 'string' || cwd === '') {
      await say(fx, 'no directory', () => notChecked("this session's directory is not known"), { session, now })
      return undefined
    }
    let call: { exitCode?: unknown; stderr?: unknown } | undefined
    try {
      call = await fx.process.run(['greenlift', 'native', 'lease-fence', '--session', session, '--cwd', cwd], {
        cwd,
        timeoutMs: CALL_TIMEOUT_MS,
      })
    } catch (error) {
      // Not spawned, or past the timeout: the call runs, and the next one asks.
      const line = () => notChecked(messageOf(error), 'lease-fence did not run to its end: ')
      await say(fx, 'did not run', line, { session, now })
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
      case LEASE_LOST_WARNED: {
        // Warned once per 30 minutes: the person at the terminal decides.
        confirmedAt.set(session, now)
        const warning = lineOf(call?.stderr, 'lease lost')
        try {
          await fx.ui.toast(`greenlift · ${warning}`)
        } catch {
          const line = () => `lease warning not shown: ${flatten(warning)}; the tool call runs`
          await say(fx, 'toast', line, { session, now })
        }
        return undefined
      }
      default: {
        const { exitCode, stderr } = call ?? {}
        await say(fx, `exit ${String(exitCode)}`, () => notChecked(...exitCause(exitCode, stderr, cwd)), { session, now })
        return undefined
      }
    }
  }

  return { check }
}
