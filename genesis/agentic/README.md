# genesis/agentic

AI coding agents (Claude, Codex) work in this repository in sessions, several at once on one person's device: a laptop,
a server or a cloud workspace. This directory holds what those sessions share: one policy file, `berth` (the
command that records which sessions are working, what they hold and the notes between them), guards for disk and memory, the launcher for long unattended work
("delivery shifts"), and the loop that answers a session that has stopped to wait.

**To check, land or release a change, start with the skill `drive-ci-cd`**
(`.claude/skills/drive-ci-cd/SKILL.md`; a skill is a page of instructions an agent loads for one kind of task). It
covers choosing the device that pushes, what each refusal means, Jenkins, updates and who may do what. The gates
themselves (the checks a push must pass) live in `genesis/orchestrator/`.

## What is here

| Path | What it is | Read more |
|---|---|---|
| `pool-policy.json` | One settings file: limits for shared build folders, disk and memory; when an earlier passed check may stand in for a new run; how devices take turns and land changes on each other; when the test fleet and the background service may restart. Only the steward, the person whose devices these are, decides to change it | the `_comment` keys inside the JSON |
| `bin/` | Command-line tools and daemons: `berth` (sessions, leases, notes), `cargo-pool`, `worktree-retire`, `ram-guard`, `io-guard`, landing helpers | [`bin/README.md`](bin/README.md) |
| `compute/` | Runs a measure or a gate on another device or a provider; `just measure` is the way in | the comment at the top of each script |
| `native-epr-bootstrap.mjs` | First install of `epr`, the command-line tool for work records and devices, on a device that has none. It compiles; later releases arrive through `epr device arrive` | the comment at the top of the file |
| `bin-head-notice.py` | Tells a session that its pinned tool is older than the installed one | the comment at the top of the file |
| `agent-runtimes.json`, `commit-attribution.py` | How each agent runtime is named in commit trailers | root `CLAUDE.md`, "Session discipline and commit attribution" |
| `shift.py`, `shift_*.py`, `shift-*.json`, `shift-apparmor/` | The bounded delivery shift for Claude and Codex | [`SHIFT.md`](SHIFT.md) |
| `stasis_control.py`, `stasis-settings.patch.json` | The loop that answers stalled sessions | [`stasis-policy-operations.md`](stasis-policy-operations.md) |
| `palette.mjs`, `generalize.mjs`, `data/safety-taxonomy.json` | Match and tidy the command allowlist in `.claude/settings.json` | skill `generalize-permissions` |
| `readiness.mjs`, `objective.mjs`, `measure-pipelines.mjs`, `scripts/` | Older shift checks and Jenkins counters | `genesis/docs/superpowers/specs/2026-04-16-agentic-developer-loop-design.md` |

## Run the tests

Run `pnpm install` once at the repository root; there is no `package.json` here. Then, from the root:

```sh
just gate                    # picks the gates for the files you changed
just gate agentic-shift      # shift*.py, berth, the build pool and editor-server tests
just gate dialogue-stasis    # stasis*.py
just gate agentic-tools      # the other Python tests here and in bin/

python3 -m unittest genesis/agentic/berth_test.py   # one Python file
node --test genesis/agentic/palette.test.mjs        # one Node file
```

Each exits 0 when it passes. Tests stand beside their subject; `fixtures/` is their data.
