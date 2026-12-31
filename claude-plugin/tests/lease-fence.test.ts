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
  const logs: string[] = []
  let now = Date.parse('2027-01-15T10:00:00Z')
  const fx = {
    env: { launchedSession: async () => launched ?? undefined },
    clock: { now: async () => now },
    ui: { toast: (text: string) => toasts.push(text), log: (text: string) => logs.push(text) },
    process: {
      run: async (argv: string[]) => {
        runs.push(argv)
        return answer()
      },
    },
  } as any
  return { fx, runs, toasts, logs, advance: (ms: number) => (now += ms) }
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

const notChecked = (cause: string) => `lease not checked: ${cause}; the tool call runs, the next one asks again`
const EXITED = 'lease-fence exited'
const NOT_RUN = 'lease-fence did not run to its end:'
const rejects = (message: string) => async () => {
  throw new Error(message)
}

// The lines one call logs; the call is expected to run.
async function linesOf(answer: () => Promise<any>, cwd = CWD): Promise<string[]> {
  const scene = world(answer)
  expect(await leaseFence().check(scene.fx, cwd)).toBeUndefined()
  return scene.logs
}

test('another exit logs the command’s own line, the last one that starts greenlift:, and the lines after it', async () => {
  expect(await linesOf(exit(1, 'warning: x\ngreenlift: first\ngreenlift: shared state: no HOME\n\n  hint\n'))).toEqual([
    notChecked(`${EXITED} 1: shared state: no HOME hint`),
  ])
})

test('an error whose git stderr spans two lines keeps the second', async () => {
  // What `git remote get-url origin` writes for an unknown repository extension.
  const git = 'fatal: unknown repository extension found:\n\tbogus'
  const stderr = `greenlift: native lease-fence: git failed in /w/repo-wt-t1: exited 128: ${git}\n`
  expect(await linesOf(exit(1, stderr))).toEqual([
    notChecked(`${EXITED} 1: native lease-fence: git failed in /w/repo-wt-t1: exited 128: fatal: unknown repository extension found: bogus`),
  ])
})

test('a long repository path cuts the middle and keeps the git line’s end', async () => {
  const repo = `/Users/someone/Developer/${'deep/'.repeat(10)}repo-wt-t1`
  const stderr = `greenlift: native lease-fence: git failed in ${repo}: exited 128: fatal: unknown repository extension found:\n\tbogus\n`
  const [line] = await linesOf(exit(1, stderr))
  expect(line!.endsWith('repository extension found: bogus; the tool call runs, the next one asks again')).toBe(true)
  expect(line!.includes('…')).toBe(true)
})

// The line logged for git's dubious-ownership refusal of `cwd`, `after` being
// what git writes below its first line.
async function dubiousLine(cwd: string, after: string): Promise<string> {
  const stderr = `greenlift: native lease-fence: git failed in ${cwd}: exit 128: fatal: detected dubious ownership in repository at '${cwd}'\n${after}`
  const [line] = await linesOf(exit(1, stderr), cwd)
  return line!
}

const dubiousFirstLine = (cwd: string): Promise<string> => dubiousLine(cwd, '')

// Git's hint quotes the path when the shell needs it.
const dubiousWithHint = (cwd: string, quote: string): Promise<string> =>
  dubiousLine(cwd, `To add an exception for this directory, call:\n\n\tgit config --global --add safe.directory ${quote}${cwd}${quote}\n`)

const LONG_CWD = '/Users/someone/Developer/Perso/greenlift-wt-viral-tavern'
const TAIL = '; the tool call runs, the next one asks again'

test('a long single error line keeps its reason: the session’s directory is written <cwd>', async () => {
  for (const cwd of [LONG_CWD, `${LONG_CWD}+(2)`]) {
    expect(await dubiousFirstLine(cwd)).toBe(
      notChecked(`${EXITED} 1: native lease-fence: git failed in <cwd>: exit 128: fatal: detected dubious ownership in repository at '<cwd>'`),
    )
  }
})

test('a hint after it keeps the reason, and the command’s path stays literal', async () => {
  for (const quote of ['', "'"]) {
    const line = await dubiousWithHint(LONG_CWD, quote)
    expect(line.includes('git failed in <cwd>: exit 128: fatal: detected dubious ownership')).toBe(true)
    expect(line.endsWith(`${LONG_CWD}${quote}${TAIL}`)).toBe(true)
  }
  const short = '/w/repo-wt'
  const long = `greenlift: ${'x'.repeat(200)} git config --global --add safe.directory '${short}'\n`
  const [line] = await linesOf(exit(1, long), short)
  expect(line!.endsWith(`safe.directory '${short}'${TAIL}`)).toBe(true)
})

