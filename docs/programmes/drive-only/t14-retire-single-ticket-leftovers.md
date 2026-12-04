+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = ["t13-live-proof-and-measure"]
repos = ["relais", "greenbelay", "skills"]
+++
# Remove what only single-ticket mode used

## Question

After the live proof passes, delete the code and text only a single-ticket session reached: the one-ticket reservation path in `programme next`, the named-ticket relay branch that no prompt now takes, and any pin or test that guards them. Keep what the size boundary still needs (its resume line names a ticket).

## Look at

- t13's Resolution.
- `rg 'next --claim'`, `namedTicket` in the relay, and the pins in `crates/relais/src/install/mod.rs`.

## Answer looks like

Each removed path listed with the test that proved nothing reaches it. Every suite passes. A line in each repository's `CHANGELOG.md`.

## Resolution

decided-by: agent (ADR-0092); reopen: set status = "open" in docs/programmes/drive-only/t14-retire-single-ticket-leftovers.md

gist: the one-ticket reservation path, the shared-state `reserve_handoff` and `programme adopt` are removed from relais, so claims have one writer, `relais programme claim`; `next --claim` stays hidden for a release; greenbelay and skills keep their one-ticket line, because the size boundary still writes it.

**Precondition.** It held. A session that loaded clear-relay 0.3.0 (`c277c8ff`, decisions feature-map) logged `"named":{"repo":"decisions","programme":"feature-map","tickets":["t14-greentopo-core-contract","t16-name-checks"]}` on 2026-12-04 at 14:38 CET. No one-ticket `ticket` line was logged after 2026-12-01.

**What was removed (relais, plan `docs/plans/2026-12-04-retire-single-ticket-leftovers.md`), with what proves nothing reaches it:**

| Removed | Proof |
|---|---|
| `claim::Intent` (with `Reserve`), the reserve arms of `next_in`/`next_anywhere`, step 0's own-handoff re-pick (`rules::own_handoff`), `SlugLock::held_ids`, and the CLI's `Reservation` enum (a pasted retry no longer repeats `--claim`) | `next` takes no intent. `cargo build --all-targets --features conformance` passes with no unused warnings. `next_names_the_drive_…_and_reserves_nothing` passes. |
| The `claim::Reservations` trait, `EmptyProgramme`, `shared_state::node::NodeReservations`, `node::reserve_handoff`, `node::reserve_in_empty_programme`, `SlugLock::reserve_in_empty_programme` | The same build, with no caller left. |
| `SharedState::reserve_handoff` and its implementations in `local.rs`, `fake.rs` and `cli/decide.rs`, its conformance cases, and the fake's handoff-hold takeover | The same build. No `SharedState` implementation exists outside relais (grep of `~/Developer/Perso`). |
| `relais programme adopt` | `programme_adopt_is_gone_and_exits_2_as_an_unrecognized_subcommand`. The built binary prints `unrecognized subcommand 'adopt'` and exits 2. |
| The plugin's adoption after `/clear` (`adoptPrevious`, `adoptOnce`, `adoptNote`, the `Adoption` state, the `adopt` event, `adopt` in `PROGRAMME_COMMAND`) | `a clear runs no adopt; the successor reads with --previous` and `a relais programme adopt command reads nothing again`. The plugin suite: 598 pass, 0 fail. |
| `--claim` from the help | `next_help_hides_the_deprecated_claim_flag`. The flag is still accepted and prints the notice on stderr only, and stdout is unchanged. |

**Kept, and why:**
- The `handoff` claim kind and its readers: parsing, hold and expiry, sweep, a `claim` taking a handoff over, `session --previous`, capacity and watch. Old claim files still parse as this kind. Removing the kind changes the claim-file format, so it is a follow-up, together with dropping the hidden `--claim`.
- `SlugLock::reserve_handoff`, as the fixture writer for those readers' tests.
- The `install/mod.rs` pins. They assert that the single-ticket text is absent, which guards this removal.
- greenbelay's clear-relay `NAMED` branch (`namedWork`, the renamed `namedTicket`) and the `work-owner` resume check. The size boundary's mid-phase line `resume <repo> <programme> <ticket>: mid-phase, <gist>` still names one ticket. It is written by greenbelay `clear_boundary.rs` (`size_handoff_remedy`) and skills `worktree-task/SKILL.md`. The ticket says to keep what the size boundary needs, so greenbelay and skills get no change and no changelog line.

**Release note:** a fragment, `changes/retire-single-ticket-leftovers.md`, because CHANGELOG.md is now written from fragments (t18).

**Follow-ups:** retire the `handoff` claim kind and the hidden `next --claim` together, once no claim file of that kind is live (checked in `claims/log.jsonl`).
