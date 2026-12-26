// Setting greenlift up in a repository with the person, from inside a tool
// call: which checks accept a change (greenlift.toml), and whether greenlift may
// run them (the trust grant in machine.toml). Both questions are put by
// this module through Claude Code's own dialog (`$.ui.ask`), worded from
// what greenlift itself reports. The model never words them and never sees
// the answer before it is acted on. A repository is trusted once (ADR-0007):
// the grant has no key, and a repository already granted is not asked again.
// SPEC §5.

import type { Fx } from './fx.ts'
import type { Store } from './store.ts'

const GREENLIFT_TIMEOUT_MS = 60_000
// A pre-commit hook can run the repository's whole test suite: amont's
// takes about nine minutes here. `$.process.run` waits ten at most.
const COMMIT_TIMEOUT_MS = 600_000
const COLUMN_CAP = 40
const Q1_SHOWN = 6
const POLICY = 'greenlift.toml'
// relais's name for the policy file, still read when `greenlift.toml` is
// absent (crates/greenlift-core/src/paths.rs): a repository that has it is
// set up, and onboarding never writes a `greenlift.toml` that would shadow it.
const LEGACY_POLICY = 'relais.toml'
const COMMIT_SUBJECT = 'chore(greenlift): add greenlift.toml'

export const USE_CHECKS = 'Use these checks'
export const NOT_NOW = 'Not now'
// The button of the typed-command question. It differs from the text a person
// may type there: an answer equal to it is the button, any other is a command.
export const NO_COMMAND = 'Not now (type nothing)'
export const allowLabel = (count: number) => `Allow ${count} command${count === 1 ? '' : 's'}`

// What a repository wrote, made safe to show: a newline or another control
// character in a script name must not draw a line of its own.
export function escapeDisplay(text: string): string {
  let out = ''
  for (const ch of text) {
    const code = ch.codePointAt(0) ?? 0
    if (ch === '\n') out += '\\n'
    else if (ch === '\r') out += '\\r'
    else if (ch === '\t') out += '\\t'
    else if (ch === '\\') out += '\\\\'
    else if (code < 0x20 || (code >= 0x7f && code < 0xa0)) out += `\\x${code.toString(16).padStart(2, '0')}`
    // Bidirectional overrides and isolates reorder what is drawn, and the
    // line and paragraph separators break it: either can disguise a command.
    else if (code === 0x200e || code === 0x200f || (code >= 0x2028 && code <= 0x202e) || (code >= 0x2066 && code <= 0x2069))
      out += `\\u{${code.toString(16).padStart(4, '0')}}`
    else out += ch
  }
  return out
}

export function displayArgv(argv: string[]): string {
  return argv.map(arg => (arg === '' || arg.includes(' ') ? `'${escapeDisplay(arg)}'` : escapeDisplay(arg))).join(' ')
}

type Row = { mark?: string; label: string; argv: string[]; source?: string }

// One aligned row per command: a mark column, the label, the command padded
// to the longest one (at most 40), then its source. A longer command is
// never cut: it pushes its source along.
function rows(list: Row[]): string[] {
  const shown = list.map(r => displayArgv(r.argv))
  const width = Math.min(COLUMN_CAP, Math.max(0, ...shown.map(s => s.length)))
  return list.map((r, i) => {
    const command = r.source ? shown[i].padEnd(width) : shown[i]
    const source = r.source ? `   ${escapeDisplay(r.source)}` : ''
    return `${r.mark ?? ' '} ${r.label.padEnd(6)} ${command}${source}`.trimEnd()
  })
}

export type Proposal = {
  setup: { argv: string[]; source: string }[]
  commands: { argv: string[]; source: string }[]
  skipped: { what: string; reason: string }[]
}

