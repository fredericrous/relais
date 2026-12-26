//! Which interactive session a CLI call belongs to, and where that
//! answer came from.

/// Where a resolved session id came from, so a fallback can say so
/// instead of silently standing in for the real thing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionSource {
    /// `GREENLIFT_SESSION_ID`, set explicitly by the caller. Wins over
    /// everything else.
    Override,
    /// `CLAUDE_CODE_SESSION_ID` — the variable Claude Code 2.1.283
    /// actually exports to its Bash tool, matching the `session_id` and
    /// `transcript_path` the greenlift hook journal records.
    ClaudeCode,
    /// Neither variable was set: the parent process id (or, lacking a
    /// parent, this process's own id) stands in. Every call sharing that
    /// shell collapses onto the same attribution — this is a guess, not
    /// an identity, and must be named as one.
    ParentPidFallback,
}

impl SessionSource {
    pub fn is_fallback(self) -> bool {
        matches!(self, SessionSource::ParentPidFallback)
    }
}

impl std::fmt::Display for SessionSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SessionSource::Override => write!(f, "explicit override (GREENLIFT_SESSION_ID)"),
            SessionSource::ClaudeCode => {
                write!(f, "Claude Code session (CLAUDE_CODE_SESSION_ID)")
            }
            SessionSource::ParentPidFallback => write!(
                f,
                "parent-PID fallback (neither GREENLIFT_SESSION_ID nor CLAUDE_CODE_SESSION_ID is set)"
            ),
        }
    }
}

/// A resolved session id together with where it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedSessionId {
    pub id: String,
    pub source: SessionSource,
}

/// The interactive session this CLI call belongs to, with the source
/// that produced it. `GREENLIFT_SESSION_ID` wins when a caller sets it
/// explicitly; otherwise `CLAUDE_CODE_SESSION_ID` (the variable Claude
/// Code itself exports) names the session; otherwise the parent PID
/// names the tab and the attribution is labelled as a fallback rather
/// than guessed silently.
pub fn resolve_session() -> ResolvedSessionId {
    resolve_session_id(
        |name| std::env::var_os(name),
        greenlift_core::procs::parent_pid(),
        std::process::id(),
    )
}

/// The rule behind [`resolve_session`], with the lookup and the process
/// facts handed in.
///
/// Injected the way `paths::resolve_home` is: read from the ambient
/// environment, the fallback branch could only be asserted when the
/// developer's own shell happened not to export either variable, and the
/// test quietly weakened to `assert!(!id.is_empty())` when it did
/// (`tests.first-properties`).
fn resolve_session_id(
    var: impl Fn(&str) -> Option<std::ffi::OsString>,
    parent: Option<u32>,
    own: u32,
) -> ResolvedSessionId {
    for (name, source) in [
        ("GREENLIFT_SESSION_ID", SessionSource::Override),
        ("CLAUDE_CODE_SESSION_ID", SessionSource::ClaudeCode),
    ] {
        if let Some(id) = var(name) {
            let id = id.to_string_lossy().trim().to_string();
            if !id.is_empty() {
                return ResolvedSessionId { id, source };
            }
        }
    }
    let id = match parent {
        Some(parent) => format!(
            "{}ppid-{parent}",
            greenlift_verify::verify::UNATTRIBUTED_SESSION_PREFIX
        ),
        None => format!(
            "{}pid-{own}",
            greenlift_verify::verify::UNATTRIBUTED_SESSION_PREFIX
        ),
    };
    ResolvedSessionId {
        id,
        source: SessionSource::ParentPidFallback,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_id_is_env_or_labelled_unattributed() {
        let none = |_: &str| None;
        fn set(
            name: &'static str,
            value: &'static str,
        ) -> impl Fn(&str) -> Option<std::ffi::OsString> {
            move |asked: &str| (asked == name).then(|| std::ffi::OsString::from(value))
        }
        // Every branch asserted unconditionally: the developer's own
        // shell cannot weaken this into `assert!(!id.is_empty())`.
        let resolved = resolve_session_id(set("GREENLIFT_SESSION_ID", "  sess-1  "), Some(7), 9);
        assert_eq!(
            resolved.id, "sess-1",
            "greenlift's own variable wins, trimmed"
        );
        assert_eq!(resolved.source, SessionSource::Override);

        // Models the real environment measured on this machine: Claude
        // Code 2.1.283 exports `CLAUDE_CODE_SESSION_ID` to its Bash tool,
        // and `CLAUDE_SESSION_ID` is unset — no Claude Code on this
        // machine sets it. FALSIFY: rename this back to
        // `CLAUDE_SESSION_ID` and watch it fail, then restore.
        let resolved = resolve_session_id(set("CLAUDE_CODE_SESSION_ID", "sess-2"), Some(7), 9);
        assert_eq!(
            resolved.id, "sess-2",
            "Claude Code's own session variable is the fallback"
        );
        assert_eq!(resolved.source, SessionSource::ClaudeCode);

        let resolved = resolve_session_id(set("GREENLIFT_SESSION_ID", "   "), Some(7), 9);
        assert_eq!(
            resolved.id, "unattributed-ppid-7",
            "a blank value is no value"
        );
        assert_eq!(resolved.source, SessionSource::ParentPidFallback);

        let resolved = resolve_session_id(none, Some(7), 9);
        assert_eq!(
            resolved.id, "unattributed-ppid-7",
            "no variable: the parent names the tab, labelled as a guess"
        );
        assert_eq!(resolved.source, SessionSource::ParentPidFallback);
        assert!(resolved.source.is_fallback());

        let resolved = resolve_session_id(none, None, 9);
        assert_eq!(
            resolved.id, "unattributed-pid-9",
            "no parent either: this process, still labelled"
        );
        assert_eq!(resolved.source, SessionSource::ParentPidFallback);

        assert!(
            !resolve_session().id.is_empty(),
            "and the ambient call answers"
        );
    }

    /// `GREENLIFT_SESSION_ID` must win even when `CLAUDE_CODE_SESSION_ID` is
    /// ALSO set — the ordinary case for a Claude Code tab where a caller
    /// has additionally exported an explicit override. FALSIFY: swap the
    /// two entries in `resolve_session_id`'s lookup list and watch this
    /// fail with `resolved.id == "claude-session"` instead; restore the
    /// original order afterward.
    #[test]
    fn override_wins_even_when_claude_code_is_also_set() {
        let both = |asked: &str| match asked {
            "GREENLIFT_SESSION_ID" => Some(std::ffi::OsString::from("override-session")),
            "CLAUDE_CODE_SESSION_ID" => Some(std::ffi::OsString::from("claude-session")),
            _ => None,
        };
        let resolved = resolve_session_id(both, Some(7), 9);
        assert_eq!(resolved.id, "override-session");
        assert_eq!(resolved.source, SessionSource::Override);
    }
}
