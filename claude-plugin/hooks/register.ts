// greenlift as a Claude Code plugin: it starts greenlift runs and shows every
// agent they dispatch as a native one, with the run's timeline live in a
// pane. greenlift keeps the run, verification and the decisions; this module
// spawns, continues, stops and shows. See ../README.md.

import { dispatchOfDescription, onAgentTool, onTurn, runOfAgent } from './agents.ts'
import { HELLO_EVERY_MS, sendHello } from './callbacks.ts'
import type { Fx } from './fx.ts'
import {
  DECIDE_INPUT_SCHEMA,
  DECIDE_TOOL_DESCRIPTION,
  FEEDBACK_INPUT_SCHEMA,
  FEEDBACK_TOOL_DESCRIPTION,
  RUN_CONTRACT_DESCRIPTION,
  decideTool,
  endNonce,
  feedbackTool,
  mintNonce,
} from './decide.ts'
import { DENY_MESSAGE, isGreenliftNotification, isGreenliftType, greenliftAddresses, taskStopDenyMessage } from './guards.ts'
import { cancelRun, childOf, contractPath, onChunk, pump, reconcileIntents, reloadTimeline, startReplay, startRun, statusOf, workspaceOf } from './runs.ts'
import { onboardTool, onPersonPrompt, trustHoldoutsTool, trustTool, withRoutingSection } from './consent.ts'
import { decideGuard, learningEnvelopeGuard, machineSettingsGuard, routerEnvelopeGuard } from './guards.ts'
import { sessionStateWriter } from './session-state.ts'
import { ensureWatcher } from './quiet-watch.ts'
import { freezeTail, hideTail, readLiveTail, resetLiveTail, restoreTail } from './clear-tail.ts'
import { eventsLine } from './events.ts'
import {
  isLaunchesCommand,
  isProgrammeCommand,
  noteLaunchTarget,
  onProgrammeSessionEnd,
  readLaunches,
  readProgramme,
  type ReadSource,
} from './programme.ts'
import { learningCommand, noteLastCycle, startCycle, startResumeSweep } from './learning.ts'
import {
  afterStep,
  beforeStep,
  flag,
  noteGreenliftLaunch,
  onPrompt,
  noteLostFlush,
  onSessionEnd,
  onToolResult,
  onTurnComplete,
  refreshState,
  routeSpawn,
  routingCommand,
} from './routing.ts'
import { EDIT_TOOLS } from './router.ts'
import { leaseFence } from './lease-fence.ts'
import { close, createStore, detach, every, type Store } from './store.ts'
import { FLUSH_MS, flush, markDirty, openPane, renderPane, timelineLines } from './ui.ts'

const RUN_TOOL = 'mcp__greenlift__run'
const REPLAY_TOOL = 'mcp__greenlift__replay'
const STATUS_TOOL = 'mcp__greenlift__status'
const CANCEL_TOOL = 'mcp__greenlift__cancel'
const ONBOARD_TOOL = 'mcp__greenlift__onboard'
const TRUST_TOOL = 'mcp__greenlift__trust'
const TRUST_HOLDOUTS_TOOL = 'mcp__greenlift__trust_holdouts'
const DECIDE_TOOL = 'mcp__greenlift__decide'
const FEEDBACK_TOOL = 'mcp__greenlift__feedback'
const CONSENT_FAILED = 'declined: greenlift could not ask the person (internal error). Nothing was written or allowed.'
// The prompts a person makes: typed, through the bridge, or a headless
// run's own. Every other origin (notifications, schedules, peers, plugins)
// is never classified.
const PERSON_ORIGINS = new Set(['composer', 'bridge', 'sdk'])