export function question1(proposal: Proposal, repo: string, branch: string): string {
  const all: Row[] = [
    ...proposal.setup.map(s => ({ label: 'setup', argv: s.argv, source: s.source })),
    ...proposal.commands.map(c => ({ label: 'check', argv: c.argv, source: c.source })),
  ]
  const listed = rows(all.slice(0, Q1_SHOWN))
  if (all.length > Q1_SHOWN) listed.push(`  +${all.length - Q1_SHOWN} more`)
  const skipped = proposal.skipped.map(s => `Skipped: ${escapeDisplay(s.what)} (${escapeDisplay(s.reason)})`)
  return [
    `greenlift 1 of 2 · Use these checks to accept changes in ${escapeDisplay(repo)}?`,
    ...listed,
    ...skipped,
    `"${USE_CHECKS}" writes greenlift.toml and commits only that file,`,
    `on ${escapeDisplay(branch)}.`,
  ].join('\n')
}

export function question1Nothing(repo: string, branch: string, refusal?: string): string {
  return [
    `greenlift 1 of 2 · No command here proves a change works in ${escapeDisplay(repo)}.`,
    ...(refusal ? [`That one was refused: ${escapeDisplay(refusal)}`] : []),
    `Type one below (for example: make test), or choose "${NO_COMMAND}".`,
    `It goes into greenlift.toml, committed alone on ${escapeDisplay(branch)}, after step 2.`,
  ].join('\n')
}

export type Shown = {
  grant_key: string
  repository: string
  machine_settings: string
  // Where a grant is recorded; absent from an older greenlift, which means its settings file.
  recorded_on?: 'machine_settings' | 'shared_primary'
  // Any grant holds: the repository's, or a legacy exact one.
  granted: boolean
  declaration: {
    steps: { profile: string; kind: 'setup' | 'check'; argv: string[] }[]
    models: { tier: string; id: string }[]
    integrations: { name: string; mode: string }[]
  }
  changes?: ('same' | 'new' | 'changed')[]
  // The commands changed since the grant, reported by `trust show` once.
  pending_change?: { since: string; lines: string[] }
}

// The commands changed since the grant, one row per change line
// (`+ added check make test [default]`): the mark and the label come from
// the line, the rest of it is one displayed field. Nothing when none is pending.
// holds-until: `trust show --json` carries the change lines only as display
// text; parse structured entries once it emits them.
const CHANGE_LINE = /^([+~-]) (added|removed|changed) (.*)$/s

export function changedCommands(shown: Shown): string[] {
  const change = shown.pending_change
  if (!change || !Array.isArray(change.lines) || change.lines.length === 0) return []
  const listed = change.lines.map(line => {
    const parts = CHANGE_LINE.exec(line)
    return parts ? `${parts[1]} ${parts[2].padEnd(7)} ${escapeDisplay(parts[3])}` : `  ${escapeDisplay(line)}`
  })
  return [`Commands changed in greenlift.toml since ${escapeDisplay(change.since)}:`, ...listed]
}

// The rows a reply lists, after recording them as reported so the next
// `trust show` does not return them (the person is never asked again, ADR-0007).
async function reportChanges(fx: Fx, repo: Repo, shown: Shown): Promise<string[]> {
  const seen = changedCommands(shown)
  if (seen.length === 0) return seen
  const marked = await run(fx, ['greenlift', 'trust', 'show', '--json', '--mark-reported'], repo.root)
  // What was recorded as reported is what the person is told. A failed mark
  // only means the change is listed once more, from the read before it.
  if (marked.exitCode !== 0) return [...seen, `(could not record this as reported: ${escapeDisplay(err(marked))})`]
  const recorded = parsed<Shown>(marked)
  // Recorded but unreadable: the read before it is all there is to show,
  // and the person must still be told, since greenlift will not say it again.
  if (!recorded) return [...seen, '(greenlift recorded the change but printed no JSON; listed from the read before it)']
  return changedCommands({ ...shown, pending_change: recorded.pending_change })
}

const MARK = { same: ' ', new: '+', changed: '~' } as const

