+++
status = "standing"
+++

# Follow-ups noticed while working other tasks

## Destination

Each follow-up an agent noticed outside its own task is either done or ruled
out. One ticket per follow-up, filed from the repository inbox at a session
boundary.

## Notes

- Tickets here come from `.git/greenharness/inbox.md` (worktree-task Handoff).
  Each names the repository it is about; work it on that repository's own
  branch.

## Decisions so far

- [Visually hidden text stays inside its owner](f01-hidden-live-regions-containing-block.md): `AppShell.Main` with `scroll="main"` is positioned, rather than one positioned root per component (greenrack#229).
- [The Combobox story that loads on open passes under load](f03-combobox-story-flaky-under-load.md): the story held the load behind a promise instead of a 50 ms timer (greenrack#223).
- [The Combobox trigger labelled Close closes the list](f02-combobox-close-trigger-reopens.md): the trigger refocuses the input through the guard a choice already uses, so the focus does not reopen the list (greenrack#230).
- [The Field's aria-describedby names only mounted parts](f04-field-describedby-names-an-absent-description.md): Field.Description registers with its Root, and one `describedBy` on the context feeds all seven controls; the error id dangled too and is fixed with it (greenrack#231).
- [The Combobox reopens on ArrowDown after Escape and reads its Field](f05-combobox-escape-then-arrowdown-and-field-props.md): a closed-state listener opens the list on ArrowDown; Root puts Field `disabled` and `required` on the context for the input, trigger and hidden value (greenrack#234). Filed f10 and f11.
- [A native Combobox inside Field.Root is named by its Field.Label](f06-combobox-native-reads-field-label.md): Field.Label registers its text (with its necessity text) on the Field as `labelText`, and the native `Combobox.Input` takes it after `aria-label` (greenrack PR). Filed f12.
- [The session hook prefers the lockfile-pinned greenrack binary](f07-hook-prefers-the-local-greenrack-binary.md): the generated script runs the repo root's `node_modules/.bin/greenrack` when its version is in `^7.0.0`, else npx; the local version joins the cache pin and the doctor key (greenrack PR).
- [Visually hidden text stays inside inner scrollers](f08-hidden-text-escapes-inner-scrollers.md): `ScrollArea.Viewport`, both `SplitPane` panes and the `Dialog`, `Drawer`, `Panel` and `DetailPanel` bodies are positioned; `VirtualList` and `Aside` already were (greenrack PR). Filed f13.
- [Checkbox, Switch and Slider read their Field](f09-checkbox-switch-slider-read-the-field.md): each takes the Field's control id, description, error, invalid and disabled as `Input` does; the Slider thumb names itself by `aria-labelledby` (not labelable); native takes `labelText` (greenrack PR). Filed f14.
- [Input and Textarea take Field's required](f10-input-textarea-read-field-required.md): each takes `required ?? ctx?.required` beside its `disabled` fallback; an explicit `required={false}` wins (greenrack PR).
- [A native Combobox follows its Field's disabled and required](f11-combobox-native-reads-field-state.md): a disabled Field opens no sheet and reports disabled; React Native has no required state, so " (required)" rides in the accessibility label unless Field.Label already carries it (greenrack PR).
- [A native Select inside Field.Root is named by its Field.Label](f12-select-native-reads-field-label.md): `Select.Trigger` takes `aria-label`, else `labelText`, with the chosen item as its accessibility value; unnamed, it still reads its children (greenrack PR). Filed f15.
- [Visually hidden text stays inside the remaining scrollers](f13-hidden-text-in-remaining-scrollers.md): the AppShell rail body, `SteppedList`'s rows, the `Table`'s scroller and `CodeBlock`'s `pre` are positioned; the `Popover`, `Menu`, `Select` and `Listbox` popups are fixed, so they were contained already (greenrack PR).
- [Checkbox, Switch and Slider bind to their Form field](f14-checkbox-switch-slider-bind-to-form.md): each binds to `ctx.field` while its own value prop is unset, through `useFieldBinding`; unlike `Input`, its own change callback still fires after the field's (greenrack PR).
- [Select follows its Field's disabled and required](f15-select-reads-field-disabled-required.md): Root's `disabled` defaults to the Field's (its own wins); required is `aria-required` on the web and " (required)" in the native accessibility label unless Field.Label carries it; an unnamed native trigger carries no suffix (greenrack PR).
- [Design checks beyond tokens](f16-design-checks-beyond-tokens.md): render probe in `browser-check` (advise), PostToolUse lint hook (advise), nested-Card rule plus guide lines (advise), stale waivers already `error` through greenspotter `base`; filed f17, f18, f19.
- [OrderedList number cell scales with the system text size](f20-ordered-list-marker-scales-with-font.md): on native the cell is `listMarkerW` times `useWindowDimensions().fontScale` through a `useFontScale` hook (1 on the web); web stays `1.625em` (greenrack#272). Filed f25: whether the text itself scales twice on a device.
- [Escape in a Dialog over a DetailPanel closes only the Dialog](f21-dialog-escape-closes-detail-panel-behind.md): `DetailPanel` joins the shared Escape stack (`useEscapeLayer`), so the next Escape closes the panel; story `EscapeClosesDialogBeforePanel` (greenrack#273). Filed f24.
- [OrderedList number and text scale once on a device](f25-ordered-list-text-scales-once-on-device.md): the text scales twice on a device, because react-strict-dom resolves `rem` against `fontScale` and sets no `allowFontScaling={false}`; the native number cell is `listMarkerW` times `fontScale` squared, marked `holds-until` react-strict-dom stops that (greenrack#278). Filed f26 and f27.
- [Native `rem` sizes scale twice: audit](f27-native-rem-double-scale-audit.md): every native text size is doubled, because the typography tokens and Badge are `rem`; Textarea `maxRows` follows the text; px tokens are not; the recommended fix is one root layer that divides the scale out of `fontSize` and `lineHeight` (greenrack#281, no on-device capture). Filed f28 and f29.
- [The `lineHeight` tokens scale twice on a device](f29-native-line-height-and-scale-evidence.md): `lineHeight3` and `lineHeight7` come out at font scale squared on iOS, and the Heading breaks mid-word at accessibility-medium; an inline `rem` `lineHeight` scales once, cause unknown. f28's root fix must cover `lineHeight` (greenrack#284). Filed f30.
- [An inline `rem` `lineHeight` scales once](f30-inline-rem-line-height-scales-once.md): it is never resolved as `rem`; react-strict-dom 0.0.55 reads the raw string as a unitless multiplier (`parseFloat * fontSize`) and React Native scales it once, while `css.create` and token `rem` values scale twice. f28 divides the scale out of those only and leaves inline strings alone (greenrack#286).
- [Native text scales once: option 2, the px typography tokens](f28-native-text-scales-once-fix.md): f27's option 2, not the recommended root layer, because a root layer needs a hook react-strict-dom 0.0.55 lacks; the native typography tokens are px, and OrderedList's cell and Textarea's cap follow `fontScale` linearly (greenrack#287). Filed f31 for the on-device proof the PR left open.
- [Native text scales once on a device after f28](f31-native-text-scales-once-on-device-proof.md): on the iOS simulator rows C, D and F read 20, 32 and 44 points per line times the font scale once (36/57.3/78.7 at 1.786, 53/84.7/116.3 at 2.643), and row C equals the React Native control; the `resolveStyle` check at a mocked scale was not added, `typography-native.test.ts` is the no-device check. The Heading still breaks "Accessibility" mid-word at 2.643 because the word is wider than the box, not doubling; not filed (greenrack#291).

## Handoff

2026-12-14, filed f40 ([RadialMenu is checked on real iOS, Android, macOS and Windows hardware](f40-radial-menu-real-devices.md)) from schema-studio's t55 closure; only emulated touch and pointer in Chromium were driven.
2026-12-14, filed f35 (BarChart's `styles.root` reaches the wrapper and the vertical drawing), f36 (the "no report" label wraps with 30 or more bars), f37 (the legend names series by position), f38 (no `missingLabel` prop) and f39 (no render test for empty data) from kb-vision's triage-inbox t01 review (greenrack v7.19.0, greenrack#308). All five are open and blocked by nothing. 2026-12-14, filed f32 (a pinned island inside a system follower still paints the follower's canvas), f33 (the built `vars.css` has no test of the system canvas rule) and f34 (the ticket-vision per-frame probe on a release with the f61 fix) from decisions f61 (greenrack#289 merged, `91c25d15`, unreleased). All three are open. 2026-12-12, f31 closed (greenrack#291 merged; on the iOS simulator native text scales once after f28, see the decision above). f28, f30, f25, f27 and f29 closed earlier. Open tickets: f18 (the PostToolUse lint hook, blocked by f19 and f23), f23 (the 14-day sample of nested-Card warnings, due 14 days after the release that publishes `no-nested-card-rule`; its 2026-12-31 date is a placeholder), f26 (the cell at scales 1.5 and 2 and on Android), f32, f33 and f34 (the three filed from decisions f61 above). The next steps are the driver's: f26, and the unreleased changesets (63 changeset files sat in `.changeset/` on 2026-12-12, none released by this fold, including f28's minor tokens changeset).

## Not yet specified

## Out of scope

- Fixing react-strict-dom's `rem` resolution and its missing `allowFontScaling={false}` upstream: a third-party package, past this programme's Destination. greenrack's `holds-until` line tracks it (f25, greenrack#278).
