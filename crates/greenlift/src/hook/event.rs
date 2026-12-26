//! Turn one Claude Code hook payload into a typed [`HookEvent`].
//!
//! Parsing only: this module decides nothing, admits nothing and
//! records nothing — it establishes what a payload IS, so the packages
//! that act on it argue about policy rather than about JSON. The
//! payloads under `crates/greenlift/tests/fixtures/hooks*` come from real
//! sessions (see each directory's `README.md` for how, and which two
//! were modelled rather than recorded verbatim); this module is written
//! against what they showed, not against invented shapes.

use std::path::{Path, PathBuf};

use serde::Deserialize;

use greenlift_core::ids::{AgentId, AgentType, PromptId, SessionId, ToolUseId};

/// A payload past this size parses into [`HookEvent::NotOurs`] rather
/// than being attempted at all. A hook cannot refuse to answer, so an
/// oversized payload is a thing greenlift declines to act on, never a
/// crash and never an error surfaced to the session.
pub const MAX_EVENT_BYTES: usize = 1024 * 1024;

/// The tool name Claude Code sends for a spawn today.
const AGENT_TOOL_NAME: &str = "Agent";

/// The name Claude Code used for the same tool before it was renamed. A
/// contract written against either name behaves the same way.
const LEGACY_AGENT_TOOL_NAME: &str = "Task";

/// A hook payload, typed. Every payload lands in exactly one variant —
/// never an error, never a panic — because a hook cannot refuse to
/// answer: the tool call or lifecycle transition it describes is
/// blocked until the handler responds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HookEvent {
    SessionStart(SessionStart),
    SessionEnd(SessionEnd),
    SubagentStart(SubagentStart),
    SubagentStop(SubagentStop),
    /// A `PreToolUse`/`PostToolUse`/`PostToolUseFailure` event whose
    /// tool is the Agent tool (or its legacy name, `Task`) — the only
    /// tool greenlift acts on.
    AgentToolCall(AgentToolCall),
    /// Not something greenlift acts on. One case covers two different
    /// reasons, deliberately: a tool event for a tool other than the
    /// Agent tool (`0001-PreToolUse.json`, a `Read`, lands here), and a
    /// payload that is not JSON, is not an object, names no event,
    /// names an event this binary does not know, or exceeds
    /// [`MAX_EVENT_BYTES`]. A hook cannot refuse to answer, and an
    /// unparseable payload is a thing greenlift declines to act on, never
    /// a crash and never an error surfaced to the session — so both
    /// reasons get the same answer rather than one of them becoming a
    /// malformed attempt at a richer variant.
    NotOurs,
}

/// The session lifecycle beginning.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionStart {
    pub session_id: SessionId,
    /// Why the session began (`startup`, `clear`, `resume`, `compact`,
    /// `fork`); `None` when the payload does not say.
    pub source: Option<SessionSource>,
    /// The session's working directory; `None` when the payload does not
    /// carry one.
    pub cwd: Option<PathBuf>,
}

/// Why a session began, parsed once from the payload's `source`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionSource {
    Startup,
    Clear,
    Resume,
    Compact,
    Fork,
    /// A source this binary does not know, kept as the harness spelled it.
    Other(String),
}

impl SessionSource {
    fn parse(source: String) -> Self {
        match source.as_str() {
            "startup" => SessionSource::Startup,
            "clear" => SessionSource::Clear,
            "resume" => SessionSource::Resume,
            "compact" => SessionSource::Compact,
            "fork" => SessionSource::Fork,
            _ => SessionSource::Other(source),
        }
    }
}

impl SessionStart {
    /// The directory to read when this session begins with an empty
    /// conversation (`startup` or `clear`) and names where it runs; `None`
    /// for any other source, which keeps its conversation.
    pub fn fresh_session_cwd(&self) -> Option<&Path> {
        match &self.source {
            Some(SessionSource::Startup | SessionSource::Clear) => self.cwd.as_deref(),
            Some(
                SessionSource::Resume
                | SessionSource::Compact
                | SessionSource::Fork
                | SessionSource::Other(_),
            )
            | None => None,
        }
    }
}

/// The session lifecycle ending.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionEnd {
    pub session_id: SessionId,
}

