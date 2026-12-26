// What keeps the model out of greenlift's agents. Pure predicates; the hooks
// that use them are written to fail closed.

export const isGreenliftType = (type: unknown): boolean =>
  typeof type === 'string' && type.startsWith('greenlift:')

type Listed = { id: string; name?: string; type?: string; spawnedBy?: string }

// The ids and names SendMessage may address a greenlift agent by.
export function greenliftAddresses(agents: readonly Listed[], plugin: string): Set<string> {
  const addresses = new Set<string>()
  for (const a of agents) {
    if (!isGreenliftType(a.type) && a.spawnedBy !== plugin) continue
    addresses.add(a.id)
    if (a.name) addresses.add(a.name)
  }
  return addresses
}

// A `task-notification` names its agent in `<task-id>`. Only a notification
// that starts with the tag and names a greenlift agent is ours; a prompt that
// merely mentions an id is somebody's words and is kept.
export function isGreenliftNotification(text: string, agentIds: ReadonlySet<string>): boolean {
  if (!text.startsWith('<task-notification>')) return false
  const named = /<task-id>\s*([^<\s]+)\s*<\/task-id>/.exec(text)
  return named !== null && agentIds.has(named[1])
}

export const DENY_MESSAGE =
  'This agent belongs to a greenlift run; greenlift drives it. Ask greenlift (the greenlift tool), not the agent.'

// The model's `TaskStop` of a greenlift agent stays denied, and the deny names
// the way out (f24): cancel of the agent's run, which stops an ended run's
// agents still running; else the person. `run` is the store's key for the
// agent's run: `starting-…` until the run's first event names it.
export function taskStopDenyMessage(run: string | undefined): string {
  if (run === undefined) {
    return 'This agent belongs to a greenlift run this plugin no longer knows. Ask the person to stop it in Claude Code.'
  }
  if (run.startsWith('starting-')) {
    return 'This agent belongs to a greenlift run that is still starting; greenlift drives it. Check it with mcp__greenlift__status.'
  }
  return `This agent belongs to greenlift run ${run}; greenlift drives it. To stop it, call mcp__greenlift__cancel with run ${run}: cancelling a run that has already ended also stops its agents still running.`
}

export const MACHINE_SETTINGS_MESSAGE =
  "machine.toml holds greenlift's trust grants, and only the person grants them. Call mcp__greenlift__trust with the repository's cwd: it shows them the exact commands and asks."

// Where greenlift keeps machine.toml: `$GREENLIFT_CONFIG_DIR`, else
// `~/.config/greenlift` (crates/greenlift-core/src/paths.rs).
export function machineSettingsPath(env: { home?: string; configDir?: string }): string | undefined {
  if (env.configDir) return `${env.configDir.replace(/\/+$/, '')}/machine.toml`
  if (env.home) return `${env.home.replace(/\/+$/, '')}/.config/greenlift/machine.toml`
  return undefined
}

export const ROUTER_ENVELOPE_MESSAGE =
  'Session routing is the person\'s to turn on or off: `greenlift install --claude` or /greenlift-routing records the envelope, and /greenlift-routing off removes it. The model does not run router-envelope or greenlift install --claude.'

// Why the model's Bash call may not record or remove the routing envelope,
// or undefined: `greenlift native router-envelope`, and `greenlift install …
// --claude` (which records the envelope). A reminder, not a boundary: in a
// bypass-permissions session a deliberate write is the stated limit.
export function routerEnvelopeGuard(tool: string, input: Record<string, unknown>): string | undefined {
  if (tool !== 'Bash') return undefined
  const command = String(input.command ?? '')
  if (/\brouter-envelope\b/.test(command)) return ROUTER_ENVELOPE_MESSAGE
  if (/\b(?:greenlift|relais)\s+install\b[^|;&\n]*--claude\b/.test(command)) return ROUTER_ENVELOPE_MESSAGE
  return undefined
}

export const HOLDOUT_CONFIRM_MESSAGE =
  'Confirming a store holdout is the person\'s decision: what it runs is text from the store. Call mcp__greenlift__trust_holdouts with the repository\'s cwd: it shows the person each review and asks. The model does not run `greenlift trust holdouts --accept`.'

