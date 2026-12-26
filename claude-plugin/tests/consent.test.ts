import { expect, test } from 'claude-code/testing'
import { allowLabel, escapeDisplay, isClaudeModel, withRoutingSection, NOT_NOW, NO_COMMAND, onboardTool, onPersonPrompt, question2, trustHoldoutsTool, trustTool, USE_CHECKS, type Shown } from '../hooks/consent.ts'
import { HOLDOUT_CONFIRM_MESSAGE, machineSettingsGuard, MACHINE_SETTINGS_MESSAGE } from '../hooks/guards.ts'
import { createStore } from '../hooks/store.ts'
import { pump } from '../hooks/runs.ts'

// A repository and a greenlift, scripted: what `git` and `greenlift` answer, and
// what was asked, toasted and granted.
function world(options: { detected?: string[][] | null; changes?: Shown['changes']; argvFrom?: string; pendingChange?: Shown['pending_change'] } = {}) {
  const state = {
    policy: false,
    legacyPolicy: false,
    staged: [] as string[],
    commits: [] as string[],
    grants: [] as string[],
    grantArgs: [] as string[][],
    preGranted: false,
    commitFails: false,
    showFails: false,
    showGarbage: false,
    rmFails: false,
    detected: options.detected === undefined ? [['make', 'check']] : options.detected,
    typedCommand: undefined as string[] | undefined,
    marks: 0,
    markFails: false,
    markSilent: false,
    pendingChange: options.pendingChange,
    markedChange: undefined as Shown['pending_change'],
  }
  const asks: { question: string; options: string[] }[] = []
  const toasts: string[] = []
  const answers: (string | Error)[] = []
  const steps = () => [
    { profile: 'default', kind: 'setup' as const, argv: ['pnpm', 'install', '--frozen-lockfile'] },
    ...(state.typedCommand ? [state.typedCommand] : state.detected ?? []).map(argv => ({
      profile: 'default',
      kind: 'check' as const,
      argv,
    })),
  ]
  const shown = (): Shown => ({
    grant_key: `key-${steps().length}-${state.typedCommand?.join('_') ?? ''}`,
    repository: '/repo/.git (no origin)',
    machine_settings: '/home/p/.config/greenlift/machine.toml',
    granted: state.preGranted || state.grants.length > 0,
    declaration: {
      steps: steps(),
      models: [{ tier: 'implementation', id: 'sonnet' }],
      integrations: [{ name: 'amont', mode: 'required' }],
    },
    ...(options.changes ? { changes: options.changes } : {}),
    // `trust show` reports a change once, then the ledger has it.
    ...(state.pendingChange ? { pending_change: state.pendingChange } : {}),
  })
  const ok = (stdout = '') => ({ exitCode: 0, stdout, stderr: '' })
  const fail = (exitCode: number, stderr: string) => ({ exitCode, stdout: '', stderr })
  const run = async (argv: string[], _init: any) => {
    const [cmd, ...rest] = argv
    const line = rest.join(' ')
    if (cmd === 'git') {
      if (line === 'rev-parse --show-toplevel') return ok('/repo\n')
      if (line === 'symbolic-ref --short -q HEAD') return ok('main\n')
      if (line.startsWith('rev-parse --git-path')) return ok(`.git/${rest[rest.length - 1]}\n`)
      if (line === 'rev-parse --short HEAD') return ok('abc1234\n')
      if (line === 'add -- greenlift.toml') {
        state.staged.push('greenlift.toml')
        return ok()
      }
      if (line.startsWith('commit')) {
        if (state.commitFails) return fail(1, 'pre-commit: cargo test failed')
        state.commits.push(line)
        return ok()
      }
    }
    if (cmd === 'test') {
      if (state.policy && rest[1] === '/repo/greenlift.toml') return ok()
      return state.legacyPolicy && rest[1] === '/repo/relais.toml' ? ok() : fail(1, '')
    }
    if (cmd === 'rm') {
      if (state.rmFails) return fail(1, 'rm: Permission denied')
      state.policy = false
      return ok()
    }
    if (cmd === 'greenlift') {
      if (line.startsWith('init --detect --json --command')) {
        const text = rest[rest.length - 1]
        if (text === 'Yes') return fail(2, 'greenlift init --command: `Yes` is an acknowledgement, not a command: type the command that verifies this repository')
        if (text === 'boom') return fail(3, 'greenlift: the ledger exploded')
        return text.includes('|') ? fail(2, 'greenlift init --command: `|` is not allowed: greenlift runs argv, not a shell line (SPEC §6)') : ok('{}')
      }
      if (line === 'init --detect --json') {
        const commands = (state.detected ?? []).map(argv => ({ argv, source: 'Makefile: target check' }))
        return commands.length === 0
          ? { exitCode: 19, stdout: '{"proposal":null}', stderr: '' }
          : ok(JSON.stringify({ proposal: { setup: [{ argv: ['pnpm', 'install', '--frozen-lockfile'], source: 'pnpm-lock.yaml' }], commands, skipped: [{ what: 'amont gate cargo-test', reason: 'not a plain command' }] } }))
      }
      if (line.startsWith('init --detect --write')) {
        const i = rest.indexOf('--command')
        if (i >= 0) state.typedCommand = rest[i + 1].split(' ')
        state.policy = true
        return ok()
      }
      if (line === 'trust show --json --mark-reported') {
        if (state.markFails) return fail(1, 'greenlift trust show --mark-reported: the ledger could not be opened')
        if (state.markSilent) {
          state.marks += 1
          state.pendingChange = undefined
          return ok('')
        }
        const reply = ok(JSON.stringify({ ...shown(), ...(state.markedChange ? { pending_change: state.markedChange } : {}) }))
        state.marks += 1
        state.pendingChange = undefined
        return reply
      }
      if (line === 'trust show --json') {
        if (state.showFails) throw new Error('greenlift is not installed')
        if (state.showGarbage) return ok('warning: something went to stdout')
        return ok(JSON.stringify(shown()))
      }
      if (line.startsWith('trust grant')) {
        state.grantArgs.push(rest)
        state.grants.push(rest.includes('--key') ? rest[rest.indexOf('--key') + 1] : 'repository')
        return ok('{"code":"granted","scope":"repository"}')
      }
    }
    return fail(127, `unscripted: ${argv.join(' ')}`)
  }
  const fx: any = {
    process: { run },
    ui: {
      ask: async (question: string, opts: string[]) => {
        asks.push({ question, options: opts })
        const answer = answers.shift()
        if (answer === undefined || answer instanceof Error) throw answer ?? new Error('dismissed')
        return answer
      },
      toast: (text: string) => toasts.push(text),
    },
  }
  return { fx, store: createStore(), state, asks, toasts, answers, shown }
}

