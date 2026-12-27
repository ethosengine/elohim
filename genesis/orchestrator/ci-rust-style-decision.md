---
id: ci-rust-style-decision-2026-12-19
status: Draft
cites: []
---

# Should one Rust preparation decide every landing scope?

**Keep shared preparation advisory.** The steward authorized a one-device cutover only after the trial and required reviews pass. Prebuilt binaries still need separate approval.

## What we measured

[Qualification](ci-qualification.md) compared primary JSON, both companion reports and exit codes across 28 scopes as root and UID 1234. All matched. The non-root run needed readable Git objects. The 16 paired fixtures include a safety-only refusal. At `e125f7b5125b`, one preparation covered nine distinct scopes and all 11 status readings matched. The orchestrator-tree readings at `8cbe3cac4199` and `3574d36d5f3c` also matched. Landing status alone cannot establish identical diagnostics.

Jenkins dev [2717–2725](https://jenkins.ethosengine.com/job/elohim-orchestrator/job/dev/2725/) passed Rust Style in 392–398 seconds each. Build 2720 was unstable overall. Builds 2722–25 matched full-tree status in 395.816, 395.927, 397.081 and 396.623 seconds of paid stage time. Their full-tree shadow had zero companion parses. This leaves scoped companion coverage to local qualification.

## Decisions and consequences

1. **Keep the current check.** Prepare once for advisory V2. V1 and both companion scans still decide each distinct scope. Within a run, identical comparisons can share measured green or red by baseline, head tree, scope, checker and settings. Dirty worktrees, malformed entries and unmeasured results require fresh checks. A shadow failure leaves the paid verdict intact. This costs repeated scans but limits the effect of a missed scope or changed diagnostic.
2. **After qualification, authorize shared checking.** This would remove repeated parsing across scopes. A stale baseline, omitted file or semantic difference could then clear several gates incorrectly. Require complete scope accounting and propagate every primary and companion refusal. An incomplete preparation must run the existing authoritative checks. If those cannot run, block the landing.
3. **Separately authorize artifact reuse.** This can avoid compilation with either checker. Require an immutable producer, independent validator, approved keys, rotation and revocation. Bind artifacts to sources, dependencies, compiler, flags and workspace. Rebuild locally on missing bytes, corruption, identity mismatch or changed inputs. A failed rebuild must stop the check.

## Trial and reversal

In advisory mode compare ten consecutive dev landings that request Rust checks. Accumulate coverage across cargo scopes and both user modes. Replay refusal fixtures and compare reports and exits. Extend until coverage is complete. Stop on any mismatch, missing reading, stale base or swallowed error. Restart the count after correcting a fault. Obtain the required independent reviews before switching one device. Expansion requires separate approval. Retain the paid path for comparison. To reverse a cutover, revert the runner and CI call sites to V1 plus both companion checks, invalidate shared results and rerun the affected range. Disable artifact retrieval separately and rebuild from pinned sources.

Run with `RUST_STYLE_TRIAL=1 RUST_STYLE_SHADOW_V2=1` and retain the paired reports, paid comparisons and successful settlement for each range. On 27 December, 16 traceable local matches covered 18 scopes under UID 0 with gaps in the record. A separate replay from `d60bab23b549` to `b7c5725deaba` matched all 28 scopes under UID 0 and UID 1234. Replays cannot fill gaps in the landing sequence. Start a fresh count with the cross-scope baseline check.

Two local test-signer simulations averaged **15.3% below the 56.866 s warm baseline**. Report production savings only after two genuinely optimized Jenkins builds with comparable paid baselines, verified hits and measured stage times.
