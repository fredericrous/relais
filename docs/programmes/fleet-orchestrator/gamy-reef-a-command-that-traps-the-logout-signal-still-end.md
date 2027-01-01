+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a command that traps the logout signal still ends the cutover job failed

## Question

After still-chalk (greenlift PR #1869, merged as 7758d28059), a logout during the stop, drain or freeze phase of `scripts/greenlift-cutover.py` resumes the job instead of ending it `failed`. One case is left: a command that traps the logout signal and exits non-zero before the cutover job receives its own signal still ends the job `failed`. Check what `relais` and `greenlift` do on SIGTERM: do they trap it and exit non-zero? If either does, make the job read that exit as an interruption and resume, or record why it cannot. Add the case to the `logout` scenario in `scripts/greenlift_cutover_scratch.py`. Filed from the leftovers of still-chalk.