// Why the model's Write, Edit or Bash call may not touch the grants, or
// undefined. Write and Edit are matched on the exact path. Bash is a shell
// string, so its match is a reminder for the model, not a boundary: SPEC §5
// puts bypass-permissions sessions outside this threat model.
export function machineSettingsGuard(
  tool: string,
  input: Record<string, unknown>,
  env: { home?: string; configDir?: string },
): string | undefined {
  const path = machineSettingsPath(env)
  // `.config/relais` is relais's directory: `greenlift migrate` leaves a
  // symlink there, and a `relais` copy of the binary still answers, so both
  // spellings reach the grants until the rename window closes (acid-garden).
  const named = (text: string) =>
    (path !== undefined && text.includes(path)) ||
    text.includes('.config/greenlift/machine.toml') ||
    text.includes('.config/relais/machine.toml')
  if (tool === 'Bash') {
    const command = String(input.command ?? '')
    if (/\b(?:greenlift|relais)\s+trust\s+holdouts\b[^\n;&|]*--accept\b/.test(command)) return HOLDOUT_CONFIRM_MESSAGE
    return /\b(?:greenlift|relais)\s+trust\s+grant\b/.test(command) || named(command) ? MACHINE_SETTINGS_MESSAGE : undefined
  }
  const file = String(input.file_path ?? '')
  return file !== '' && (file === path || named(file)) ? MACHINE_SETTINGS_MESSAGE : undefined
}

export const DECIDE_MESSAGE =
  'Record a decision with mcp__greenlift__decide, and an outcome with mcp__greenlift__feedback, not greenlift decide or greenlift feedback in Bash: the tools set who answered and prove the call was their own (ADR-0004). The person answers from their own terminal.'

// Why the model's Bash call should go through the decide or feedback tool, or
// undefined: `greenlift decide` or `greenlift feedback` as a command (at the start, or after `;`,
// `&`, `|`, `(` or `$(`). Text that only mentions it — a grep, an echo —
// passes. A reminder, not a boundary, as the others are: greenlift itself
// records such a call as `cli`, never as the plugin's.
export function decideGuard(tool: string, input: Record<string, unknown>): string | undefined {
  if (tool !== 'Bash') return undefined
  const command = String(input.command ?? '')
  return /(?:^|[;&|(\n])\s*(?:\S*\/)?(?:greenlift|relais)\s+(?:decide|feedback)\b/.test(command) ? DECIDE_MESSAGE : undefined
}

export const LEARNING_ENVELOPE_MESSAGE =
  "Automatic promotion of learned routing is the person's to turn on or off: the person turns it on or off with /greenlift-learning (or `greenlift install --claude`). The model does not run learning-envelope or write the [learning] block of the machine settings."

const LEARNING_BLOCK = /\[learning\]|\bauto_promote\b/

// Why the model's call may not record or remove the learning envelope, or
// undefined: `greenlift native learning-envelope` in Bash, and a write of the
// `[learning]` block into machine.toml. A reminder, as the routing one is.
export function learningEnvelopeGuard(
  tool: string,
  input: Record<string, unknown>,
  env: { home?: string; configDir?: string },
): string | undefined {
  const path = machineSettingsPath(env)
  const isMachine = (text: string) =>
    (path !== undefined && text.includes(path)) || text.includes('.config/greenlift/machine.toml') || /(^|\/)machine\.toml\b/.test(text)
  if (tool === 'Bash') {
    const command = String(input.command ?? '')
    if (/\blearning-envelope\b/.test(command)) return LEARNING_ENVELOPE_MESSAGE
    return isMachine(command) && LEARNING_BLOCK.test(command) ? LEARNING_ENVELOPE_MESSAGE : undefined
  }
  const file = String(input.file_path ?? '')
  if (file === '' || !isMachine(file)) return undefined
  const edits = Array.isArray(input.edits) ? input.edits.map((x: any) => x?.new_string) : []
  const written = [input.content, input.new_string, input.new_source, ...edits].map(x => String(x ?? '')).join('\n')
  return LEARNING_BLOCK.test(written) ? LEARNING_ENVELOPE_MESSAGE : undefined
}