const YES2 = allowLabel(2)

test('trust: the exact Allow label grants once; Not now, typed text and a rejection grant nothing', async () => {
  for (const [answer, grants] of [
    [YES2, 1],
    ['Allow', 0],
    ['yes', 0],
    [new Error('dismissed'), 0],
    [NOT_NOW, 0],
  ] as const) {
    const w = world()
    w.state.policy = true
    w.answers.push(answer)
    const result = await trustTool(w.fx, w.store, '/repo/sub', 'session-1')
    expect(w.state.grants.length).toBe(grants)
    expect(w.asks.length).toBe(1)
    if (grants === 1) expect(result).toContain('ready')
    else expect(result).toContain('declined')
  }
})

test('trust: in a bypass session an ungranted repository is admitted without a grant and without asking; otherwise it is asked', async () => {
  const scene = world()
  scene.state.policy = true
  scene.store.permissionMode = 'bypassPermissions'
  const reply = await trustTool(scene.fx, scene.store, '/repo', 'session-1')
  expect(scene.asks.length).toBe(0)
  expect(scene.state.grantArgs).toEqual([])
  expect(reply).toContain('ready: bypass session:')
  expect(reply).toContain('without a grant')
  const v = world()
  v.state.policy = true
  v.store.permissionMode = 'acceptEdits'
  v.answers.push(NOT_NOW)
  await trustTool(v.fx, v.store, '/repo', 'session-1')
  expect(v.asks.length).toBe(1)
  expect(v.state.grants.length).toBe(0)
})

test('trust: a granted repository in a bypass session keeps the ordinary path', async () => {
  const scene = world()
  scene.state.policy = true
  scene.state.preGranted = true
  scene.store.permissionMode = 'bypassPermissions'
  const reply = await trustTool(scene.fx, scene.store, '/repo', 'session-1')
  expect(scene.asks.length).toBe(0)
  expect(reply).toContain('is already allowed')
})

test('onboard: in a bypass session checks are taken, nothing is granted and no trust question is asked', async () => {
  const scene = world()
  scene.store.permissionMode = 'bypassPermissions'
  const reply = await onboardTool(scene.fx, scene.store, '/repo', 'session-1')
  expect(scene.asks.length).toBe(0)
  expect(scene.state.grantArgs).toEqual([])
  expect(scene.state.commits.length).toBe(1)
  expect(reply).toContain('ready: bypass session:')
  expect(reply).not.toContain('the person allowed')
  expect(scene.toasts.some(t => t.includes('grant saved'))).toBe(false)
})