/// A subagent beginning. Carries no `tool_use_id` — nothing in this
/// payload joins the tool call that admitted the agent to the agent
/// that then ran; that join needs `agent_type`, arrival order and
/// `prompt_id` from elsewhere, which is not this module's job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubagentStart {
    pub session_id: SessionId,
    pub agent_id: AgentId,
    pub agent_type: AgentType,
    pub prompt_id: Option<PromptId>,
}

/// A subagent ending.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubagentStop {
    pub session_id: SessionId,
    pub agent_id: AgentId,
    pub agent_type: AgentType,
    pub prompt_id: Option<PromptId>,
}

/// Which of the three tool-scoped events a payload was, with what only
/// that phase carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolCallPhase {
    Pre,
    /// The tool call returned. For the Agent tool that is NOT the end of
    /// the agent: an agent launched asynchronously returns here at once
    /// (`tool_response.status: "async_launched"`, a `duration_ms` of a
    /// few milliseconds — `0009-PostToolUse.json`) and runs on until its
    /// `SubagentStop`.
    Post {
        /// `tool_response.agentId`: the agent this call launched. The
        /// only place a tool call and the agent it produced appear in one
        /// payload, and only in this phase — so it lives here rather than
        /// on [`AgentToolCall`], where every `Pre` caller would have to
        /// wonder about it. `None` when the payload does not carry it (an
        /// older harness, a call that launched nothing); never invented.
        launched_agent: Option<AgentId>,
    },
    PostFailure,
}

/// A tool-scoped event whose tool is the Agent tool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentToolCall {
    pub session_id: SessionId,
    pub tool_use_id: ToolUseId,
    pub phase: ToolCallPhase,
    /// The CALLER's agent — the agent that made this tool call, not the
    /// agent it is calling. Genuinely absent at the top level when the
    /// caller is the main session: `0002-PreToolUse.json`, the spawn
    /// itself, carries no `agent_id`. Present when the caller is itself
    /// a subagent: `0004-PreToolUse.json`, a call the subagent made,
    /// carries one. See `caller_agent_id_is_absent_on_the_spawn_and_present_on_a_subagents_call`.
    pub caller_agent_id: Option<AgentId>,
    pub prompt_id: Option<PromptId>,
}

/// The fields this module reads to classify a payload — deliberately
/// not `#[serde(deny_unknown_fields)]`, unlike this crate's usual habit.
/// The recorded payloads carry `cwd`, `effort`, `permission_mode`,
/// `transcript_path`, `background_tasks`, `session_crons`,
/// `stop_hook_active` and more this module has no use for, and a future
/// Claude Code release will add others it has not carried yet.
/// Rejecting fields this module does not model would turn every harness
/// release into an outage.
#[derive(Debug, Clone, Deserialize)]
struct Envelope {
    hook_event_name: Option<String>,
    session_id: Option<SessionId>,
    prompt_id: Option<PromptId>,
    agent_id: Option<AgentId>,
    agent_type: Option<AgentType>,
    /// Only `SessionStart` reads these two, and they are held loosely: a
    /// tool event whose `source` is not a string must not stop parsing.
    source: Option<serde_json::Value>,
    cwd: Option<serde_json::Value>,
    tool_name: Option<String>,
    tool_use_id: Option<ToolUseId>,
    /// Held loosely on purpose: its shape belongs to whichever tool ran,
    /// and a `Read`'s response is nothing like an `Agent`'s. Only
    /// `agentId` is ever read out of it (see [`launched_agent`]); a shape
    /// typed any tighter would turn some other tool's response into an
    /// envelope that fails to parse.
    tool_response: Option<serde_json::Value>,
}

/// Parse one hook payload into a typed event. Never fails outward — see
/// [`HookEvent::NotOurs`] for what happens to a payload this module
/// cannot make sense of.
pub fn parse(bytes: &[u8]) -> HookEvent {
    if bytes.len() > MAX_EVENT_BYTES {
        return HookEvent::NotOurs;
    }
    // A payload that fails to parse this far is not JSON, not an
    // object, or shaped in a way none of the fields above can hold —
    // every one of those is a payload greenlift declines to act on, not a
    // fault to surface.
    let Ok(envelope) = serde_json::from_slice::<Envelope>(bytes) else {
        return HookEvent::NotOurs;
    };
    classify(envelope)
}