// Every effect the sibling modules use, spelled on `$` here: `claude plugin
// validate` follows `$` within a file, not across an import.
const effects = ($: any): Fx => ({
  session: {
    id: () => $.session.id(),
    model: () => $.session.model(),
    messages: (args: unknown) => $.session.messages(args),
  },
  process: {
    run: (argv: string[], init: unknown) => $.process.run(argv, init),
    spawn: (request: unknown) => $.process.spawn(request),
  },
  agent: {
    spawn: (request: unknown) => $.agent.spawn(request),
    list: () => $.agent.list(),
  },
  tool: { call: (input: unknown) => $.tool.call(input) },
  clock: {
    now: () => $.clock.now(),
    every: (ms: number, fn: () => void) => $.clock.every(ms, fn),
    after: (ms: number, fn: () => void) => $.clock.after(ms, fn),
  },
  ui: {
    open: (pane: unknown) => $.ui.open(pane),
    toast: (text: string) => $.ui.toast(text),
    log: (text: string) => $.ui.log(text),
    status: (text: string | undefined) => $.ui.status(text),
    resolve: (e: unknown) => $.ui.resolve(e),
    ask: (question: string, options: string[]) => $.ui.ask(question, options),
  },
  prompt: { submit: (args: unknown) => $.prompt.submit(args) },
  pane: {
    read: () => $.state.get({ plugin: 'greenlift', key: 'pane' }),
    write: (value: unknown) => $.state.set({ plugin: 'greenlift', key: 'pane' }, value),
  },
  model: { complete: (request: unknown) => $.model.complete(request) },
  kv: {
    get: (key: string) => $.store.get(key),
    set: (key: string, value: unknown) => $.store.set(key, value),
  },
  env: {
    home: () => $.env.get('HOME'),
    stateDir: () => $.env.get('GREENLIFT_STATE_DIR'),
    launchedSession: () => $.env.get('GREENLIFT_SESSION_ID'),
  },
})

// Whether a spawn is greenlift's own: a pending dispatch, or this plugin's own
// call; the directory it runs in when it is both.
function greenliftSpawn(store: Store, e: any, isOurs: boolean) {
  const dispatch = dispatchOfDescription(e.description)
  const pending = dispatch ? store.pending.get(dispatch) : undefined
  return { isGreenlift: isOurs || pending !== undefined, cwd: isOurs && pending ? pending.cwd : undefined }
}