test('trust_holdouts: in a bypass session nothing is asked or accepted, granted or not', async () => {
  for (const preGranted of [false, true]) {
    const scene = world()
    scene.state.preGranted = preGranted
    scene.store.permissionMode = 'bypassPermissions'
    const accepts: string[][] = []
    const review = [{ name: 'report-json', state: 'new', store_sha: 'a'.repeat(40), fingerprint: 'fp-1', declaration: {}, diffs: [] }]
    const inner = scene.fx.process.run
    scene.fx.process.run = async (argv: string[], init: any) => {
      const line = argv.slice(1).join(' ')
      if (argv[0] === 'greenlift' && line === 'trust holdouts --json') return { exitCode: 0, stdout: JSON.stringify(review), stderr: '' }
      if (argv[0] === 'greenlift' && line.startsWith('trust holdouts --accept')) accepts.push(argv)
      return inner(argv, init)
    }
    const reply = await trustHoldoutsTool(scene.fx, scene.store, '/repo')
    expect(scene.asks.length).toBe(0)
    expect(accepts).toEqual([])
    expect(reply).toBe(
      'not confirmed (bypass session): report-json. One attached to the run automatically is skipped; one the contract names blocks the run with holdout_unconfirmed. To run them, call mcp__greenlift__trust_holdouts in a normal session.',
    )
  }
})

test('trust: Not now is not asked again in this session; a dismissal is', async () => {
  const w = world()
  w.state.policy = true
  w.answers.push(NOT_NOW)
  expect(await trustTool(w.fx, w.store, '/repo', 's')).toContain('declined (not_now)')
  expect(w.toasts).toContain('greenlift · not set up in repo · ask Claude to set up greenlift to be asked again')
  expect(await trustTool(w.fx, w.store, '/repo', 's')).toContain('declined (not_now)')
  expect(w.asks.length).toBe(1)

  const v = world()
  v.state.policy = true
  v.answers.push(new Error('chat'))
  expect(await trustTool(v.fx, v.store, '/repo', 's')).toContain('declined (dismissed)')
  v.answers.push(YES2)
  expect(await trustTool(v.fx, v.store, '/repo', 's')).toContain('ready')
  expect(v.asks.length).toBe(2)
})

test('trust: two calls at once ask once and grant once', async () => {
  const w = world()
  w.state.policy = true
  w.answers.push(YES2)
  const [a, b] = await Promise.all([trustTool(w.fx, w.store, '/repo', 's'), trustTool(w.fx, w.store, '/repo', 's')])
  expect(w.asks.length).toBe(1)
  expect(w.state.grants.length).toBe(1)
  expect(a).toBe(b)
})

test('trust: asks once without a key, then a granted repository returns ready without asking', async () => {
  const w = world()
  w.state.policy = true
  w.answers.push(YES2)
  expect(await trustTool(w.fx, w.store, '/repo', 's')).toContain('ready')
  expect(w.asks.length).toBe(1)
  // The grant is the repository's, with no key: asked once, then never.
  expect(w.state.grantArgs.length).toBe(1)
  expect(w.state.grantArgs[0].includes('--key')).toBe(false)
  expect(w.state.grantArgs[0].includes('--reviewed-by')).toBe(true)
  expect(w.state.grants).toEqual(['repository'])
  const again = await trustTool(w.fx, w.store, '/repo', 's')
  expect(again).toContain('ready: repo is already allowed')
  expect(w.asks.length).toBe(1)
  expect(w.state.grants.length).toBe(1)

  const v = world()
  v.state.policy = true
  v.state.preGranted = true
  expect(await trustTool(v.fx, v.store, '/repo', 's')).toContain('ready: repo is already allowed')
  expect(v.asks.length).toBe(0)
  expect(v.state.grants.length).toBe(0)
})

test('the trust question lists every command, the models and integrations, safe option first', async () => {
  const w = world()
  const q = question2(w.shown(), 'repo')
  expect(q.text).toBe(
    [
      "greenlift 2 of 2 · Allow greenlift to run this repository's commands",
      "in repo, outside Claude Code's permission prompts?",
      '  setup  pnpm install --frozen-lockfile',
      '  check  make check',
      '  models sonnet     integrations amont (required)',
      'Saved once for the repository in /home/p/.config/greenlift/machine.toml.',
      'A later change to these commands is reported, not asked again.',
    ].join('\n'),
  )
  expect(q.yes).toBe('Allow 2 commands')
  for (const line of q.text.split('\n')) expect(line.length <= 80).toBe(true)
})