fn classify(envelope: Envelope) -> HookEvent {
    let Some(event_name) = envelope.hook_event_name.as_deref() else {
        return HookEvent::NotOurs;
    };
    match event_name {
        "SessionStart" => match envelope.session_id {
            Some(session_id) => HookEvent::SessionStart(SessionStart {
                session_id,
                source: string_of(envelope.source).map(SessionSource::parse),
                cwd: string_of(envelope.cwd).map(PathBuf::from),
            }),
            None => HookEvent::NotOurs,
        },
        "SessionEnd" => match envelope.session_id {
            Some(session_id) => HookEvent::SessionEnd(SessionEnd { session_id }),
            None => HookEvent::NotOurs,
        },
        "SubagentStart" => {
            classify_subagent(envelope, |session_id, agent_id, agent_type, prompt_id| {
                HookEvent::SubagentStart(SubagentStart {
                    session_id,
                    agent_id,
                    agent_type,
                    prompt_id,
                })
            })
        }
        "SubagentStop" => {
            classify_subagent(envelope, |session_id, agent_id, agent_type, prompt_id| {
                HookEvent::SubagentStop(SubagentStop {
                    session_id,
                    agent_id,
                    agent_type,
                    prompt_id,
                })
            })
        }
        "PreToolUse" => classify_tool_call(ToolCallPhase::Pre, envelope),
        "PostToolUse" => {
            let launched_agent = launched_agent(&envelope);
            classify_tool_call(ToolCallPhase::Post { launched_agent }, envelope)
        }
        "PostToolUseFailure" => classify_tool_call(ToolCallPhase::PostFailure, envelope),
        _ => HookEvent::NotOurs,
    }
}

/// A payload field as a string; absent, or anything but a string, is `None`.
fn string_of(field: Option<serde_json::Value>) -> Option<String> {
    match field {
        Some(serde_json::Value::String(text)) => Some(text),
        _ => None,
    }
}

/// The agent a `PostToolUse` reports having launched, if it reports one
/// as a string under `tool_response.agentId`. Absent, or anything but a
/// string, is `None` — the payload is still a tool call greenlift acts on,
/// it just names no agent to bind.
fn launched_agent(envelope: &Envelope) -> Option<AgentId> {
    envelope
        .tool_response
        .as_ref()?
        .get("agentId")?
        .as_str()
        .map(AgentId::new)
}

fn classify_subagent(
    envelope: Envelope,
    build: impl FnOnce(SessionId, AgentId, AgentType, Option<PromptId>) -> HookEvent,
) -> HookEvent {
    match (envelope.session_id, envelope.agent_id, envelope.agent_type) {
        (Some(session_id), Some(agent_id), Some(agent_type)) => {
            build(session_id, agent_id, agent_type, envelope.prompt_id)
        }
        _ => HookEvent::NotOurs,
    }
}

