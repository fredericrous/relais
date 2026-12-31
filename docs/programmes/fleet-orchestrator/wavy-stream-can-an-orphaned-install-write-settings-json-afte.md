+++
type = "research"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# can an orphaned install write settings.json after the revert restored it

## Question

heavy-barn's runs did not reproduce an orphaned `greenlift install` writing `settings.json` after the revert had restored it. Can the orphan's late write land after the restore, in a scratch run that restarts the job after the orphan's plugin install? Its answer decides whether dusty-stag's process-group fix must also cover settings, or only the state directory.

## Look at

- heavy-barn's Resolution: the orphan's `settings.json` write 15 s after the kill, and the revert's restore.
- `scripts/greenlift_cutover_scratch.py`: the case that stretches the plugin install, and where it takes the `settings.json` snapshot.

## Answer looks like

- A Resolution that states, for the scratch run, whether `settings.json` changes after the receipt says `reverted` or `revert_failed`, with the timestamps of the write and of the restore.
- `gist:` names the outcome: the late write can land, or it cannot in these runs.

## Resolution

gist: the job on main cannot be overtaken by the orphan's late `settings.json` write, because its revert waits for the install before restoring; without that wait the write can land after `reverted` and leave hooks naming the removed `greenlift`.

Checked on 2026-12-31 on this Mac (Darwin 25.5, x86_64) with the installed relais 0.125.0+fabric.1, the greenlift 0.129.0 release and `claude` 2.1.358, on scratch homes built by `Scratch`. A probe outside the repository SIGKILLed the job in the plugin install, restarted it at once, and held the orphan's `claude` wrapper until the restarted job had exited or a cap passed (45 s for the job on main, 150 s otherwise), then watched `settings.json` for 20 s after the orphan ended. `launchctl` is the harness's stand-in, so no launchd job ran.

`settings.json` after the restart's receipt says `reverted` (times in UTC on 2026-12-31; "canonical" is a file that `greenlift install --hooks` can rewrite, which the harness's seed deliberately is not):

| job | file | orphan held | restore written | job exit | later write | final file |
|---|---|---|---|---|---|---|
| main | seeded | after the plugin step | 18:07:10.741 | 18:07:11.456 | none | as before |
| main | canonical | after | 18:11:03.102 | 18:11:03.680 | none | as before |
| main | canonical | before | 18:16:07.657 | 18:16:08.177 | none | as before |
| before the fix (`22162a6c72^`) | seeded | after | 18:05:36.172 | 18:05:36.791 | none | as before |
| before the fix | canonical | after | 18:09:17.675 | 18:09:18.202 | none | as before |
| before the fix | seeded | before | 18:08:10.418 | 18:08:10.942 | none | as before |
| before the fix | canonical | before | 18:14:42.229 | 18:14:42.628 | none | as before |
| before the fix, install output to files | seeded | after | 18:13:57.788 | 18:13:58.429 | none | as before |
| before the fix, install output to files | canonical | after | 18:13:15.094 | 18:13:15.486 | **18:13:15.744** | **hooks name `bin/greenlift`, which is gone** |

No run ended `revert_failed`.

- The write that lands is greenlift's own hooks write. `apply_hooks` (`crates/greenlift/src/install/mod.rs`) runs after the plugin step, re-reads the file just before writing, and so rewrites a restored file it can re-render: every `relais hook` became `greenlift hook`. On the seeded shape it refuses.
- The job on main holds the revert while `install.lock` is held, so the orphan's hooks write happens before the restore, which then replaces it. Its three runs waited 46 to 53 s.
- The job from before the fix gave the install pipes. In its four runs no late write came. Inferred from the code, not observed: with the job dead, a line `greenlift install` prints to stderr after the plugin step (`crates/greenlift/src/cli/install.rs`, the routing and learning notices) ends it before `apply_hooks`. The fix sends the output to files, so on main the wait is what stops the write.

So dusty-stag's fix already covers settings as well as the state directory, and no code changes here. The wait ends after 900 s by killing the lock's holders, so it does not leave an orphan to write later; that path was not run here.