export function register(on: any) {
  const store = createStore()
  // The session's own state (t26): the last state written and the queues live here.
  const sessionState = sessionStateWriter()
  // When this session's ticket lease was last confirmed (ADR-0122).
  const fence = leaseFence()

  // The timer that writes the pane's state and sends the verdicts as prompts.
  // Made in `session.start`: a prompt cannot be submitted from under a tool hook.
  const ensurePump = (fx: Fx) => {
    if (store.hasPump) return
    store.hasPump = true
    // A reload writes the runs view on its first tick.
    markDirty(store)
    every(fx, store, FLUSH_MS, () => detach(pump(fx, store)))
  }

  // The one `tool.call` hook without a matcher. Registered before every other
  // `tool.call` hook, so a tool whose own hook never calls `next` is fenced
  // too; the fence never throws. Then a greenlift agent's tool calls become
  // the pane's live lines for its step; the call itself is never changed.
  on('tool.call', async ($: any, e: any, next: any) => {
    const fenced = await fence.check(effects($), store.router.cwd)
    if (fenced) return fenced
    if (typeof e.agentId === 'string' && store.agentDispatch.has(e.agentId)) {
      try {
        onAgentTool(store, e, await $.clock.now())
      } catch {
        // Fail open: a line not shown is never a reason to fail the call.
      }
    }
    // No `.catch` here: every step above is caught, and a `.catch` on this,
    // the outermost hook, would answer for the hooks beneath it, whose own
    // `.catch` answers their callers.
    return next(e)
  })

  on('session.start', async ($: any, e: any, next: any) => {
    const fx = effects($)
    store.sessions.add(await fx.session.id())
    // The router's state is read in the background; the first prompt waits
    // for it (routing.ts). Until then, and on any failure, nothing is routed.
    if (typeof e.cwd === 'string') store.router.cwd = e.cwd
    detach(refreshState(fx, store))
    detach(noteLostFlush(fx, store))
    // The programme the session holds, and the tail a module reload kept.
    // The launched tickets are read once the view is, so its slug is known.
    detach(readProgramme(fx, store, 'start').then(() => readLaunches(fx, store)))
    detach(restoreTail(fx, store))
    // The previous cycle's row is noted before this session's own cycle
    // starts, so the new row can never hide a promotion or a rollback.
    detach(
      (async () => {
        await noteLastCycle(fx, store)
        await startCycle(fx, store)
      })(),
    )
    // Orphaned runs are reconciled in the background; nothing is announced.
    detach(startResumeSweep(fx, store))
    // A successor intent a decide recorded and nobody launched (the session
    // ended, or the launch failed): this plugin is the only launcher.
    detach(reconcileIntents(fx, store))
    await $.tool.register({
      name: 'run',
      description:
        'Use this instead of editing files yourself for any bounded implementation or inspection task (one objective, a write scope, acceptance a command can verify): greenlift picks the model, works in an isolated worktree with native agents, verifies the result with the repository\'s checks and reports the outcome. Works in any repository; one not set up yet is set up with the person on the first run. Returns at once; the outcome arrives as a message.',
      inputSchema: {
        type: 'object',
        properties: {
          task: {
            type: 'object',
            description: RUN_CONTRACT_DESCRIPTION,
          },
          cwd: { type: 'string', description: 'The repository to work in (absolute path).' },
          workspace: {
            type: 'string',
            enum: ['auto', 'fork', 'in-place', 'isolated'],
            description:
              'Where the run works. auto (default): edit cwd in place when it is a linked git worktree, else fork it with copy-on-write dependencies. in-place is refused outside a linked worktree; isolated is a fresh worktree with every setup step.',
          },
        },
        required: ['task', 'cwd'],
      },
    })
    await $.tool.register({
      name: 'onboard',
      description:
        'Set greenlift up in a repository that has no greenlift.toml (a run reported no_policy): greenlift proposes the checks from the repository, and the person is asked to use them and to allow greenlift to run them. Returns ready, declined or not set up.',
      inputSchema: {
        type: 'object',
        properties: { cwd: { type: 'string', description: 'The repository (absolute path).' } },
        required: ['cwd'],
      },
    })
    await $.tool.register({
      name: 'trust',
      description:
        "Ask the person to allow the commands of a repository's greenlift.toml (a run reported missing_trust_grant). The person sees the exact commands. Returns ready or declined.",
      inputSchema: {
        type: 'object',
        properties: { cwd: { type: 'string', description: 'The repository (absolute path).' } },
        required: ['cwd'],
      },
    })
    await $.tool.register({
      name: 'trust_holdouts',
      description:
        "Ask the person to confirm the new or changed holdouts the holdout store declares for a repository (a run reported holdout_unconfirmed). The person sees each declaration and what changed; the sha and fingerprint shown are the ones confirmed. Returns the names confirmed.",
      inputSchema: {
        type: 'object',
        properties: { cwd: { type: 'string', description: 'The repository (absolute path).' } },
        required: ['cwd'],
      },
    })
    await $.tool.register({
      name: 'replay',
      description:
        "Replay a task's accepted greenlift run under a candidate recipe, in a scratch checkout, with native agents: one arm's result, recorded as a trial. Spends real money. Returns at once; the outcome arrives as a message.",
      inputSchema: {
        type: 'object',
        properties: {
          task: { type: 'string', description: 'The id of the task whose accepted run to replay.' },
          recipe: { type: 'string', description: 'Path to the candidate greenlift.toml.' },
          cwd: { type: 'string', description: 'The repository to work in (absolute path).' },
          design: {
            type: 'string',
            description:
              "Optional: absolute path to a markdown program design (at most 16 KiB), the input of the Haiku + design arm. Passed to greenlift as --design; greenlift refuses a missing or oversized file.",
          },
        },
        required: ['task', 'recipe', 'cwd'],
      },
    })
    await $.tool.register({
      name: 'status',
      description:
        "The phases, decisions, cost and outcome of a greenlift run by id (with run). Without run, a bounded summary {runs, more, waiting, next_offset} of this session's runs (started from this Claude Code session id): at most 10 short entries (run, phase, attempt, cost, outcome state, waiting, stalled, foreign), live or awaiting-a-person runs first, then the most recent. more counts the runs not shown, the top-level waiting counts all live or awaiting runs including those cut (an entry's own waiting is the reason text it waits on), and next_offset (present while more > 0) is the offset to pass for the next page. A run of another session is returned only when asked for by id, marked foreign: true. A run's latest output lines only with output: true.",
      inputSchema: {
        type: 'object',
        properties: {
          run: { type: 'string', description: "A run id; the bounded summary of this session's runs when left out." },
          offset: {
            type: 'number',
            description: 'With no run: how many runs to skip, to page through the summary (use next_offset from the previous reply). Default 0.',
          },
          output: {
            type: 'boolean',
            description: "Also return each run's last 40 output lines (a check's own log, often long). Off by default.",
          },
        },
      },
    })
    await $.tool.register({
      name: 'cancel',
      description:
        "Cancel a greenlift run started from this Claude Code session: a live one is told to stop, one whose driver is gone is marked cancelled. A run that has ended also has its agents still running stopped, where this plugin still knows them, one line each. Returns greenlift's one-line answer and its exit status (11: the run belongs to another live session).",
      inputSchema: {
        type: 'object',
        properties: {
          run: { type: 'string', description: 'The run id to cancel.' },
          cwd: { type: 'string', description: 'The repository (absolute path); optional.' },
        },
        required: ['run'],
      },
    })
    await $.tool.register({
      name: 'decide',
      description: DECIDE_TOOL_DESCRIPTION,
      inputSchema: DECIDE_INPUT_SCHEMA,
    })
    await $.tool.register({
      name: 'feedback',
      description: FEEDBACK_TOOL_DESCRIPTION,
      inputSchema: FEEDBACK_INPUT_SCHEMA,
    })
    // The proof the decide tool sends: minted in the background; until it
    // exists an answer records `cli`.
    detach(mintNonce(fx, store, await fx.session.id()))
    await $.command.register({
      name: 'greenlift-status',
      description: "Open the greenlift pane: this session's runs, live.",
    })
    await $.command.register({
      name: 'greenlift-routing',
      description: "Route the session model by the task (asks you; shows what it allows). '/greenlift-routing off' turns it off.",
    })
    await $.command.register({
      name: 'greenlift-learning',
      description: "Let greenlift promote what it learns automatically (asks you). '/greenlift-learning off' turns it off.",
    })
    await $.command.register({
      name: 'greenlift-flag',
      description: 'Mark the current task as wrong: greenlift moves it to a stronger model from the next request.',
    })
    ensurePump(fx)
    // Every reader of the quiet watcher's events draws (the pane, the status
    // line, the toast), so a session that draws nowhere at start (`claude
    // -p`, the SDK: `surface` null) starts none until a surface attaches. An
    // engine that does not say (`surface` absent) starts it as before.
    if (e?.surface !== null) ensureWatcher(fx, store)
    detach(sendHello(fx, store))
    every(fx, store, HELLO_EVERY_MS, () => detach(sendHello(fx, store)))
    return next(e)
  })

  // A surface that joins a session drawing nowhere yet (a phone on a headless
  // run) gets the quiet watcher then; `ensureWatcher` starts it only once.
  on('session.attach', ($: any, e: any, next: any) => {
    try {
      ensureWatcher(effects($), store)
    } catch (error) {
      // The watcher is a view's feed: its start never refuses the attach,
      // and why it did not start is kept where the watcher's own failures are.
      store.quiet.lastError = error instanceof Error ? error.message : String(error)
    }
    return next(e)
  })

  on('session.end', async ($: any, e: any, next: any) => {
    // The conversation's tail is frozen first, while its messages can still be
    // read (one read bounded at 500 ms; every write is detached); the
    // programme view of the ended session is dropped.
    // The live tail is copied before any await: a SessionStart(clear) that
    // runs during one resets it.
    const live = store.liveTail
    try {
      const fx = effects($)
      const ended: string | undefined = typeof e.sessionId === 'string' && e.sessionId !== '' ? e.sessionId : await fx.session.id()
      const now = await fx.clock.now()
      onProgrammeSessionEnd(store, String(e.reason), ended)
      if (e.reason === 'clear') await freezeTail(fx, store, ended, now, live)
      else resetLiveTail(store)
    } catch {
      // Fail open: the session ends whatever the pane could keep.
    }
    // The router's open tasks and observations go right after, at every reason.
    try {
      const fx = effects($)
      await onSessionEnd(fx, store, String(e.reason), await fx.clock.now())
    } catch {
      // Fail open: the session ends whatever the router could send.
    }
    // Detached: the session's end never waits on greenlift. A nonce left
    // behind is swept by greenlift when the next one is minted.
    try {
      if (e.reason !== 'clear' && e.reason !== 'resume') detach(endNonce(effects($), store))
    } catch {
      // Fail open.
    }
    // After this session's own work: the learning cycle, detached.
    try {
      detach(startCycle(effects($), store))
    } catch {
      // Fail open.
    }
    // /clear and /resume go on in this module under a new session id.
    if (e.reason !== 'clear' && e.reason !== 'resume') close(store)
    return next(e)
  }).catch(($: any, e: any, next: any) => {
    if (e.reason !== 'clear' && e.reason !== 'resume') close(store)
    return next(e)
  })

  on('tool.call', { tool: RUN_TOOL }, async ($: any, e: any) => {
    if (typeof e.cwd !== 'string') return { deny: 'greenlift run needs a cwd: the repository, as an absolute path.' }
    const fx = effects($)
    const task = await contractPath(fx, e.task, e.cwd, 'relative-to-cwd')
    if (task.deny) return { deny: task.deny }
    ensurePump(fx)
    const workspace = workspaceOf(e.workspace)
    if (workspace.deny) return { deny: workspace.deny }
    noteGreenliftLaunch(store)
    return { result: await startRun(fx, store, { task: task.path, cwd: e.cwd, workspace: workspace.value }) }
  })

  // Both ask the person from inside the tool call; anything that throws is
  // a refusal, never a pass.
  on('tool.call', { tool: ONBOARD_TOOL }, async ($: any, e: any) => {
    if (typeof e.cwd !== 'string') return { deny: 'greenlift onboard needs a cwd (absolute path).' }
    const fx = effects($)
    return { result: await onboardTool(fx, store, e.cwd, await fx.session.id()) }
  }).catch(() => ({ result: CONSENT_FAILED }))

  on('tool.call', { tool: TRUST_TOOL }, async ($: any, e: any) => {
    if (typeof e.cwd !== 'string') return { deny: 'greenlift trust needs a cwd (absolute path).' }
    const fx = effects($)
    return { result: await trustTool(fx, store, e.cwd, await fx.session.id()) }
  }).catch(() => ({ result: CONSENT_FAILED }))

  on('tool.call', { tool: TRUST_HOLDOUTS_TOOL }, async ($: any, e: any) => {
    if (typeof e.cwd !== 'string') return { deny: 'greenlift trust_holdouts needs a cwd (absolute path).' }
    const fx = effects($)
    return { result: await trustHoldoutsTool(fx, store, e.cwd) }
  }).catch(() => ({ result: CONSENT_FAILED }))

  // machine.toml holds the grants: the model does not write it, and is
  // told so when a Bash command names it (a reminder, not a wall: SPEC §5).
  // The same for the router's envelope: it is the person's, recorded by
  // `greenlift install --claude` or /greenlift-routing, never by the model.
  on('tool.check', { tool: ['Write', 'Edit', 'MultiEdit', 'NotebookEdit', 'Bash'] }, async ($: any, e: any, next: any) => {
    const decided = await next(e)
    const home = await $.env.get('HOME')
    const configDir = await $.env.get('GREENLIFT_CONFIG_DIR')
    const input = e.input ?? {}
    const refusal =
      learningEnvelopeGuard(e.tool, input, { home, configDir }) ??
      machineSettingsGuard(e.tool, input, { home, configDir }) ??
      routerEnvelopeGuard(e.tool, input) ??
      decideGuard(e.tool, input)
    return refusal ? { decision: 'deny', reason: refusal } : decided
  })

  on('tool.call', { tool: REPLAY_TOOL }, async ($: any, e: any) => {
    if (typeof e.task !== 'string' || typeof e.recipe !== 'string' || typeof e.cwd !== 'string') {
      return { deny: 'greenlift replay needs a task, a recipe and a cwd (all text).' }
    }
    const fx = effects($)
    noteGreenliftLaunch(store)
    ensurePump(fx)
    return { result: await startReplay(fx, store, {
      task: e.task,
      recipe: e.recipe,
      cwd: e.cwd,
      design: typeof e.design === 'string' ? e.design : undefined,
    }) }
  })

  on('tool.call', { tool: DECIDE_TOOL }, async ($: any, e: any) => decideTool(effects($), store, e)).catch(() => ({
    result: 'greenlift decide failed inside the plugin (internal error); whether the answer was recorded is unknown: check mcp__greenlift__status for the run before answering again.',
  }))

  on('tool.call', { tool: FEEDBACK_TOOL }, async ($: any, e: any) => feedbackTool(effects($), store, e)).catch(() => ({
    result: 'greenlift feedback failed inside the plugin (internal error); whether the outcome was recorded is unknown.',
  }))

  on('tool.call', { tool: STATUS_TOOL }, async ($: any, e: any) => {
    // A bad offset is refused, never read as 0: a caller paging with it
    // would get the first page back forever.
    if (e.offset !== undefined && !(Number.isInteger(e.offset) && e.offset >= 0)) {
      return { deny: `greenlift status needs \`offset\` to be a whole number of at least 0, not ${JSON.stringify(e.offset)}.` }
    }
    return {
      result: await statusOf(effects($), store, typeof e.run === 'string' ? e.run : undefined, {
        output: e.output === true,
        offset: e.offset ?? 0,
      }),
    }
  })

  on('tool.call', { tool: CANCEL_TOOL }, async ($: any, e: any) => {
    if (typeof e.run !== 'string' || e.run.length === 0) return { deny: 'greenlift cancel needs a run id.' }
    return { result: await cancelRun(effects($), store, e.run) }
  })

  on('command.run', { command: 'greenlift-status' }, async ($: any) => {
    const fx = effects($)
    if (Object.keys(store.models).length === 0) await reloadTimeline(fx, store)
    const opened = await openPane(fx, store)
    const counts = await eventsLine(fx, store)
    const withCounts = (text: string) => (counts ? `${text}\n${counts}` : text)
    if (opened.isPlaced) return { text: withCounts('greenlift pane opened.') }
    const lines = timelineLines(store, await fx.clock.now())
    return { text: withCounts(lines.length > 0 ? lines.join('\n') : 'No greenlift run is known in this session.') }
  })

  // The child's output passes through here, and what greenlift asks for in it
  // (spawn, continue, stop) is done from inside this hook: a call made from a
  // detached loop would skip this plugin's own `agent.spawn` hook, which is
  // what sets each agent's directory. Chunks are forwarded unchanged.
  on('process.spawn', async function* ($: any, e: any, next: any) {
    const child = childOf(store, e)
    if (!child) return yield* next(e)
    const fx = effects($)
    const carry = { out: '', err: '' }
    const stream = next(e)
    let step = await stream.next()
    while (!step.done) {
      await onChunk(fx, store, child, carry, step.value)
      yield step.value
      step = await stream.next()
    }
    return step.value
  })

  // Runs in the directory greenlift chose for the dispatch: the attempt's
  // worktree, the review directory, the repo. Only this plugin's own spawn
  // of a pending dispatch is touched.
  //
  // Every other spawn is the session router's (routing.ts): classified and,
  // within the envelope, given a model. greenlift's own (a pending dispatch,
  // or this plugin's own call) are never routed.
  on('agent.spawn', async ($: any, e: any, next: any) => {
    const own = greenliftSpawn(store, e, next.origin.plugin === $.plugin.name)
    if (own.cwd !== undefined) return next({ ...e, cwd: own.cwd })
    if (own.isGreenlift) return next(e)
    return routeSpawn(effects($), store, e, next, next.budget.remainingMs)
  }).catch(($: any, e: any, next: any) => {
    // After `next` the subagent exists: calling it again would start a
    // second one. Claude Code keeps the result `next` resolved to.
    if (next.called) throw next.error ?? new Error('greenlift: agent.spawn failed after the spawn')
    const own = greenliftSpawn(store, e, next.origin.plugin === $.plugin.name)
    return own.cwd !== undefined ? next({ ...e, cwd: own.cwd }) : next(e)
  })

  // The session router: the turn's first request pins the decision, every
  // request is rewritten only when the router decided for its loop and the
  // mode is on; each response's usage is recorded. Fails open to `next(e)`.
  on('turn.step', async function* ($: any, e: any, next: any) {
    const fx = effects($)
    let routed = e
    try {
      routed = await beforeStep(fx, store, e, next.budget.remainingMs)
    } catch {
      routed = e
    }
    const result = yield* next(routed)
    try {
      afterStep(store, e, result, await fx.clock.now())
    } catch {
      // Usage is a record, never a reason to fail the step.
    }
    return result
  }).catch(async function* (_$: any, e: any, next: any) {
    return yield* next(e)
  })

  // Evidence for recovery: edits, and the checks' results. The tool's own
  // answer passes unchanged.
  on('tool.call', { tool: ['Bash', ...EDIT_TOOLS] }, async ($: any, e: any, next: any) => {
    const result = await next(e)
    try {
      const fx = effects($)
      onToolResult(fx, store, e, result, await fx.clock.now())
      const isLaunches = isLaunchesCommand(e)
      if (isLaunches) noteLaunchTarget(store, e.command)
      if (isProgrammeCommand(e)) {
        const read = readProgramme(fx, store, 'command')
        detach(isLaunches ? read.then(() => readLaunches(fx, store)) : read)
      } else if (isLaunches) detach(readLaunches(fx, store))
    } catch {
      // Fail open.
    }
    return result
  }).catch(($: any, e: any, next: any) => next(e))

  on('turn.complete', async ($: any, e: any, next: any) => {
    const fx = effects($)
    onTurn(fx, store, e)
    if (e.agentId === undefined) detach(readLiveTail(fx, store))
    try {
      onTurnComplete(fx, store, e, await fx.clock.now())
    } catch {
      // Fail open.
    }
    return next(e)
  })

  // Hidden from the model; fails closed. While this module resumes its own
  // agent the type is let through, or Claude Code refuses the resume.
  on('agent.offer', (_$: any, e: any, next: any) =>
    isGreenliftType(e.agent) && store.resuming === 0 ? { isOffered: false } : next(e),
  ).catch((_$: any, e: any, next: any) => (isGreenliftType(e.agent) ? { isOffered: false } : next(e)))

  // A stop is told which run to cancel; a message keeps the general text.
  const denyOf = (tool: string, target: string): string =>
    tool === 'TaskStop' ? taskStopDenyMessage(runOfAgent(store, target)) : DENY_MESSAGE
  // The model may not message or stop a greenlift agent; this module may.
  on('tool.call', { tool: ['SendMessage', 'TaskStop'] }, async ($: any, e: any, next: any) => {
    if (next.origin.plugin === $.plugin.name) return next(e)
    const target = String(e.tool === 'SendMessage' ? e.to : e.task_id)
    // The store is read first, and a list that throws is caught here: when
    // this hook threw, the call reached the tool whatever the .catch below
    // answered (f25, measured in `claude plugin test` on 2.1.331).
    if (store.agentDispatch.has(target)) return { deny: denyOf(e.tool, target) }
    let addresses: Set<string>
    try {
      addresses = greenliftAddresses(await $.agent.list(), $.plugin.name)
    } catch {
      return next(e)
    }
    return addresses.has(target) ? { deny: denyOf(e.tool, target) } : next(e)
  }).catch(($: any, e: any, next: any) => {
    const target = String(e.tool === 'SendMessage' ? e.to : e.task_id)
    return store.agentDispatch.has(target) ? { deny: denyOf(e.tool, target) } : next(e)
  })

  // greenlift's agents' completion notices are for greenlift; any other prompt,
  // one that only mentions an id included, is kept.
  on('prompt.submit', async ($: any, e: any, next: any) => {
    if (e.origin?.kind !== 'task-notification') {
      // Whether this plugin submitted it is read before onPersonPrompt
      // consumes the mark.
      const isOwn = typeof e.text === 'string' && store.ownPrompts.has(e.text)
      // Kept before any filter: the decide tool reads the person's words.
      if (!isOwn && PERSON_ORIGINS.has(e.origin?.kind) && typeof e.text === 'string') {
        try {
          store.lastPersonPrompt = { text: e.text, at: await $.clock.now() }
        } catch {
          // Fail open: no quote can then be checked, and none is accepted.
        }
      }
      onPersonPrompt(store, e.text)
      // The first prompt after a clear or resume may come from a plugin that
      // relays the session's opening request; it is classified like a typed one.
      const isRelayedOpening = store.router.isOpeningWindow && e.origin?.kind === 'plugin' && !isOwn
      if (!isOwn) store.router.isOpeningWindow = false
      if ((isRelayedOpening || (!isOwn && PERSON_ORIGINS.has(e.origin?.kind))) && typeof e.text === 'string') {
        try {
          await onPrompt(effects($), store, e.text)
        } catch {
          // Fail open: the prompt goes on unrouted.
        }
      }
      return next(e)
    }
    const ids = new Set(store.agentDispatch.keys())
    for (const id of greenliftAddresses(await $.agent.list(), $.plugin.name)) ids.add(id)
    return isGreenliftNotification(e.text, ids) ? { drop: 'greenlift agent notification' } : next(e)
  })

  // The routing rule as a section of the system prompt: a note attached to
  // the person's prompt reaches the model but is read as a hook's aside.
  // Only for a Claude model: another model's session cannot lift the rule.
  // The event names the model the prompt is composed for; none named is an
  // unknown model, which keeps the rule.
  on('prompt.compose', async (_$: any, e: any, next: any) => withRoutingSection(await next(e), e?.promptModel))

  on('command.run', { command: 'greenlift-routing' }, async ($: any, e: any) => ({
    text: await routingCommand(effects($), store, typeof e?.args === 'string' ? e.args : ''),
  })).catch(() => ({ text: 'greenlift could not change session routing (internal error). Nothing was written.' }))

  on('command.run', { command: 'greenlift-learning' }, async ($: any, e: any) => ({
    text: await learningCommand(effects($), store, typeof e?.args === 'string' ? e.args : ''),
  })).catch(() => ({ text: 'greenlift could not change automatic promotion (internal error). Nothing was written.' }))

  on('command.run', { command: 'greenlift-flag' }, async ($: any) => ({
    text: await flag(effects($), store),
  })).catch(() => ({ text: 'greenlift could not flag the task (internal error).' }))

  on('ui.render', { component: 'Pane', requestId: 'greenlift' }, ($: any, e: any) =>
    renderPane(effects($), store, e, async () => {
      // `[ hide ]` on the pre-clear tail: gone from the pane and the status line.
      const fx = effects($)
      await hideTail(fx, store, await fx.clock.now())
      await flush(fx, store)
    }),
  )

  // The permission mode rides every classic hook input; the prompt is the
  // freshest reading before a consent tool runs (the mode can change mid-session).
  on('classic.UserPromptSubmit', async ($: any, e: any, next: any) => {
    sessionState.queue(effects($), 'UserPromptSubmit', e)
    if (typeof e.permission_mode === 'string') store.permissionMode = e.permission_mode
    return next(e)
  })

  // The session's own state, for `greenlift programme watch` (t26).
  on('classic.Stop', async ($: any, e: any, next: any) => sessionState.onEvent(effects($), 'Stop', e, next))
  on('classic.Notification', async ($: any, e: any, next: any) => sessionState.onEvent(effects($), 'Notification', e, next))
  on('classic.PreToolUse', async ($: any, e: any, next: any) => sessionState.onEvent(effects($), 'PreToolUse', e, next))
  on('classic.PostToolUse', async ($: any, e: any, next: any) => sessionState.onEvent(effects($), 'PostToolUse', e, next))
  on('classic.SessionEnd', async ($: any, e: any, next: any) => sessionState.onEvent(effects($), 'SessionEnd', e, next))

  // After /clear, /resume or /branch the module's buffers may be gone or stale.
  on('classic.SessionStart', async ($: any, e: any, next: any) => {
    sessionState.queue(effects($), 'SessionStart', e)
    if (typeof e.permission_mode === 'string') store.permissionMode = e.permission_mode
    if (e.source === 'clear' || e.source === 'resume' || e.source === 'fork') {
      const fx = effects($)
      resetLiveTail(store)
      detach(readProgramme(fx, store, e.source as ReadSource).then(() => readLaunches(fx, store)))
      await reloadTimeline(fx, store)
    }
    return next(e)
  })
}