fn classify_tool_call(phase: ToolCallPhase, envelope: Envelope) -> HookEvent {
    let is_agent_tool = matches!(
        envelope.tool_name.as_deref(),
        Some(AGENT_TOOL_NAME) | Some(LEGACY_AGENT_TOOL_NAME)
    );
    if !is_agent_tool {
        return HookEvent::NotOurs;
    }
    let (Some(session_id), Some(tool_use_id)) = (envelope.session_id, envelope.tool_use_id) else {
        return HookEvent::NotOurs;
    };
    HookEvent::AgentToolCall(AgentToolCall {
        session_id,
        tool_use_id,
        phase,
        caller_agent_id: envelope.agent_id,
        prompt_id: envelope.prompt_id,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn fixture(name: &str) -> Vec<u8> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/hooks")
            .join(name);
        fs::read(&path).unwrap_or_else(|e| panic!("read fixture {name}: {e}"))
    }

    #[test]
    fn a_session_start_payload_parses() {
        let event = parse(br#"{"hook_event_name":"SessionStart","session_id":"s1"}"#);
        assert_eq!(
            event,
            HookEvent::SessionStart(SessionStart {
                session_id: SessionId::new("s1"),
                source: None,
                cwd: None,
            })
        );
    }

    #[test]
    fn a_session_start_carries_its_source_and_cwd_and_only_fresh_ones_name_a_directory() {
        let start = |source: &str| {
            match parse(
            format!(
                r#"{{"hook_event_name":"SessionStart","session_id":"s1","source":"{source}","cwd":"/repo"}}"#
            )
            .as_bytes(),
        ) {
            HookEvent::SessionStart(start) => start,
            other => panic!("not a session start: {other:?}"),
        }
        };
        assert_eq!(start("clear").fresh_session_cwd(), Some(Path::new("/repo")));
        assert_eq!(
            start("startup").fresh_session_cwd(),
            Some(Path::new("/repo"))
        );
        for source in ["resume", "compact", "fork"] {
            assert_eq!(start(source).fresh_session_cwd(), None, "{source}");
        }
    }

    #[test]
    fn a_source_that_is_not_a_string_does_not_stop_a_payload_parsing() {
        let event = parse(
            br#"{"hook_event_name":"SessionStart","session_id":"s1","source":{"a":1},"cwd":7}"#,
        );
        assert!(matches!(
            event,
            HookEvent::SessionStart(SessionStart {
                source: None,
                cwd: None,
                ..
            })
        ));
    }

    #[test]
    fn a_session_end_payload_parses() {
        let event = parse(br#"{"hook_event_name":"SessionEnd","session_id":"s1"}"#);
        assert_eq!(
            event,
            HookEvent::SessionEnd(SessionEnd {
                session_id: SessionId::new("s1")
            })
        );
    }

    #[test]
    fn a_subagent_start_payload_parses() {
        let event = parse(
            br#"{"hook_event_name":"SubagentStart","session_id":"s1","agent_id":"a1","agent_type":"general-purpose","prompt_id":"p1"}"#,
        );
        assert_eq!(
            event,
            HookEvent::SubagentStart(SubagentStart {
                session_id: SessionId::new("s1"),
                agent_id: AgentId::new("a1"),
                agent_type: AgentType::new("general-purpose"),
                prompt_id: Some(PromptId::new("p1")),
            })
        );
    }

    #[test]
    fn a_subagent_stop_payload_parses() {
        let event = parse(
            br#"{"hook_event_name":"SubagentStop","session_id":"s1","agent_id":"a1","agent_type":"general-purpose"}"#,
        );
        assert_eq!(
            event,
            HookEvent::SubagentStop(SubagentStop {
                session_id: SessionId::new("s1"),
                agent_id: AgentId::new("a1"),
                agent_type: AgentType::new("general-purpose"),
                prompt_id: None,
            })
        );
    }

    #[test]
    fn an_agent_tool_call_parses_for_each_phase() {
        for (name, phase) in [
            ("PreToolUse", ToolCallPhase::Pre),
            (
                "PostToolUse",
                ToolCallPhase::Post {
                    launched_agent: None,
                },
            ),
            ("PostToolUseFailure", ToolCallPhase::PostFailure),
        ] {
            let payload = format!(
                r#"{{"hook_event_name":"{name}","session_id":"s1","tool_name":"Agent","tool_use_id":"t1"}}"#
            );
            let event = parse(payload.as_bytes());
            assert_eq!(
                event,
                HookEvent::AgentToolCall(AgentToolCall {
                    session_id: SessionId::new("s1"),
                    tool_use_id: ToolUseId::new("t1"),
                    phase,
                    caller_agent_id: None,
                    prompt_id: None,
                }),
                "phase {name}"
            );
        }
    }

    /// The legacy tool name predates the `Agent` rename. A contract
    /// written against either name behaves the same.
    #[test]
    fn the_legacy_task_tool_name_is_accepted_alongside_agent() {
        let event = parse(
            br#"{"hook_event_name":"PreToolUse","session_id":"s1","tool_name":"Task","tool_use_id":"t1"}"#,
        );
        assert!(matches!(event, HookEvent::AgentToolCall(_)));
    }

    #[test]
    fn a_non_agent_tool_call_is_not_ours() {
        let event = parse(
            br#"{"hook_event_name":"PreToolUse","session_id":"s1","tool_name":"Read","tool_use_id":"t1"}"#,
        );
        assert_eq!(event, HookEvent::NotOurs);
    }

    #[test]
    fn invalid_json_is_not_ours() {
        assert_eq!(parse(b"not json at all {{{"), HookEvent::NotOurs);
    }

    #[test]
    fn a_json_array_is_not_ours() {
        assert_eq!(parse(b"[1,2,3]"), HookEvent::NotOurs);
    }

    #[test]
    fn a_payload_naming_no_event_is_not_ours() {
        assert_eq!(parse(br#"{"session_id":"s1"}"#), HookEvent::NotOurs);
    }

    #[test]
    fn a_payload_naming_an_unknown_event_is_not_ours() {
        assert_eq!(
            parse(br#"{"hook_event_name":"SomethingNew","session_id":"s1"}"#),
            HookEvent::NotOurs
        );
    }

    #[test]
    fn a_payload_past_the_cap_is_not_ours() {
        let mut big = br#"{"hook_event_name":"SessionStart","session_id":""#.to_vec();
        big.extend(std::iter::repeat_n(b'a', MAX_EVENT_BYTES + 1));
        big.extend_from_slice(br#""}"#);
        assert_eq!(parse(&big), HookEvent::NotOurs);
    }

    #[test]
    fn a_payload_with_fields_this_crate_does_not_model_still_parses() {
        let event = parse(
            br#"{"hook_event_name":"SessionStart","session_id":"s1","cwd":"/repo","effort":{"level":"medium"},"permission_mode":"default","transcript_path":"/t.jsonl","background_tasks":[],"session_crons":[],"stop_hook_active":false,"a_field_from_the_future":42}"#,
        );
        assert_eq!(
            event,
            HookEvent::SessionStart(SessionStart {
                session_id: SessionId::new("s1"),
                source: None,
                cwd: Some(PathBuf::from("/repo")),
            })
        );
    }

    /// The measurement the whole module is pinned to: `0002` is the
    /// spawn itself, made by the main session, and carries no
    /// `agent_id`; `0004` is a call the subagent made, and carries one.
    /// Read through the same [`Envelope`] `parse` uses internally, so
    /// this is a test of the measurement, not of a guess about it.
    #[test]
    fn caller_agent_id_is_absent_on_the_spawn_and_present_on_a_subagents_call() {
        let spawn: Envelope =
            serde_json::from_slice(&fixture("0002-PreToolUse.json")).expect("parse 0002");
        assert_eq!(spawn.agent_id, None);
        assert_eq!(spawn.tool_name.as_deref(), Some("Agent"));

        let by_subagent: Envelope =
            serde_json::from_slice(&fixture("0004-PreToolUse.json")).expect("parse 0004");
        assert_eq!(by_subagent.agent_id, Some(AgentId::new("agent-01")));
    }

    /// `0001-PreToolUse.json` is a `Read`, made by the main session, not
    /// a malformed attempt at an agent event.
    #[test]
    fn fixture_0001_a_read_tool_call_is_not_ours() {
        assert_eq!(parse(&fixture("0001-PreToolUse.json")), HookEvent::NotOurs);
    }

    #[test]
    fn fixture_0002_the_spawn_is_an_agent_tool_call_with_no_caller_agent() {
        let event = parse(&fixture("0002-PreToolUse.json"));
        let HookEvent::AgentToolCall(call) = event else {
            panic!("expected an agent tool call, got {event:?}");
        };
        assert_eq!(call.caller_agent_id, None);
        assert_eq!(call.phase, ToolCallPhase::Pre);
    }

    #[test]
    fn fixture_0003_a_subagent_start_carries_its_agent_and_type() {
        let event = parse(&fixture("0003-SubagentStart.json"));
        assert_eq!(
            event,
            HookEvent::SubagentStart(SubagentStart {
                session_id: SessionId::new("session-0000"),
                agent_id: AgentId::new("agent-01"),
                agent_type: AgentType::new("general-purpose"),
                prompt_id: Some(PromptId::new("prompt-0000")),
            })
        );
    }

    /// `tool_response.agentId` is read only in the `Post` phase: a `Pre`
    /// or a `PostFailure` payload that somehow carried one still has no
    /// launched agent, because the type gives those phases nowhere to
    /// put it.
    #[test]
    fn only_a_post_carries_the_agent_it_launched() {
        for (name, want) in [
            ("PreToolUse", ToolCallPhase::Pre),
            (
                "PostToolUse",
                ToolCallPhase::Post {
                    launched_agent: Some(AgentId::new("agent-9")),
                },
            ),
            ("PostToolUseFailure", ToolCallPhase::PostFailure),
        ] {
            let payload = serde_json::json!({
                "hook_event_name": name,
                "session_id": "s1",
                "tool_name": "Agent",
                "tool_use_id": "t1",
                "tool_response": { "agentId": "agent-9" },
            })
            .to_string();
            let HookEvent::AgentToolCall(call) = parse(payload.as_bytes()) else {
                panic!("{name} on the Agent tool is ours");
            };
            assert_eq!(call.phase, want, "{name}");
        }
    }

    /// A `Post` without `tool_response.agentId` — no `tool_response` at
    /// all, one with no `agentId`, one that is not an object, or an
    /// `agentId` that is not a string — still parses, and names no agent
    /// rather than inventing one.
    #[test]
    fn a_post_without_an_agent_id_parses_with_none() {
        let responses = [
            None,
            Some(serde_json::json!({})),
            Some(serde_json::json!("text")),
            Some(serde_json::json!({ "agentId": 7 })),
        ];
        for tool_response in responses {
            let mut payload = serde_json::json!({
                "hook_event_name": "PostToolUse",
                "session_id": "s1",
                "tool_name": "Agent",
                "tool_use_id": "t1",
            });
            if let Some(response) = tool_response {
                payload["tool_response"] = response;
            }
            let bytes = payload.to_string().into_bytes();
            let HookEvent::AgentToolCall(call) = parse(&bytes) else {
                panic!("a Post on the Agent tool is ours: {payload}");
            };
            assert_eq!(
                call.phase,
                ToolCallPhase::Post {
                    launched_agent: None
                },
                "{payload}"
            );
        }
    }

    /// The measurement this phase's payload is pinned to: an Agent
    /// `PostToolUse` that returned at LAUNCH, carrying the agent it
    /// launched — the same agent the `SubagentStop` (`0010`) names.
    #[test]
    fn fixture_0009_an_async_launch_names_the_agent_its_stop_will_name() {
        let HookEvent::AgentToolCall(call) = parse(&fixture("0009-PostToolUse.json")) else {
            panic!("0009 is an Agent PostToolUse");
        };
        let ToolCallPhase::Post {
            launched_agent: Some(launched),
        } = call.phase
        else {
            panic!("0009 carries tool_response.agentId: {:?}", call.phase);
        };
        let HookEvent::SubagentStop(stop) = parse(&fixture("0010-SubagentStop.json")) else {
            panic!("0010 is a SubagentStop");
        };
        assert_eq!(launched, stop.agent_id);
        assert_eq!(call.session_id, stop.session_id);
    }

    /// The plugin owns worktrees and continuations now: a `WorktreeCreate`
    /// and a `SendMessage` call in either phase are payloads greenlift does
    /// not act on, recorded ones included.
    #[test]
    fn a_worktree_create_and_a_send_message_call_are_not_ours() {
        for name in [
            "0002-WorktreeCreate.json",
            "0006-PreToolUse.json",
            "0008-PostToolUse.json",
        ] {
            let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/hooks-native")
                .join(name);
            let bytes = fs::read(&path).unwrap_or_else(|e| panic!("read fixture {name}: {e}"));
            assert_eq!(parse(&bytes), HookEvent::NotOurs, "{name}");
        }
    }

    // The fixture walk lives in `tests/hook_event_fixtures.rs`, not
    // here. Two copies of one verification drift apart, and the copy
    // that drifts is the one nobody looks at; the integration test is
    // where a reader goes looking for "what do the real payloads do".
    // The tests above use inline payloads ON PURPOSE — they pin the
    // shapes a recording does NOT contain (malformed input, an unknown
    // event, an oversized body), which no fixture can demonstrate.
}