test('only the whole directory is rewritten, in a cause over the cap', async () => {
  const pad = 'x'.repeat(200)
  const logged = async (end: string, cwd = '/w/repo') => (await linesOf(exit(1, `greenlift: ${pad} ${end}\n`), cwd))[0]!
  expect((await logged('/w/repo/.git/config and "/w/repo"')).endsWith(`<cwd>/.git/config and "<cwd>"${TAIL}`)).toBe(true)
  for (const other of ['/w/repo-old', '/w/repo+old', '/private/w/repo']) {
    expect((await logged(other)).endsWith(`${other}${TAIL}`)).toBe(true)
  }
  expect((await logged('at /w', '/w')).endsWith(`at /w${TAIL}`)).toBe(true)
  expect((await logged('at /', '/')).endsWith(`at /${TAIL}`)).toBe(true)
  expect(await linesOf(exit(1, 'greenlift: git failed in /w/repo\n'), '/w/repo')).toEqual([
    notChecked(`${EXITED} 1: git failed in /w/repo`),
  ])
})

test('an older binary’s usage error names itself with its first line', async () => {
  const usage = "\nerror: unrecognized subcommand 'lease-fence'\n\nUsage: greenlift native <COMMAND>\n\nFor more information, try '--help'.\n"
  expect(await linesOf(exit(2, usage))).toEqual([notChecked(`${EXITED} 2: error: unrecognized subcommand 'lease-fence'`)])
})

test('an exit without stderr logs its code alone', async () => {
  expect(await linesOf(exit(3, ' \n'))).toEqual([notChecked(`${EXITED} 3`)])
})

test('a command that did not run or timed out logs its error', async () => {
  expect(await linesOf(rejects('spawn greenlift ENOENT'))).toEqual([notChecked(`${NOT_RUN} spawn greenlift ENOENT`)])
  expect(await linesOf(rejects('process timed out after 10000 ms'))).toEqual([
    notChecked(`${NOT_RUN} process timed out after 10000 ms`),
  ])
})

test('the reason of a long ssh failure stays in the line', async () => {
  const reason = 'could not renew the lease: ssh: connect to host homelab port 22: Operation timed out'
  const [line] = await linesOf(exit(41, `greenlift: ${reason}; ${'x'.repeat(200)} lapses in 4 minutes\n`))
  expect(line!.startsWith(`lease not checked: ${EXITED} 41: ${reason}`)).toBe(true)
  expect(line!.includes('lapses in 4 minutes')).toBe(true)
})

test('the usage error that names the command logs its reason alone', async () => {
  const stderr = 'warning: x\ngreenlift native lease-fence: invalid session id\n'
  expect(await linesOf(exit(2, stderr))).toEqual([notChecked(`${EXITED} 2: invalid session id`)])
})

test('a long multi-line cause is one line of its first 100 and last 59 characters', async () => {
  const message = `\x1b[31m${'a'.repeat(2500)}\x1b[0m\n\n\t${'b'.repeat(2490)}\x07 the reason`
  const end = '\\x07 the reason'
  expect(await linesOf(rejects(message))).toEqual([
    notChecked(`${NOT_RUN} ${'a'.repeat(100)}…${'b'.repeat(59 - end.length)}${end}`),
  ])
})

test('only the cause is capped: 160 characters stay, 161 are cut', async () => {
  const whole = `${'h'.repeat(100)}${'t'.repeat(60)}`
  const over = `${'h'.repeat(100)}-${'t'.repeat(60)}`
  const cut = `${'h'.repeat(100)}…${'t'.repeat(59)}`
  for (const [cause, shown] of [[whole, whole], [over, cut]] as const) {
    expect(await linesOf(rejects(cause))).toEqual([notChecked(`${NOT_RUN} ${shown}`)])
    expect(await linesOf(exit(1, `greenlift: ${cause}\n`))).toEqual([notChecked(`${EXITED} 1: ${shown}`)])
  }
})

test('a session with no known directory logs it once', async () => {
  const fence = leaseFence()
  const scene = world(exit(0))
  expect(await fence.check(scene.fx, undefined)).toBeUndefined()
  expect(await fence.check(scene.fx, '')).toBeUndefined()
  expect(scene.logs).toEqual([notChecked('this session\'s directory is not known')])
  expect(scene.runs).toEqual([])
})

test('a throwing environment or clock, called twice, logs one line', async () => {
  for (const broken of ['env', 'clock']) {
    const fence = leaseFence()
    const scene = world(exit(0))
    if (broken === 'env') scene.fx.env.launchedSession = rejects('env unread')
    else scene.fx.clock.now = rejects('clock unread')
    expect(await fence.check(scene.fx, CWD)).toBeUndefined()
    expect(await fence.check(scene.fx, CWD)).toBeUndefined()
    expect(scene.logs).toEqual([notChecked(broken === 'env' ? 'env unread' : 'clock unread')])
  }
})