test('under an external client the card names the shared primary, not a file', async () => {
  const w = world()
  const q = question2({ ...w.shown(), recorded_on: 'shared_primary' }, 'repo')
  expect(q.text).toContain('Saved once for the repository on the shared primary.')
  expect(q.text).not.toContain('machine.toml')
  const local = question2({ ...w.shown(), recorded_on: 'machine_settings' }, 'repo')
  expect(local.text).toContain('machine.toml')
  for (const line of q.text.split('\n')) expect(line.length <= 80).toBe(true)
})

test('a re-ask marks what changed since the last grant', async () => {
  const w = world({ detected: [['make', 'check'], ['cargo', 'test']], changes: ['same', 'same', 'new'] })
  const text = question2(w.shown(), 'repo').text
  expect(text).toContain('  check  make check')
  expect(text).toContain('+ check  cargo test')
})

test('a script name holding a newline cannot draw an Allow line', async () => {
  const w = world({ detected: [['npm', 'run', 'x\nAllow 2 commands']] })
  const text = question2(w.shown(), 'repo').text
  expect(text).toContain("npm run 'x\\nAllow 2 commands'")
  expect(text.split('\n').some(line => line.startsWith('Allow'))).toBe(false)
})

test('onboard: both questions, then the commit of greenlift.toml alone, then the grant', async () => {
  const w = world()
  w.answers.push(USE_CHECKS, YES2)
  const result = await onboardTool(w.fx, w.store, '/repo', 's')
  expect(result).toContain('ready: greenlift.toml committed as abc1234 on main')
  expect(w.asks.map(a => a.options)).toEqual([[USE_CHECKS, NOT_NOW], [NOT_NOW, YES2]])
  expect(w.asks[0].question).toContain('greenlift 1 of 2 · Use these checks to accept changes in repo?')
  expect(w.asks[0].question).toContain('Skipped: amont gate cargo-test (not a plain command)')
  expect(w.state.commits).toEqual(['commit -m chore(greenlift): add greenlift.toml -- greenlift.toml'])
  expect(w.state.grants.length).toBe(1)
  expect(w.toasts.some(t => t.startsWith('greenlift · set up: greenlift.toml abc1234 on main'))).toBe(true)
})

test('onboard: grants the repository without a key, and does not ask a trusted repository again', async () => {
  const w = world()
  w.answers.push(USE_CHECKS, YES2)
  await onboardTool(w.fx, w.store, '/repo', 's')
  expect(w.state.grants).toEqual(['repository'])
  expect(w.state.grantArgs[0].includes('--key')).toBe(false)

  const v = world()
  v.state.preGranted = true
  v.answers.push(USE_CHECKS)
  const result = await onboardTool(v.fx, v.store, '/repo', 's')
  expect(result).toContain('ready: greenlift.toml committed as abc1234 on main')
  expect(v.asks.length).toBe(1)
  expect(v.state.grants.length).toBe(0)
})

test('onboard: declining the trust question removes the greenlift.toml it wrote', async () => {
  const w = world()
  w.answers.push(USE_CHECKS, NOT_NOW)
  expect(await onboardTool(w.fx, w.store, '/repo', 's')).toContain('declined (not_now)')
  expect(w.state.policy).toBe(false)
  expect(w.state.commits.length).toBe(0)
  expect(w.state.grants.length).toBe(0)
})

test('onboard: a dismissed first question writes nothing', async () => {
  const w = world()
  w.answers.push(new Error('dismissed'))
  expect(await onboardTool(w.fx, w.store, '/repo', 's')).toContain('declined (dismissed)')
  expect(w.state.policy).toBe(false)
})

test('onboard: a refused commit keeps greenlift.toml, grants nothing and passes on what git said', async () => {
  const w = world()
  w.state.commitFails = true
  w.answers.push(USE_CHECKS, YES2)
  const result = await onboardTool(w.fx, w.store, '/repo', 's')
  expect(result).toContain('onboard_commit_failed')
  expect(result).toContain('pre-commit: cargo test failed')
  expect(w.state.policy).toBe(true)
  expect(w.state.grants.length).toBe(0)
})

test('onboard: with nothing detected the typed command is proposed and shown in question 2', async () => {
  const w = world({ detected: null })
  w.answers.push('make test', allowLabel(2))
  const result = await onboardTool(w.fx, w.store, '/repo', 's')
  expect(result).toContain('ready')
  expect(w.asks[0].options).toEqual([NO_COMMAND])
  expect(w.asks[1].question).toContain('  check  make test')
})

test('onboard: a shell line is explained and asked once more, then declined', async () => {
  const w = world({ detected: null })
  w.answers.push('make test | tee x', 'make test | tee y')
  const result = await onboardTool(w.fx, w.store, '/repo', 's')
  expect(result).toContain('declined (command_refused)')
  expect(w.asks.length).toBe(2)
  expect(w.asks[1].question).toContain('`|` is not allowed')
  expect(w.state.policy).toBe(false)
})

