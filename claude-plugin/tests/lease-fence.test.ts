import { expect, mock, test } from 'claude-code/testing'
import { CONFIRM_MS, leaseFence } from '../hooks/lease-fence.ts'

const CWD = '/w/repo-wt-t1'
const SESSION = '5d2f0c1e-8a3b-4c7d-9e10-2b3c4d5e6f70'
const LOST = 'greenlift: lease lost: t1 is held by s2; this session must stop working on it\n'
const UNREAD = 'greenlift: lease unconfirmed: the shared state did not answer (down); this tool call waits until this node reaches it\n'

// An `fx` whose clock the test moves and whose `greenlift` answers `answer`.
function world(answer: () => Promise<any>, launched: string | null = SESSION) {
  const runs: string[][] = []
  const toasts: string[] = []
  let now = Date.parse('2027-01-15T10:00:00Z')
  const fx = {
    env: { launchedSession: async () => launched ?? undefined },
    clock: { now: async () => now },
    ui: { toast: (text: string) => toasts.push(text) },
    process: {
      run: async (argv: string[]) => {
        runs.push(argv)
        return answer()
      },
    },
  } as any
  return { fx, runs, toasts, advance: (ms: number) => (now += ms) }
}

const exit = (exitCode: number, stderr = '') => async () => ({ exitCode, stdout: '', stderr })

test('the first call asks, and a confirmed lease asks nothing for 30 minutes', async () => {
  const fence = leaseFence()
  const scene = world(exit(0))
  expect(await fence.check(scene.fx, CWD)).toBeUndefined()
  expect(scene.runs).toEqual([['greenlift', 'native', 'lease-fence', '--session', SESSION, '--cwd', '/w/repo-wt-t1']])
  scene.advance(CONFIRM_MS - 1000)
  expect(await fence.check(scene.fx, CWD)).toBeUndefined()
  expect(scene.runs.length).toBe(1)
  scene.advance(2000)
  await fence.check(scene.fx, CWD)
  expect(scene.runs.length).toBe(2)
})

test('a call 31 minutes after the last confirmation is asked again and denied on a lost lease', async () => {
  const fence = leaseFence()
  let answer = exit(0)
  const scene = world(() => answer())
  expect(await fence.check(scene.fx, CWD)).toBeUndefined()
  scene.advance(31 * 60 * 1000)
  answer = exit(26, LOST)
  expect(await fence.check(scene.fx, CWD)).toEqual({
    deny: 'lease lost: t1 is held by s2; this session must stop working on it',
  })
  expect(scene.runs.length).toBe(2)
})

test('calls made while a check runs share it: one process, one toast', async () => {
  const fence = leaseFence()
  const scene = world(exit(28, 'greenlift: lease lost: t1 is held by s2; this session has or may have a terminal, so it was not stopped\n'))
  const answers = await Promise.all([fence.check(scene.fx, CWD), fence.check(scene.fx, CWD), fence.check(scene.fx, CWD)])
  expect(answers).toEqual([undefined, undefined, undefined])
  expect(scene.runs.length).toBe(1)
  expect(scene.toasts.length).toBe(1)
})

test('a lost lease and an unread primary deny the call with the command’s line', async () => {
  const lost = world(exit(26, LOST))
  expect(await leaseFence().check(lost.fx, CWD)).toEqual({
    deny: 'lease lost: t1 is held by s2; this session must stop working on it',
  })
  const unread = world(exit(27, UNREAD))
  expect(await leaseFence().check(unread.fx, CWD)).toEqual({
    deny: 'lease unconfirmed: the shared state did not answer (down); this tool call waits until this node reaches it',
  })
  // A denied call is asked again on the next one.
  const fence = leaseFence()
  await fence.check(unread.fx, CWD)
  await fence.check(unread.fx, CWD)
  expect(unread.runs.length).toBe(3)
})

test('a lost lease with a terminal is toasted once per 30 minutes and the call runs', async () => {
  const fence = leaseFence()
  const scene = world(exit(28, 'greenlift: lease lost: t1 is held by s2; this session has or may have a terminal, so it was not stopped\n'))
  expect(await fence.check(scene.fx, CWD)).toBeUndefined()
  expect(await fence.check(scene.fx, CWD)).toBeUndefined()
  expect(scene.runs.length).toBe(1)
  expect(scene.toasts).toEqual(['greenlift · lease lost: t1 is held by s2; this session has or may have a terminal, so it was not stopped'])
})

test('a spawn failure, a timeout and any other exit let the call run', async () => {
  for (const answer of [
    async () => {
      throw new Error('spawn greenlift ENOENT')
    },
    async () => {
      throw new Error('process timed out after 10000 ms')
    },
    exit(1, 'greenlift: shared state: no HOME\n'),
    exit(3),
  ]) {
    expect(await leaseFence().check(world(answer).fx, CWD)).toBeUndefined()
  }
})

test('a session no launch started spawns nothing', async () => {
  const scene = world(exit(26, LOST), null)
  expect(await leaseFence().check(scene.fx, CWD)).toBeUndefined()
  expect(scene.runs).toEqual([])
})

test('in a launched session, a tool whose own hook answers alone is fenced too', async ($: any, on: any) => {
  mock.env(on, { HOME: '/Users/p', GREENLIFT_SESSION_ID: SESSION })
  const fenceRuns: string[][] = []
  on('process.run', async (_$: any, e: any) => {
    if (e.argv?.[2] === 'lease-fence') {
      fenceRuns.push(e.argv)
      return { value: { exitCode: 26, stdout: '', stderr: LOST, isStdoutTruncated: false, isStderrTruncated: false } }
    }
    return { value: { exitCode: 0, stdout: '', stderr: '', isStdoutTruncated: false, isStderrTruncated: false } }
  })
  mock.clock(on, { now: Date.parse('2027-01-15T10:00:00Z') })
  on('session.id', () => ({ value: SESSION }))
  on('session.start', (_$: any, e: any) => ({ cwd: e.cwd }))
  on('tool.register', (_$: any, e: any) => ({ value: { tool: `mcp__greenlift__${e.name}` } }))
  on('command.register', (_$: any, e: any) => ({ value: { command: e.name } }))
  await $.session.start({ cwd: '/w', surface: 'terminal', isInteractive: false })
  const run = await $.tool.call({ tool: 'mcp__greenlift__run', task: 'x', cwd: '/w' })
  expect(run.deny).toBe('lease lost: t1 is held by s2; this session must stop working on it')
  const bash = await $.tool.call({ tool: 'Bash', command: 'ls' })
  expect(typeof bash.deny).toBe('string')
  expect(fenceRuns.length).toBe(2)
})