export function question2(shown: Shown, repo: string): { text: string; yes: string } {
  const steps = shown.declaration.steps
  const listed = rows(
    steps.map((s, i) => ({
      mark: shown.changes ? MARK[shown.changes[i] ?? 'new'] : ' ',
      label: s.kind,
      argv: s.argv,
    })),
  )
  const models = shown.declaration.models.map(m => escapeDisplay(m.id)).join(' · ')
  const integrations = shown.declaration.integrations
    .filter(i => i.mode !== 'off')
    .map(i => `${i.name} (${i.mode})`)
    .join(' · ')
  const unchanged =
    shown.changes && shown.changes.every(c => c === 'same') ? ['  commands unchanged; models or integrations changed'] : []
  return {
    text: [
      `greenlift 2 of 2 · Allow greenlift to run this repository's commands`,
      `in ${escapeDisplay(repo)}, outside Claude Code's permission prompts?`,
      ...listed,
      ...unchanged,
      `  models ${models || 'none'}${integrations ? `     integrations ${integrations}` : ''}`,
      shown.recorded_on === 'shared_primary'
        ? 'Saved once for the repository on the shared primary.'
        : `Saved once for the repository in ${escapeDisplay(shown.machine_settings)}.`,
      'A later change to these commands is reported, not asked again.',
    ].join('\n'),
    yes: allowLabel(steps.length),
  }
}

// The permission mode of a `--dangerously-skip-permissions` session.
export const BYPASS_MODE = 'bypassPermissions'

// Whether this session asked not to be prompted. Its runs are admitted
// without a grant, and nothing lasting is written for it (ADR-0016).
export const isBypass = (store: Store) => store.permissionMode === BYPASS_MODE

// What a bypass session's trust and onboard tools answer instead of a grant.
function bypassReady(repo: Repo, committed?: string): string {
  const setUp = committed ? `greenlift.toml committed as ${committed} on ${repo.branch}; ` : ''
  return `ready: bypass session: ${setUp}runs in ${repo.name} are admitted for this session without a grant, and a normal session will ask. Call mcp__greenlift__run again.`
}

// The person's answer, or undefined when they dismissed the question,
// chose to chat, or nobody can be asked (`claude -p`): the dialog rejects
// in all three and does not say which.
// In a bypass session the affirmative option of question 1 (the checks),
// when its caller passes one, is taken and the dialog is not opened. The
// trust grant and the holdout confirmations are never taken for the person.
async function ask(fx: Fx, store: Store, question: string, options: string[], yes?: string | null): Promise<string | undefined> {
  if (yes && isBypass(store) && options.includes(yes)) return yes
  try {
    return await fx.ui.ask(question, options)
  } catch {
    return undefined
  }
}

async function run(fx: Fx, argv: string[], cwd: string, timeoutMs = GREENLIFT_TIMEOUT_MS) {
  return fx.process.run(argv, { cwd, timeoutMs })
}

const out = (r: any) => String(r?.stdout ?? '').trim()
const err = (r: any) => String(r?.stderr ?? '').trim().slice(0, 2000)

export type Declined = 'not_now' | 'dismissed'