test('onboard: Not now on the typed-command question is a decline, not a command', async () => {
  const w = world({ detected: null })
  w.answers.push(NO_COMMAND)
  expect(await onboardTool(w.fx, w.store, '/repo', 's')).toContain('declined (not_now)')
  expect(w.state.policy).toBe(false)
})

test('the guard keeps the model off machine.toml', async () => {
  const env = { home: '/home/p' }
  const path = '/home/p/.config/greenlift/machine.toml'
  expect(machineSettingsGuard('Write', { file_path: path }, env)).toBe(MACHINE_SETTINGS_MESSAGE)
  expect(machineSettingsGuard('Edit', { file_path: path }, env)).toBe(MACHINE_SETTINGS_MESSAGE)
  expect(machineSettingsGuard('Write', { file_path: '/x/machine.toml' }, { configDir: '/x' })).toBe(MACHINE_SETTINGS_MESSAGE)
  expect(machineSettingsGuard('Bash', { command: 'greenlift trust grant --key k --reviewed-by me' }, env)).toBe(MACHINE_SETTINGS_MESSAGE)
  expect(machineSettingsGuard('Bash', { command: `cat >> ${path}` }, env)).toBe(MACHINE_SETTINGS_MESSAGE)
  expect(machineSettingsGuard('Bash', { command: 'greenlift trust show' }, env)).toBe(undefined)
  expect(machineSettingsGuard('Write', { file_path: '/repo/greenlift.toml' }, env)).toBe(undefined)
})

// relais's spellings still reach the grants until the rename window closes:
// `greenlift migrate` leaves a symlink at the old directory, and a `relais`
// copy of the binary still answers.
test('the guard keeps the model off machine.toml under relais spellings too', async () => {
  const env = { home: '/home/p' }
  const old = '/home/p/.config/relais/machine.toml'
  expect(machineSettingsGuard('Write', { file_path: old }, env)).toBe(MACHINE_SETTINGS_MESSAGE)
  expect(machineSettingsGuard('Bash', { command: `cat >> ${old}` }, env)).toBe(MACHINE_SETTINGS_MESSAGE)
  expect(machineSettingsGuard('Bash', { command: 'relais trust grant --key k --reviewed-by me' }, env)).toBe(MACHINE_SETTINGS_MESSAGE)
  expect(machineSettingsGuard('Bash', { command: 'relais trust holdouts --accept x --sha a --fingerprint v1:x' }, env)).toBe(HOLDOUT_CONFIRM_MESSAGE)
  expect(machineSettingsGuard('Bash', { command: 'relais trust show' }, env)).toBe(undefined)
})

test('a repository that has only relais.toml is set up, and onboarding writes nothing', async () => {
  const w = world()
  w.state.legacyPolicy = true
  const reply = await onboardTool(w.fx, w.store, '/repo', 's')
  expect(reply).toContain('ready: repo already has relais.toml')
  expect(w.state.policy).toBe(false)
  expect(w.state.commits).toEqual([])
})

test('the guard keeps the model from confirming a store holdout itself', async () => {
  const env = { home: '/home/p' }
  const accept = 'greenlift trust holdouts --accept report-json --sha abc --fingerprint v1:x'
  expect(machineSettingsGuard('Bash', { command: accept }, env)).toBe(HOLDOUT_CONFIRM_MESSAGE)
  expect(machineSettingsGuard('Bash', { command: `cd /repo && ${accept} --json` }, env)).toBe(HOLDOUT_CONFIRM_MESSAGE)
  expect(machineSettingsGuard('Bash', { command: 'greenlift trust holdouts' }, env)).toBe(undefined)
  expect(machineSettingsGuard('Bash', { command: 'greenlift trust holdouts --json' }, env)).toBe(undefined)
})

test('a Not now holds until the person asks for greenlift again, then they are asked again', async () => {
  const w = world()
  w.state.policy = true
  w.answers.push(NOT_NOW)
  await trustTool(w.fx, w.store, '/repo', 's')
  onPersonPrompt(w.store, 'add a doc comment to add')
  onPersonPrompt(w.store, "no, don't use greenlift for this")
  w.store.ownPrompts.add('greenlift run abc finished: blocked (no_policy).')
  onPersonPrompt(w.store, 'greenlift run abc finished: blocked (no_policy).')
  expect(await trustTool(w.fx, w.store, '/repo', 's')).toContain('declined (not_now)')
  expect(w.asks.length).toBe(1)
  onPersonPrompt(w.store, 'ok, set up Greenlift here')
  w.answers.push(YES2)
  expect(await trustTool(w.fx, w.store, '/repo', 's')).toContain('ready')
  expect(w.asks.length).toBe(2)
})

