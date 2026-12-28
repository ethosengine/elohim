---
id: "backlog-agent-wisdom-gate-and-claude-models-follow-ups"
kind: "backlog"
contentType: "backlog-item"
contentFormat: "markdown"
title: "The wisdom gate allows when nobody answered, and what else is open since the Claude backend follows model families"
slug: "agent-wisdom-gate-and-claude-models-follow-ups"
written: "2026-12-26"
author: "claude-opus-5-6"
status: "open"
priority: "medium"
area: "elohim-agent"
tags: [elohim-agent, wisdom-gate, anthropic, models, fail-open]
---

# After the Claude backend follows model families

`AnthropicBackend` no longer names a Claude release. It asks the Models API for the newest active model of
a family (`elohim/elohim-agent/elohim-agent-service/src/backend/claude_family.rs`), keeps the answer for an
hour, and drops it when that model returns a 404. The rows below were left open on purpose. Each can be
taken alone. Line numbers are those of 2026-12-26; search for the names.

Checks for all rows: `cargo test` in `elohim/elohim-agent/elohim-agent-service` and in
`elohim/elohim-agent/gate-client`, run by hand with `RUSTFLAGS=""` and a `CARGO_TARGET_DIR` of their own.
No gate runs them (Row 6): a change there selects `doorway` and `steward-node`, which only build against
these crates. A change under `elohim/elohim-agent/**` also selects an Edge build, which restarts the alpha
fleet: land it with other work that needs a restart anyway.

## Row 1: the wisdom gate allows when nobody answered (open, medium)

Two places have to change together. Changing only the first has no effect.

- `elohim-agent-service/src/wisdom.rs`, `invoke_wisdom_with_backend`: no backend, an unavailable one, a
  failed call and an answer that cannot be parsed all return `stub_response`, whose decision is `Allow`
  with the phase `DevContext`. A failed model lookup and a refusal by Claude
  (`LlmError::ContentFiltered`) arrive as a failed call.
- `gate-client/src/dag/executors/synthesize.rs`, `build_status`: the builders `decline-from-wisdom` and
  `allow-or-decline-from-wisdom` turn every decision except `decline` into `GateStatus::Allow`. So
  `escalate`, `need-deeper` and a missing decision are allowed too.

To decide first: which of these cases may still allow. Allowing without any configured backend is what
development relies on, and tests state it. Proposal: a refusal, a failed call and an unreadable answer
become `Escalate` when a backend is configured; without one nothing changes.

Done when: tests show each case with and without a backend, and that an `escalate` from wisdom reaches the
caller as `GateStatus::Escalate` through both builders. Ask the steward before it goes live, because
requests that pass today would then wait for a person.

## Row 2: the agent SDK sidecar still names one Haiku release (open, low)

`elohim/elohim-agent/elohim-agent-sdk/src/server.ts:26` and `src/invoke.ts:69` name
`claude-haiku-4-5-20251001`. It is still served and will be retired one day, as the names in the Rust
backend would have been.

Done when: both follow the family or read one setting, and a test fails on a dated model name in `src/`.

## Row 3: nobody has sent a real message through the new backend (open, medium)

The lookup was run against the live model list. The Messages request itself was only run against a mock:
API version `2026-10-21`, no `temperature`, effort `medium` where the model reports it, and 16,000 tokens
for thinking on top of the caller's limit. A new release that rejects one of these makes every call fail
until the code changes, and by Row 1 the gate then allows.

Done when: one request and one streamed request with a short prompt have succeeded for Sonnet, Opus and
Haiku, with the model name and the token counts written here. This costs money: ask the steward first.

## Row 4: what thinking costs here (open, low)

Every call may now use up to 16,000 more output tokens than its caller asked for (`THINKING_ALLOWANCE` in
`backend/anthropic.rs`). `Usage` reports what was used, and nobody has compared it with before.

Done when: the token counts of Row 3 say whether the allowance or the effort should be lower for the
wisdom gate, whose answer is a short JSON object.

## Row 5: a long answer that is not JSON can panic the gate (open, medium)

`invoke_wisdom_with_backend` logs `&response.content[..response.content.len().min(200)]`. This cuts at a
byte. If byte 200 is inside a character, for example an accented letter or an emoji, Rust panics.
Found by reading on 2026-12-26 and not reproduced. It is older than the change to families.

Done when: a test with such an answer returns a response, and the preview is cut between characters.

## Row 6: no gate runs the tests of these crates (open, medium)

`elohim/elohim-agent` has no `build-manifest.json`, and neither the root `justfile` nor the gates of
`doorway` and `steward/node` name its crates. A test that breaks there reaches `dev` unnoticed.

Done when: a gate project covers `elohim-agent-service`, `gate-client`, `gate-client-zome` and `gate-types`
with format, clippy and tests, and `just gate elohim-agent` selects it.

Delta, 2026-12-28: `cargo test --locked` in `gate-client` compiles again (7700f40afe). `phase4_e2e` now declares
`required-features = ["testing"]`, so full coverage needs a second run with `--features testing`. Ethosengine ran both by
hand. The row stays open: no gate runs them.

## Row 7: an error inside a stream looks like a finished answer (open, medium)

In the Claude backend an error event inside a stream ends as a normal stop, so an answer that was cut off reads as
complete. Found by ThinkPad's review on 2026-12-27, not reproduced.

Done when: a stream with an error event returns an error to the caller, and a test shows it.

## Row 8: a character split over two chunks is damaged (open, low)

`backend/anthropic.rs` runs `String::from_utf8_lossy` on each chunk of a stream. A character whose bytes arrive in two
chunks becomes replacement marks.

Done when: the bytes are joined before they are read as text, and a test splits a character over two chunks.
