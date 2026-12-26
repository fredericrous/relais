//! The one place greenlift builds a `git` child process.
//!
//! Below every module that spawns git, so a crate cut out of the layers
//! above reaches it without reaching `workspace`.

use std::path::Path;
use std::process::Command;

/// Every git process greenlift spawns, with the ambient repository
/// environment removed. `GIT_DIR`, `GIT_WORK_TREE`, `GIT_INDEX_FILE`,
/// `GIT_COMMON_DIR`, `GIT_OBJECT_DIRECTORY` and
/// `GIT_ALTERNATE_OBJECT_DIRECTORIES` override `current_dir`: inherited
/// from a hook, a rebase or a parent `git` they silently point the
/// snapshot, the scope check or the worktree at another repository's
/// objects — the run would then verify one tree and record another. Greenlift
/// always means the directory it names.
///
/// `GIT_OPTIONAL_LOCKS=0` applies to every greenlift git child, not only the
/// hook's: a read-only command such as `git status` never needs the
/// optional index refresh, and without it none of them takes `index.lock`
/// against the person's own git. A command that writes the index asks for
/// its lock regardless.
pub fn git_command(dir: &Path) -> Command {
    let mut command = Command::new("git");
    command.current_dir(dir);
    for variable in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_COMMON_DIR",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    ] {
        command.env_remove(variable);
    }
    // Read-only commands such as `git status` would otherwise refresh the
    // index and take `index.lock`, so a hook reading a repository could
    // collide with the person's own git.
    command.env("GIT_OPTIONAL_LOCKS", "0");
    command
}