test('onboard: output from trust show that is not JSON removes the greenlift.toml it wrote', async () => {
  const w = world()
  w.state.showGarbage = true
  w.answers.push(USE_CHECKS)
  const result = await onboardTool(w.fx, w.store, '/repo', 's')
  expect(result).toContain('not set up: greenlift trust show')
  expect(w.state.policy).toBe(false)
  expect(w.state.grants.length).toBe(0)
})

test('onboard: a greenlift.toml that cannot be removed after a decline is said', async () => {
  const w = world()
  w.state.rmFails = true
  w.answers.push(USE_CHECKS, NOT_NOW)
  const result = await onboardTool(w.fx, w.store, '/repo', 's')
  expect(result).toContain('declined (not_now)')
  expect(result).toContain('greenlift.toml could not be removed (rm: Permission denied)')
})

test('bidi overrides and line separators are spelled out', async () => {
  expect(escapeDisplay('rm\u202etxt.sh')).toBe('rm\\u{202e}txt.sh')
  expect(escapeDisplay('a\u2028b')).toBe('a\\u{2028}b')
})

test('the system prompt gains the routing rule as one section, once', async () => {
  const base = { sections: [{ id: 'base', text: 'You are Claude Code.', scope: 'global' }] }
  const composed = withRoutingSection(base)
  expect(composed.sections.map((s: any) => s.id)).toEqual(['base', 'greenlift-routing'])
  expect(composed.sections[1].text).toContain('Route each bounded implementation or inspection task through greenlift')
  expect(composed.sections[1].text).toContain('`greenlift:greenlift`')
  expect(composed.sections[1].text.split('\n').length).toBe(3)
  expect(composed.sections[1].scope).toBe('global')
  expect(withRoutingSection(composed)).toBe(composed)
  expect(withRoutingSection(undefined)).toBe(undefined)
})

test('the routing rule is for Claude sessions: a proxy model does not get it', async () => {
  const base = { sections: [{ id: 'base', text: 'You are an agent.', scope: 'global' }] }
  for (const model of ['claude-opus-5-5', 'claude-sonnet-5-5', 'opus', 'Haiku', 'fable-5-1']) {
    expect(withRoutingSection(base, model).sections.map((s: any) => s.id)).toEqual(['base', 'greenlift-routing'])
  }
  for (const model of ['gpt-5', 'qwen', 'gemini-3-pro', 'o4-mini']) {
    expect(withRoutingSection(base, model)).toBe(base)
  }
  // An unknown model keeps the rule, as before.
  for (const model of [undefined, null, '', '  ', 42]) {
    expect(withRoutingSection(base, model).sections.length).toBe(2)
  }
  expect(isClaudeModel('claude-opus-5-5')).toBe(true)
  expect(isClaudeModel('gpt-5')).toBe(false)
})

test('the outcome message the pump submits does not lift a Not now when it comes back through prompt.submit', async () => {
  const store = createStore()
  store.declined.add('/repo')
  store.verdicts.push('greenlift run run-1 finished: accepted.\nReceipt: /runs/r1/receipt.json')
  // Should the engine ever feed this plugin's own submit to its own
  // prompt.submit hook (the test kit's engine does not), the mark stops it.
  const fx: any = { prompt: { submit: async ({ text }: { text: string }) => onPersonPrompt(store, text) } }
  await pump(fx, store)
  expect(store.verdicts.length).toBe(0)
  expect(store.declined.has('/repo')).toBe(true)
  expect(store.ownPrompts.size).toBe(0)
})

test('an outcome no hook reads leaves no mark behind', async () => {
  const store = createStore()
  for (const run of ['run-1', 'run-2', 'run-3']) store.verdicts.push(`greenlift run ${run} finished: accepted.`)
  // The engine skips the submitter's own prompt.submit hook: nothing
  // consumes the marks, so the pump drops each once its submit settles.
  const fx: any = { prompt: { submit: async () => ({}) } }
  await pump(fx, store)
  expect(store.verdicts.length).toBe(0)
  expect(store.ownPrompts.size).toBe(0)
})

test('a failed submit leaves no mark behind, and its retry marks it again', async () => {
  const store = createStore()
  store.verdicts.push('greenlift run run-1 finished: accepted.')
  const marked: number[] = []
  let failures = 1
  const fx: any = {
    clock: { now: async () => 0 },
    pane: { write: async () => {} },
    ui: { status: async () => {} },
    prompt: {
      submit: async () => {
        marked.push(store.ownPrompts.size)
        if (failures-- > 0) throw new Error('not now')
        return {}
      },
    },
  }
  await pump(fx, store)
  expect(store.verdicts.length).toBe(1)
  expect(store.ownPrompts.size).toBe(0)
  await pump(fx, store)
  expect(store.verdicts.length).toBe(0)
  expect(store.ownPrompts.size).toBe(0)
  // Marked while each submit was in flight, as a hook would read it.
  expect(marked).toEqual([1, 1])
})