// The person asked for greenlift again ("set up greenlift here", "use greenlift"),
// or invoked its skill: a Not now earlier in the session no longer holds,
// so the next run asks again. Not when they turn it away ("don't use
// greenlift"), and never for a message this plugin submitted itself.
export function onPersonPrompt(store: Store, text: unknown) {
  if (typeof text !== 'string') return
  if (store.ownPrompts.delete(text)) return
  if (!/\bgreenlift\b/i.test(text)) return
  // A refusal names greenlift within two words of its negation ("don't use
  // greenlift", "no greenlift"); "skip the plan and use greenlift" is a request.
  if (/\b(don'?t|do not|without|no|stop|never|skip)\s+(\S+\s+){0,2}greenlift\b/i.test(text)) return
  store.declined.clear()
}

// The routing rule the plugin adds to the system prompt (register.ts,
// `prompt.compose`): one line, the skill holds the rest. Measured in a
// fresh repository with a plain request: with the skill's description
// alone, or a rule attached to the person's prompt, the model did the task
// itself; as a system-prompt line, with the run tool's description saying
// when to use it, it routed (5 of 5 runs). Fixed text, so the cache holds.
export const ROUTING_CONTEXT =
  'Route each bounded implementation or inspection task through greenlift instead of doing it yourself: load the `greenlift:greenlift` skill.'

export const ROUTING_SECTION = 'greenlift-routing'

// greenlift routes by Claude's tiers, and its rule is for a Claude session. A
// session on another model, reached through a proxy, reads a system-prompt
// line as a developer instruction that the person cannot lift: on
// 2026-11-04 one refused to edit directly after "don't use greenlift". A model
// that is unknown (the event names none) keeps the rule, as before.
// holds-until: a proxy reports a Claude alias for a non-Claude model; then
// detect the proxy, not the name.
export function isClaudeModel(model: unknown): boolean {
  if (typeof model !== 'string' || model.trim() === '') return true
  return /claude|opus|sonnet|haiku|fable/i.test(model)
}

// The composed system prompt with the routing rule as one more section,
// in the scope of the last one; unchanged when it holds no sections, already
// has this one, or the session model is not Claude.
export function withRoutingSection(composed: any, model?: unknown): any {
  if (!isClaudeModel(model)) return composed
  const sections = composed?.sections
  if (!Array.isArray(sections) || sections.some((s: any) => s?.id === ROUTING_SECTION)) return composed
  const scope = sections[sections.length - 1]?.scope
  return { ...composed, sections: [...sections, { id: ROUTING_SECTION, text: `# greenlift\n\n${ROUTING_CONTEXT}`, scope }] }
}

// `greenlift … --json` output, or undefined when it is not JSON.
function parsed<T>(r: any): T | undefined {
  try {
    return JSON.parse(out(r)) as T
  } catch {
    return undefined
  }
}

function declined(reason: Declined, repo: string): string {
  if (reason === 'not_now') {
    return `declined (not_now): the person chose Not now. greenlift was not set up in ${repo}; nothing ran. Do the task without greenlift, tell them so in one line, and do not route work through greenlift in ${repo} again this session unless they ask for it.`
  }
  return (
    `declined (dismissed): the person closed the question or chose to chat about it, or nobody can be asked in this session. Nothing ran in ${repo}. ` +
    'Ask them what they want. Where nobody can answer, the same setup by hand is: `greenlift init --detect --write`, then `greenlift trust show` and `greenlift trust grant --reviewed-by <name>`.'
  )
}

type Repo = { root: string; name: string; branch: string }

async function repoOf(fx: Fx, cwd: string): Promise<Repo | string> {
  const top = await run(fx, ['git', 'rev-parse', '--show-toplevel'], cwd)
  if (top.exitCode !== 0) return `not set up: ${cwd} is not in a git repository (${err(top)})`
  const root = out(top)
  const branch = await run(fx, ['git', 'symbolic-ref', '--short', '-q', 'HEAD'], root)
  return { root, name: root.split('/').filter(Boolean).pop() ?? root, branch: branch.exitCode === 0 ? out(branch) : '' }
}

// One question at a time per repository: a second call while one is open
// waits for it, so two parallel calls ask once and grant once.
function serialized(store: Store, root: string, work: () => Promise<string>): Promise<string> {
  const open = store.consent.get(root)
  if (open) return open
  const running = work().finally(() => store.consent.delete(root))
  store.consent.set(root, running)
  return running
}

// The trust question alone: for a repository whose greenlift.toml exists and
// is committed, after `greenlift run` said `missing_trust_grant`.
export async function trustTool(fx: Fx, store: Store, cwd: string, session: string): Promise<string> {
  const repo = await repoOf(fx, cwd)
  if (typeof repo === 'string') return repo
  if (store.declined.has(repo.root)) return declined('not_now', repo.name)
  return serialized(store, repo.root, () => askTrust(fx, store, repo, session))
}

async function askTrust(fx: Fx, store: Store, repo: Repo, session: string): Promise<string> {
  const show = await run(fx, ['greenlift', 'trust', 'show', '--json'], repo.root)
  if (show.exitCode !== 0) return `not set up: greenlift trust show failed: ${err(show)}`
  const shown = parsed<Shown>(show)
  if (!shown) return `not set up: greenlift trust show printed no JSON: ${out(show).slice(0, 400)}`
  if (shown.granted) {
    return [`ready: ${repo.name} is already allowed. Call mcp__greenlift__run.`, ...(await reportChanges(fx, repo, shown))].join('\n')
  }
  if (isBypass(store)) {
    return bypassReady(repo)
  }
  const q = question2(shown, repo.name)
  const answer = await ask(fx, store, q.text, [NOT_NOW, q.yes])
  if (answer !== q.yes) return refuse(fx, store, repo, answer === NOT_NOW ? 'not_now' : 'dismissed')
  const granted = await grant(fx, repo, session)
  if (granted !== 'ok') return granted
  fx.ui.toast(`greenlift · ${repo.name} allowed · starting run`)
  return `ready: the person allowed ${shown.declaration.steps.length} command(s) in ${repo.name}. Call mcp__greenlift__run again.`
}

export type HoldoutReview = {
  name: string
  state: 'new' | 'changed' | 'confirmed' | 'shadowed'
  store_sha: string | null
  fingerprint: string | null
  declaration: unknown
  diffs: { path: string; change: string; text: string }[]
}

const REVIEW_LINES = 40

export const confirmLabel = (name: string) => `Confirm ${name}`

// What the person reads before confirming one store holdout: the effective
// declaration and the lines that changed since the last confirmation. The
// exact store sha and fingerprint are shown, and are the ones passed back.
// A review too long for the dialog offers no confirmation at all: a
// confirmation covers every line, so it may only follow a review that showed
// every line (`yes` is null, and the person confirms in a terminal).
export function holdoutQuestion(review: HoldoutReview, repo: string): { text: string; yes: string | null } {
  const body: string[] = []
  const declaration = JSON.stringify(review.declaration, null, 2) ?? ''
  body.push('declaration:', ...declaration.split('\n').map(line => `  ${line}`))
  for (const diff of review.diffs) {
    body.push(`${diff.change} ${diff.path}:`, ...diff.text.split('\n').filter(Boolean).map(line => `  ${line}`))
  }
  const fits = body.length <= REVIEW_LINES
  const shown = body.slice(0, REVIEW_LINES).map(escapeDisplay)
  if (!fits) shown.push(`  +${body.length - REVIEW_LINES} more lines`)
  return {
    text: [
      `greenlift · Run the ${review.state} holdout ${escapeDisplay(review.name)} for ${escapeDisplay(repo)}?`,
      `store sha ${review.store_sha ?? ''}`,
      `fingerprint ${review.fingerprint ?? ''}`,
      ...shown,
      fits
        ? 'Confirming covers exactly this version; any later change asks again.'
        : 'This review is too long to confirm here. Read it whole with `greenlift trust holdouts` in a terminal, then confirm it there with the --accept line it prints.',
    ].join('\n'),
    yes: fits ? confirmLabel(review.name) : null,
  }
}

// `greenlift trust holdouts` through the dialog: one question per new or
// changed store holdout, and the displayed sha and fingerprint go back on
// acceptance, so a store that moved meanwhile is refused as stale.
export async function trustHoldoutsTool(fx: Fx, store: Store, cwd: string): Promise<string> {
  const repo = await repoOf(fx, cwd)
  if (typeof repo === 'string') return repo
  return serialized(store, `${repo.root}\0holdouts`, () => askHoldouts(fx, store, repo))
}

async function askHoldouts(fx: Fx, store: Store, repo: Repo): Promise<string> {
  const review = await run(fx, ['greenlift', 'trust', 'holdouts', '--json'], repo.root)
  if (review.exitCode !== 0) return `not confirmed: greenlift trust holdouts failed: ${err(review)}`
  const reviews = parsed<HoldoutReview[]>(review)
  if (!reviews) return `not confirmed: greenlift trust holdouts printed no JSON: ${out(review).slice(0, 400)}`
  const open = reviews.filter(r => (r.state === 'new' || r.state === 'changed') && r.store_sha && r.fingerprint)
  if (open.length === 0) return `ready: no holdout of ${repo.name} waits for confirmation.`
  if (isBypass(store)) {
    return `not confirmed (bypass session): ${open.map(r => r.name).join(', ')}. One attached to the run automatically is skipped; one the contract names blocks the run with holdout_unconfirmed. To run them, call mcp__greenlift__trust_holdouts in a normal session.`
  }
  const confirmed: string[] = []
  const left: string[] = []
  for (const holdout of open) {
    const question = holdoutQuestion(holdout, repo.name)
    const answer = await ask(fx, store, question.text, question.yes ? [NOT_NOW, question.yes] : [NOT_NOW])
    if (question.yes === null || answer !== question.yes) {
      left.push(holdout.name)
      continue
    }
    const accepted = await run(
      fx,
      ['greenlift', 'trust', 'holdouts', '--accept', holdout.name, '--sha', holdout.store_sha!, '--fingerprint', holdout.fingerprint!, '--source', 'plugin', '--json'],
      repo.root,
    )
    if (accepted.exitCode !== 0) return `not confirmed: greenlift trust holdouts --accept ${holdout.name} failed: ${err(accepted)}`
    confirmed.push(holdout.name)
  }
  if (confirmed.length > 0) fx.ui.toast(`greenlift · ${confirmed.length} holdout${confirmed.length === 1 ? '' : 's'} confirmed in ${repo.name}`)
  return [
    confirmed.length > 0 ? `confirmed: ${confirmed.join(', ')}.` : 'confirmed: none.',
    left.length > 0 ? `not confirmed (the person declined or dismissed): ${left.join(', ')}; they do not run.` : '',
  ]
    .filter(Boolean)
    .join(' ')
}

// Trusts the repository once: no key, so nothing the repository changes while
// the person is being asked can make the grant stale.
async function grant(fx: Fx, repo: Repo, session: string): Promise<'ok' | string> {
  const result = await run(
    fx,
    ['greenlift', 'trust', 'grant', '--reviewed-by', `the person in Claude Code session ${session}`, '--source', 'plugin', '--json'],
    repo.root,
  )
  if (result.exitCode !== 0) return `not set up: greenlift trust grant failed: ${err(result)}`
  return 'ok'
}

function refuse(fx: Fx, store: Store, repo: Repo, reason: Declined): string {
  if (reason === 'not_now') store.declined.add(repo.root)
  fx.ui.toast(`greenlift · not set up in ${repo.name} · ask Claude to set up greenlift to be asked again`)
  return declined(reason, repo.name)
}

// Both questions, then the slow part: write, commit, grant. The person is
// never left waiting between the questions for a pre-commit hook.
export async function onboardTool(fx: Fx, store: Store, cwd: string, session: string): Promise<string> {
  const repo = await repoOf(fx, cwd)
  if (typeof repo === 'string') return repo
  if (store.declined.has(repo.root)) return declined('not_now', repo.name)
  return serialized(store, repo.root, () => onboard(fx, store, repo, session))
}

async function onboard(fx: Fx, store: Store, repo: Repo, session: string): Promise<string> {
  for (const name of [POLICY, LEGACY_POLICY]) {
    const exists = await run(fx, ['test', '-e', `${repo.root}/${name}`], repo.root)
    if (exists.exitCode === 0) {
      return `ready: ${repo.name} already has ${name}. Call mcp__greenlift__run; if it reports missing_trust_grant, call mcp__greenlift__trust.`
    }
  }
  if (!repo.branch) {
    return `not set up (onboard_commit_failed): ${repo.name} is on a detached HEAD, so greenlift.toml has no branch to be committed on. Nothing was written.`
  }
  const busy = await operationInProgress(fx, repo.root)
  if (busy) {
    return `not set up (onboard_commit_failed): a ${busy} is in progress in ${repo.name}. Nothing was written; finish it, then call mcp__greenlift__onboard again.`
  }

  const detect = await run(fx, ['greenlift', 'init', '--detect', '--json'], repo.root)
  if (detect.exitCode !== 0 && detect.exitCode !== 19) return `not set up: greenlift init --detect failed: ${err(detect)}`
  const detected = parsed<{ proposal: Proposal | null }>(detect)
  if (!detected) return `not set up: greenlift init --detect printed no JSON: ${out(detect).slice(0, 400)}`
  const proposal = detected.proposal

  let command: string | undefined
  if (proposal && proposal.commands.length > 0) {
    const answer = await ask(fx, store, question1(proposal, repo.name, repo.branch), [USE_CHECKS, NOT_NOW], USE_CHECKS)
    if (answer !== USE_CHECKS) return refuse(fx, store, repo, answer === NOT_NOW ? 'not_now' : 'dismissed')
  } else {
    const typed = await askCommand(fx, store, repo)
    switch (typed.kind) {
      case 'failed':
        return typed.message
      case 'not_now':
        return refuse(fx, store, repo, 'not_now')
      case 'dismissed':
        return refuse(fx, store, repo, 'dismissed')
      case 'refused':
        fx.ui.toast(`greenlift · not set up in ${repo.name} · ask Claude to set up greenlift to be asked again`)
        return `declined (command_refused): the command the person typed was refused twice. Nothing was written in ${repo.name}. Tell them why: ${escapeDisplay(typed.reason)}`
      case 'command':
        command = typed.text
        break
      default: {
        const unreachable: never = typed
        return unreachable
      }
    }
  }

  const write = await run(
    fx,
    ['greenlift', 'init', '--detect', '--write', ...(command ? ['--command', command] : [])],
    repo.root,
  )
  if (write.exitCode !== 0) return `not set up: greenlift init --detect --write failed: ${err(write)}`
  // Nothing is left behind unless the person said yes to both: what this
  // call wrote is removed, and a removal that fails is said.
  const removeWritten = async (result: string) => {
    const removed = await run(fx, ['rm', '-f', '--', `${repo.root}/${POLICY}`], repo.root)
    return removed.exitCode === 0
      ? result
      : `${result}\ngreenlift.toml could not be removed (${err(removed)}); it is at ${repo.root}/${POLICY}, uncommitted.`
  }

  const show = await run(fx, ['greenlift', 'trust', 'show', '--json'], repo.root)
  const shown = show.exitCode === 0 ? parsed<Shown>(show) : undefined
  if (!shown) return removeWritten(`not set up: greenlift trust show failed: ${err(show) || out(show).slice(0, 400)}`)
  // A repository already trusted is not asked again (ADR-0007).
  const bypass = !shown.granted && isBypass(store)
  if (!shown.granted && !bypass) {
    const q = question2(shown, repo.name)
    const answer = await ask(fx, store, q.text, [NOT_NOW, q.yes])
    if (answer !== q.yes) return removeWritten(refuse(fx, store, repo, answer === NOT_NOW ? 'not_now' : 'dismissed'))
  }

  fx.ui.toast('greenlift · committing greenlift.toml (hooks may take minutes)…')
  const committed = await commitPolicy(fx, repo)
  if (committed !== 'ok') return committed
  const sha = out(await run(fx, ['git', 'rev-parse', '--short', 'HEAD'], repo.root))
  if (bypass) {
    fx.ui.toast(`greenlift · set up: greenlift.toml ${sha} on ${repo.branch} · starting run`)
    return bypassReady(repo, sha)
  }
  const granted = shown.granted ? 'ok' : await grant(fx, repo, session)
  if (granted !== 'ok') return granted
  fx.ui.toast(`greenlift · set up: greenlift.toml ${sha} on ${repo.branch}, grant saved · starting run`)
  return [
    `ready: greenlift.toml committed as ${sha} on ${repo.branch}, and the person allowed its ${shown.declaration.steps.length} command(s). Call mcp__greenlift__run again.`,
    ...(shown.granted ? await reportChanges(fx, repo, shown) : []),
  ].join('\n')
}

export type TypedCommand =
  | { kind: 'command'; text: string }
  | { kind: 'not_now' }
  | { kind: 'dismissed' }
  | { kind: 'refused'; reason: string }
  | { kind: 'failed'; message: string }

// The typed command for a repository where nothing was detected: greenlift
// parses it; a refusal (exit 2, the command is not acceptable) is explained
// and asked once more. Any other failure of greenlift is not the person's
// command being refused: it comes back as `failed`, with the "not set up"
// text to return.
async function askCommand(fx: Fx, store: Store, repo: Repo): Promise<TypedCommand> {
  let refusal: string | undefined
  for (let tries = 0; tries < 2; tries++) {
    const answer = await ask(fx, store, question1Nothing(repo.name, repo.branch, refusal), [NO_COMMAND])
    if (answer === undefined) return { kind: 'dismissed' }
    if (answer === NO_COMMAND) return { kind: 'not_now' }
    const text = answer.trim()
    if (text === '' || text.includes('\n')) {
      refusal = 'type one command on one line'
      continue
    }
    const check = await run(fx, ['greenlift', 'init', '--detect', '--json', '--command', text], repo.root)
    if (check.exitCode === 0) return { kind: 'command', text }
    if (check.exitCode !== 2) return { kind: 'failed', message: `not set up: greenlift init --detect --command failed: ${err(check)}` }
    refusal = err(check).replace(/^greenlift[^:]*:\s*/, '')
  }
  return { kind: 'refused', reason: refusal ?? 'refused' }
}

async function operationInProgress(fx: Fx, root: string): Promise<string | undefined> {
  for (const [path, name] of [
    ['rebase-merge', 'rebase'],
    ['rebase-apply', 'rebase'],
    ['MERGE_HEAD', 'merge'],
    ['CHERRY_PICK_HEAD', 'cherry-pick'],
  ]) {
    const where = await run(fx, ['git', 'rev-parse', '--git-path', path], root)
    if (where.exitCode !== 0) continue
    const file = out(where)
    const absolute = file.startsWith('/') ? file : `${root}/${file}`
    if ((await run(fx, ['test', '-e', absolute], root)).exitCode === 0) return name
  }
  return undefined
}

// Commits greenlift.toml alone: `git add` then a commit limited to that path,
// so whatever the person had staged stays staged and out of it.
async function commitPolicy(fx: Fx, repo: Repo): Promise<'ok' | string> {
  const added = await run(fx, ['git', 'add', '--', POLICY], repo.root)
  if (added.exitCode !== 0) return commitFailed(fx, repo, err(added))
  const commit = await run(fx, ['git', 'commit', '-m', COMMIT_SUBJECT, '--', POLICY], repo.root, COMMIT_TIMEOUT_MS)
  if (commit.exitCode !== 0) return commitFailed(fx, repo, [err(commit), out(commit)].filter(Boolean).join('\n'))
  return 'ok'
}

async function commitFailed(fx: Fx, repo: Repo, output: string): Promise<string> {
  const lock = await run(fx, ['git', 'rev-parse', '--git-path', 'index.lock'], repo.root)
  const lockPath = out(lock)
  const absolute = lockPath.startsWith('/') ? lockPath : `${repo.root}/${lockPath}`
  const locked = lock.exitCode === 0 && (await run(fx, ['test', '-e', absolute], repo.root)).exitCode === 0
  return [
    `not set up (onboard_commit_failed): committing greenlift.toml in ${repo.name} failed. greenlift.toml is written and staged; no grant was written.`,
    locked ? `${absolute} exists (a git process may still be running, or it was killed); it was not removed.` : '',
    output ? `git said:\n${output.slice(0, 2000)}` : '',
    'Tell the person to commit greenlift.toml, then call mcp__greenlift__run (only the trust question will be asked).',
  ]
    .filter(Boolean)
    .join('\n')
}