test('one kind of cause is said once per 30 minutes, whatever its text', async () => {
  const fence = leaseFence()
  let answer = exit(1, 'greenlift: one\n')
  const scene = world(() => answer())
  await fence.check(scene.fx, CWD)
  answer = exit(1, 'greenlift: two\n')
  scene.advance(CONFIRM_MS - 1000)
  await fence.check(scene.fx, CWD)
  expect(scene.logs).toEqual([notChecked(`${EXITED} 1: one`)])
  expect(scene.runs.length).toBe(2)
  scene.advance(1000)
  await fence.check(scene.fx, CWD)
  expect(scene.logs).toEqual([notChecked(`${EXITED} 1: one`), notChecked(`${EXITED} 1: two`)])
})

test('alternating kinds are said once each', async () => {
  const fence = leaseFence()
  let answer = exit(1)
  const scene = world(() => answer())
  for (const next of [exit(1), exit(3), exit(1), exit(3), rejects('gone'), rejects('gone again')]) {
    answer = next
    await fence.check(scene.fx, CWD)
  }
  expect(scene.logs).toEqual([notChecked(`${EXITED} 1`), notChecked(`${EXITED} 3`), notChecked(`${NOT_RUN} gone`)])
})

test('a throwing toast logs the warning it could not show', async () => {
  for (const toast of [
    () => {
      throw new Error('no surface')
    },
    rejects('no surface'),
  ]) {
    const scene = world(exit(28, 'greenlift: lease lost:\tt1 is held by s2\n'))
    scene.fx.ui.toast = toast
    expect(await leaseFence().check(scene.fx, CWD)).toBeUndefined()
    expect(scene.logs).toEqual(['lease warning not shown: lease lost: t1 is held by s2; the tool call runs'])
  }
})

test('a log that throws lets the call run', async () => {
  for (const log of [
    () => {
      throw new Error('no log')
    },
    rejects('no log'),
  ]) {
    const scene = world(exit(1))
    scene.fx.ui.log = log
    expect(await leaseFence().check(scene.fx, CWD)).toBeUndefined()
  }
})

test('a throttled failure never holds back a denial, with a log that works or throws', async () => {
  for (const isLogBroken of [false, true]) {
    for (const [code, stderr] of [
      [26, LOST],
      [27, UNREAD],
    ] as const) {
      const fence = leaseFence()
      let answer = exit(1)
      const scene = world(() => answer())
      if (isLogBroken) scene.fx.ui.log = rejects('no log')
      await fence.check(scene.fx, CWD)
      await fence.check(scene.fx, CWD)
      answer = exit(code, stderr)
      expect(await fence.check(scene.fx, CWD)).toEqual({ deny: stderr.slice('greenlift: '.length).trim() })
      expect(scene.runs.length).toBe(3)
    }
  }
})

test('exits 0, 26, 27 and 28 log nothing', async () => {
  for (const code of [0, 26, 27, 28]) {
    const scene = world(exit(code))
    await leaseFence().check(scene.fx, CWD)
    expect(scene.logs).toEqual([])
  }
})

test('on the real $, a failed check logs its line and the call runs', async ($: any, on: any) => {
  mock.env(on, { HOME: '/Users/p', GREENLIFT_SESSION_ID: SESSION })
  const logs: string[] = []
  on('ui.log', (_$: any, e: any) => {
    logs.push(e.text)
    return { value: undefined }
  })
  on('process.run', async () => ({
    value: { exitCode: 1, stdout: '', stderr: 'greenlift: shared state: no HOME\n', isStdoutTruncated: false, isStderrTruncated: false },
  }))
  mock.clock(on, { now: Date.parse('2027-01-15T10:00:00Z') })
  on('session.id', () => ({ value: SESSION }))
  on('session.start', (_$: any, e: any) => ({ cwd: e.cwd }))
  on('tool.register', (_$: any, e: any) => ({ value: { tool: `mcp__greenlift__${e.name}` } }))
  on('command.register', (_$: any, e: any) => ({ value: { command: e.name } }))
  on('tool.call', () => ({ result: 'ran' }))
  await $.session.start({ cwd: '/w', surface: 'terminal', isInteractive: false })
  const bash = await $.tool.call({ tool: 'Bash', command: 'ls' })
  expect(bash.deny).toBeUndefined()
  expect(logs).toEqual([notChecked(`${EXITED} 1: shared state: no HOME`)])
})