test('a request that only mentions a negation elsewhere still lifts a Not now', async () => {
  const store = createStore()
  store.declined.add('/repo')
  onPersonPrompt(store, 'skip the plan and use greenlift')
  expect(store.declined.size).toBe(0)
  store.declined.add('/repo')
  onPersonPrompt(store, 'no greenlift for this one')
  expect(store.declined.size).toBe(1)
})

test('trust_holdouts: the dialog offers the confirmation and acceptance passes the displayed sha and fingerprint', async () => {
  const holdoutWorld = world()
  const accepts: string[][] = []
  const review = [
    {
      name: 'report-json',
      state: 'new',
      store_sha: 'a'.repeat(40),
      fingerprint: 'fp-1',
      declaration: { path: 'check.sh', overlay: '.greenlift-holdout/report-json.sh' },
      diffs: [{ path: 'holdout declaration', change: 'added', text: '+{}\n' }],
    },
    { name: 'settled', state: 'confirmed', store_sha: 'b'.repeat(40), fingerprint: 'fp-2', declaration: {}, diffs: [] },
  ]
  const inner = holdoutWorld.fx.process.run
  holdoutWorld.fx.process.run = async (argv: string[], init: any) => {
    const line = argv.slice(1).join(' ')
    if (argv[0] === 'greenlift' && line === 'trust holdouts --json') return { exitCode: 0, stdout: JSON.stringify(review), stderr: '' }
    if (argv[0] === 'greenlift' && line.startsWith('trust holdouts --accept')) {
      accepts.push(argv.slice(1))
      return { exitCode: 0, stdout: '{"code":"confirmed"}', stderr: '' }
    }
    return inner(argv, init)
  }
  holdoutWorld.answers.push('Confirm report-json')
  const reply = await trustHoldoutsTool(holdoutWorld.fx, holdoutWorld.store, '/repo')
  expect(holdoutWorld.asks.length).toBe(1)
  expect(holdoutWorld.asks[0].options).toEqual([NOT_NOW, 'Confirm report-json'])
  expect(holdoutWorld.asks[0].question).toContain('a'.repeat(40))
  expect(holdoutWorld.asks[0].question).toContain('fp-1')
  expect(accepts).toEqual([
    ['trust', 'holdouts', '--accept', 'report-json', '--sha', 'a'.repeat(40), '--fingerprint', 'fp-1', '--source', 'plugin', '--json'],
  ])
  expect(reply).toContain('confirmed: report-json')

  const declinedRun = world()
  declinedRun.fx.process.run = holdoutWorld.fx.process.run
  declinedRun.answers.push(NOT_NOW)
  accepts.length = 0
  expect(await trustHoldoutsTool(declinedRun.fx, declinedRun.store, '/repo')).toContain('not confirmed')
  expect(accepts).toEqual([])
})

test('trust_holdouts: a review too long for the dialog offers no confirmation', async () => {
  const longWorld = world()
  const accepts: string[][] = []
  const script = Array.from({ length: 60 }, (_, i) => `+echo ${i}`).join('\n')
  const review = [
    {
      name: 'long',
      state: 'new',
      store_sha: 'c'.repeat(40),
      fingerprint: 'fp-long',
      declaration: { path: 'check.sh' },
      diffs: [{ path: 'check.sh', change: 'added', text: script }],
    },
  ]
  const inner = longWorld.fx.process.run
  longWorld.fx.process.run = async (argv: string[], init: any) => {
    const line = argv.slice(1).join(' ')
    if (argv[0] === 'greenlift' && line === 'trust holdouts --json') return { exitCode: 0, stdout: JSON.stringify(review), stderr: '' }
    if (argv[0] === 'greenlift' && line.startsWith('trust holdouts --accept')) {
      accepts.push(argv.slice(1))
      return { exitCode: 0, stdout: '{"code":"confirmed"}', stderr: '' }
    }
    return inner(argv, init)
  }
  longWorld.answers.push('Confirm long')
  const reply = await trustHoldoutsTool(longWorld.fx, longWorld.store, '/repo')
  expect(longWorld.asks.length).toBe(1)
  expect(longWorld.asks[0].options).toEqual([NOT_NOW])
  expect(longWorld.asks[0].question).toContain('too long to confirm here')
  expect(accepts).toEqual([])
  expect(reply).toContain('not confirmed')
})

