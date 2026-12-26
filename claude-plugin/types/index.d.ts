// The one value the plugin keeps in `$.state`: what the pane draws. The
// stream handler writes it (one write per 100 ms tick); the `ui.render`
// hook only reads it.

export type GreenliftPaneState = {
  // One model per run, as hooks/timeline.ts builds them.
  runs: unknown[]
  // The clock when it was written, in ms: elapsed times are drawn from it.
  now: number
  // What the pane shows: the runs, or one agent's transcript (the render
  // derives everything from this, never from the engine's `props.view`).
  shown: GreenliftPaneShown
  // Quiet runs (hooks/quiet.ts): those to draw, and whether the watcher is down.
  quiet?: { runs: unknown[]; down: boolean }
  // The programme the session holds (hooks/programme.ts): greenlift's answer,
  // as hooks/map.ts lays it out, and a dim note when the last read failed.
  programme?: { view?: unknown; note?: string }
  // The conversation a /clear ended (hooks/clear-tail.ts), until `[ hide ]`.
  tail?: { at: number; messages: { role: 'user' | 'assistant'; text: string }[] }
}

// A transcript row, laid out at the pane's width and sanitised before it is stored.
export type GreenliftTranscriptRow = { text: string; dim?: boolean; color?: string }

export type GreenliftPaneShown =
  | { kind: 'runs' }
  // The pre-clear tail opened whole (`[ open ]`); drawn as the runs view
  // when `tail` is absent. A state written before 0.74 never holds it.
  | { kind: 'tail' }
  | {
      kind: 'agent'
      agentId: string
      run: string
      transcript:
        | { kind: 'loading' }
        // `note` is the dim deny or slow line a later read added over the rows.
        | { kind: 'rows'; rows: GreenliftTranscriptRow[]; note?: string }
        | { kind: 'deny'; reason: string }
        | { kind: 'slow' }
    }

declare module 'claude-code' {
  interface PluginState {
    greenlift: { pane: GreenliftPaneState }
  }
}
