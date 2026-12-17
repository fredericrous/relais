+++
type = "research"
mode = "hitl"
status = "closed"
blocked_by = []
repos = ["homelab", "relais"]
+++
# Does a pod reach Claude, Codex and Qwen end to end through the homelab CLIProxyAPI

## Question

Test t03's amended direction live, in a pod in the `relais` namespace, before
any worker pod is built. The pod calls the homelab CLIProxyAPI with a proxy
access key and nothing else:

- Claude Code in the pod, with `ANTHROPIC_BASE_URL` set to the proxy:
  `/v1/messages` streaming and a tool-use round trip;
- the same for one Codex and one Qwen model;
- prompt caching (a second identical request shows
  `cache_read_input_tokens` > 0);
- how spend shows up in relais's ledger, and in the proxy's own usage view;
- what a quota or rate breach on one OAuth account returns, and whether the
  proxy moves to another account.

It is hitl: the person signs the OAuth accounts in through the management
center.

## Progress 2026-11-11

t27 and t28 are closed, so nothing blocks this ticket. The person tested one
thing themselves: **the CLIProxyAPI is reachable from the cluster.** The
checks above (Claude Code streaming and tool use, Codex and Qwen, prompt
caching, ledger spend, quota behaviour) are **not yet tested**, so the ticket
stays open. A Coder workspace pod (namespace `code-server`) is a second client
worth testing; the shared token budget across nodes is the open question
tracked in the agents-many-nodes programme (homelab repo).

## Look at

- t27's Resolution: the proxy's address, how a key reaches the pod, and the
  egress rule.
- t28's Resolution: which accounts the homelab proxy holds.
- `kubernetes/homelab/apps/litellm/` and `docs/operations/litellm-tailnet-api.md`
  in homelab: how the Mac's proxy already talks to Qwen.
- t05 (namespace quota) and t09 (pod floor).

## Answer looks like

One row per check above, with the request, the expected result, the actual
result and the evidence (a response excerpt, a ledger row). Then one line:
the direction holds, or it fails on a named check.

## Resolution

gist: the direction holds: a plain pod holding only the `relais` access key reached Claude, Codex and Qwen through `cliproxy:8317` with streaming, tool-use round trips and prompt caching, and Claude Code ran a Bash tool call; ledger spend and a live quota breach were not exercised.

Run 2026-12-17 by a session the person asked to run it ("let's do all", after
asking why no session runs on homelab). No OAuth sign-in was needed: the
accounts were already in the proxy.

**Setup.** The `relais` namespace this ticket names does not exist. A
throwaway namespace `t24-probe` held one pod and one Secret, a copy of
`cliproxy/cliproxy-key-relais` (the relais client key t27 planned). The pod ran
the an-t48 actor image (`docker.io/an-t05/relais-actor@sha256:243a4c7b…`,
pulled through the node's docker.io mirror; the `192.168.1.43:5000/` name fails
with "HTTP response to HTTPS client") as uid 1000, non-root, all capabilities
dropped, no ServiceAccount token. It called
`http://cliproxy.cliproxy.svc.cluster.local:8317`. CLIProxyAPI is
`eceasy/cli-proxy-api:v8.0.59`. The namespace was deleted afterwards. The
probe script was `/tmp/t24/probe.py` on the Mac, not kept.

| Check | Request | Expected | Actual |
| --- | --- | --- | --- |
| models | `GET /v1/models` | the key sees all three families | Claude (`claude-haiku-5-5`, `claude-sonnet-5-5`, `claude-opus-5-5`, …), Codex (`gpt-6-luna`, `gpt-6.3-astra`, …), `qwen3.6:35b-a3b` (`owned_by: qwen-homelab`) |
| Claude streaming | `/v1/messages`, `claude-haiku-5-5`, `stream: true` | SSE to `message_stop` | 200 in 1.2 s; `message_start`, `content_block_delta` ×2, `message_delta`, `message_stop`, `ping` |
| Claude tool use | `get_weather` tool, then `tool_result` "18C, sunny" | `tool_use`, then an answer using it | `stop_reason: tool_use`, input `{"city":"Paris"}`; then "The weather in Paris is 18°C and sunny." |
| Prompt caching | the same 14.5k-token system block with `cache_control`, twice | second call reads the cache | 1st: `cache_creation_input_tokens` 14538, read 0; 2nd: creation 0, `cache_read_input_tokens` 14538 |
| Codex streaming | `/v1/chat/completions`, `gpt-6-luna`, stream | chunks to `[DONE]` | 200 in 2.9 s, 7 chunks, ends `data: [DONE]` |
| Codex tool use | OpenAI function tool, then the tool message | a call, then an answer | `get_weather({"city":"Paris"})`, then "It's sunny and 18°C in Paris." (1.3 s + 1.2 s) |
| Qwen streaming | as Codex, `qwen3.6:35b-a3b` | chunks to `[DONE]` | 200 in 0.4 s, 7 chunks, ends `data: [DONE]` |
| Qwen tool use | as Codex | a call, then an answer | `get_weather({"city":"Paris"})`, then "The weather in Paris is 18°C and sunny."; `cached_tokens` 304 of 327 on the second call |
| Claude Code | `claude -p` (2.1.337) with `ANTHROPIC_BASE_URL` and `ANTHROPIC_API_KEY` = the key, `--allowedTools Bash`, "run uname -m" | a tool call, then its output | `is_error: false`, result `x86_64`, 2 turns, 2.9 s, $0.0025; cache read 17897 tokens |
| Proxy usage view | `GET /v0/management/usage` with the management key | per-key usage | 404 on v8.0.59 (`usage-statistics-enabled` reads `true`). v8 serves usage as a queue, `GET /v0/management/usage-queue`, whose handler pops records (`PopOldest`). It was not read, so the records the CPAM panel reads stay in the queue. From the source (`sdk/cliproxy/usage/manager.go`, v8.0.20 local checkout) a record carries both `APIKey` (the client key) and `AuthID`/`AuthIndex` (the upstream account), which answers t27's "which key": both |
| relais ledger | a relais run in the pod | a ledger row | **not tested**: nothing in the pod ran relais. an-t42 found relais runs refused in the actor (its grant is keyed on `origin`). The Mac's relais already spends through this proxy (t28), so ledger rows from proxy traffic exist; pods do not write them yet |
| Quota breach | provoke a 429 on one account | the proxy moves on | **not provoked**, so as not to burn a real account. The config sets no `retry` block, so the defaults apply: `request-retry: 3` further rounds on 403/408/429/5xx, `max-retry-credentials: 0` (try every credential), `max-retry-interval: 30` s of cooldown wait (`config.example.yaml`). The proxy's log for the last 7 days holds no 429 |

**Gotchas for whoever builds the worker pod.** The actor image sets `TMPDIR`
under `/home/agent`, so Claude Code run under another uid fails with `EACCES …
/home/agent/tmp/claude-1000` until `TMPDIR=/tmp`. Nothing guards
`cliproxy:8317` at ingress (its two CiliumNetworkPolicies only deny egress to
`vault`), so any pod with the key reaches it; the default-deny egress t27
planned for `relais` exists nowhere yet, since the namespace does not.

**The direction holds** for Claude, Codex and Qwen from a pod with one access
key. Open, and not this ticket's: the ledger row of a run made in a pod (it
needs relais runs in a pod, t02), and a 429 seen live.