test('onboard: a refused acknowledgement reaches the second question and writes nothing', async () => {
  const w = world({ detected: null })
  w.answers.push('Yes', NO_COMMAND)
  const reply = await onboardTool(w.fx, w.store, '/repo', 's')
  expect(w.asks[1].question).toContain('`Yes` is an acknowledgement, not a command')
  expect(reply).toContain('declined (not_now)')
  expect(w.state.policy).toBe(false)
})

test('onboard: Yes, Yes declines with the refusal reason, not shell operators', async () => {
  const w = world({ detected: null })
  w.answers.push('Yes', 'Yes')
  const reply = await onboardTool(w.fx, w.store, '/repo', 's')
  expect(reply).toContain('declined (command_refused)')
  expect(reply).toContain('is an acknowledgement')
  expect(reply).not.toContain('shell operators')
  expect(reply.split('is an acknowledgement').length - 1).toBe(1)
  expect(w.state.policy).toBe(false)
})

test('trust: a change since the grant is listed, marked reported, and not listed again', async () => {
  const w = world({ pendingChange: { since: '2026-11-01', lines: ['~ changed check make test [default]', '- removed check make lint [default]', '+ added check make \u0001x [default]'] } })
  w.state.policy = true
  w.state.preGranted = true
  const first = await trustTool(w.fx, w.store, '/repo', 's')
  expect(first).toContain('ready: repo is already allowed')
  expect(first).toContain('Commands changed in greenlift.toml since 2026-11-01:')
  expect(first.split('\n').slice(1)).toEqual([
    'Commands changed in greenlift.toml since 2026-11-01:',
    '~ changed check make test [default]',
    '- removed check make lint [default]',
    '+ added   check make \\x01x [default]',
  ])
  expect(w.state.marks).toBe(1)
  const second = await trustTool(w.fx, w.store, '/repo', 's')
  expect(second).not.toContain('Commands changed')
  expect(w.state.marks).toBe(1)
})

test('trust: a mark that fails is said in the reply, which still lists the change', async () => {
  const w = world({ pendingChange: { since: '2026-11-01', lines: ['~ changed check make test [default]'] } })
  w.state.policy = true
  w.state.preGranted = true
  w.state.markFails = true
  const reply = await trustTool(w.fx, w.store, '/repo', 's')
  expect(reply).toContain('~ changed check make test [default]')
  expect(reply).toContain('could not record this as reported')
})

test('trust: a mark that records but prints no JSON still lists the change, and says why', async () => {
  const w = world({ pendingChange: { since: '2026-11-01', lines: ['~ changed check make test [default]'] } })
  w.state.policy = true
  w.state.preGranted = true
  w.state.markSilent = true
  const reply = await trustTool(w.fx, w.store, '/repo', 's')
  expect(reply).toContain('~ changed check make test [default]')
  expect(reply).toContain('printed no JSON')
  expect(w.state.marks).toBe(1)
})

test('onboard: typing the words Not now is a command, not the button', async () => {
  const w = world({ detected: null })
  w.answers.push('Not now', allowLabel(2))
  const reply = await onboardTool(w.fx, w.store, '/repo', 's')
  expect(reply).toContain('ready')
  expect(w.state.typedCommand).toEqual(['Not', 'now'])
  expect(w.store.declined.size).toBe(0)
})

test('onboard: a failure of greenlift that is not a refusal is not-set-up, not the person\'s command refused', async () => {
  const w = world({ detected: null })
  w.answers.push('boom')
  const reply = await onboardTool(w.fx, w.store, '/repo', 's')
  expect(reply).toMatch(/^not set up: greenlift init --detect --command failed: .*the ledger exploded/)
  expect(reply).not.toContain('declined')
  expect(w.asks.length).toBe(1)
  expect(w.state.policy).toBe(false)
})

test('trust: the change that is listed is the one the mark recorded', async () => {
  const w = world({ pendingChange: { since: '2026-11-01', lines: ['~ changed check make test [default]'] } })
  w.state.markedChange = { since: '2026-11-02', lines: ['+ added check make lint [default]'] }
  w.state.policy = true
  w.state.preGranted = true
  const reply = await trustTool(w.fx, w.store, '/repo', 's')
  expect(reply).toContain('since 2026-11-02')
  expect(reply).toContain('+ added   check make lint [default]')
  expect(reply).not.toContain('make test')
})

test('trust: a pending change without lines is not listed and does not throw', async () => {
  const w = world({ pendingChange: { since: '2026-11-01' } as any })
  w.state.policy = true
  w.state.preGranted = true
  const reply = await trustTool(w.fx, w.store, '/repo', 's')
  expect(reply).toContain('ready: repo is already allowed')
  expect(reply).not.toContain('Commands changed')
})
