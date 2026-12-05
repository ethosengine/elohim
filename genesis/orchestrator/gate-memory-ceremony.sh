#!/usr/bin/env bash
# The memory-ceremony gate: the root justfile's `_gate-memory-ceremony` runs exactly
# `bash genesis/orchestrator/gate-memory-ceremony.sh` from the checkout root. Moved here from the
# justfile's line-wise recipe unchanged (F3 slice 1, ruling H5): each line below ran as its own
# `sh -cu` from the checkout root, so each runs here in its own subshell from the checkout root
# (the two `cd genesis/a2o` lines stay separate), and the first line to fail ends the gate with its
# code. Just echoed each line before running it; this script does not.
#
# Exercise the agent journey against the same native binary just built in the manifest-selected
# pool slot; the Cucumber profile owns isolated local fixtures.
set -u

# Station six round (a) (2026-09-11): genesis/scripts/memory_balance.py, its shell wrapper
# and its unittest are deleted. The paired burden/benefit measure is native —
# elohim/eprfs/epr-cli/src/flow/memory/footprint.rs (METHOD_VERSION bounded-memory-balance-v1),
# gated below by --test flow_memory_footprint, whose pinned normalized digest is asserted
# unconditionally and does not need the Python oracle to be present.
# One build command, the same package set as the eprfs gate's ingest (eprfs-ingest.sh),
# and `--workspace` on the tests below, the same feature set as `_gate-eprfs`: this gate shares
# the eprfs slot, and a `-p elohim-epr-cli` build resolves features differently, so it
# recompiled the workspace and its test binaries after the eprfs gate had just built them
# (measured 2026-11-17: about 790 s of this gate's 1152 s).
# The hooks suite's session-envelope fixture copies bin-launch from beside debug/epr.
(cargo build --manifest-path elohim/eprfs/Cargo.toml -p elohim-epr-cli --bin epr -p elohim-device-runtime --bin bin-launch --features elohim-epr-cli/blob-store) || exit $?
# Station five (2026-09-10): the recall executor and the identity-closed corrections view are
# native. These two binaries carry the 60 Python recall cases (54 counterparts + 6 retired as
# out-of-process artefacts); the Python suite and its scripts are gone.
(cargo test --manifest-path elohim/eprfs/Cargo.toml --workspace --test flow_memory_recall --test flow_concerns_corrections --test flow_memory_footprint --test flow_memory_recall_golden --test flow_memory_recall_lens --test flow_memory_recall_sample --test flow_report --test flow_report_fold_lag) || exit $?
# Governed-discovery station 4 (final review, ruling I3): the native semantic provider's own
# suites — the fold, the semantic and lexical routes, first-screen fusion, the pinned embedder
# and the index declarations — run in the gate that covers the station.
(cargo test --manifest-path elohim/eprfs/Cargo.toml --workspace --test flow_memory_recall_fold --test flow_memory_recall_semantic --test flow_memory_recall_fusion --test flow_memory_recall_lexical --test flow_memory_recall_embedder --test flow_memory_recall_index) || exit $?
# Station four (2026-09-10): the memory-index projection router and the relocated memory
# lenses. Station six round (b) (2026-09-11) removed the kit leg from every hook, so these
# now pin the INVERTED contract: a drift signal is a fold and only a fold, and the index
# projection STANDS DOWN rather than falling back. Nothing else ran .claude/hooks/__tests__ —
# the same verification-that-never-runs shape pre-push names for .claude/scripts/_lib/__tests__.
(EPR_BIN="$CARGO_TARGET_DIR/debug/epr" python3 -m unittest discover -s .claude/hooks/__tests__ -p '*_test.py') || exit $?
(python3 .epr-meta/elohim/lenses/memory/__tests__/memory_coherence_audit_test.py) || exit $?
(cd genesis/a2o && EPR_BIN="$CARGO_TARGET_DIR/debug/epr" pnpm exec cucumber-js --profile ceremony) || exit $?
(cd genesis/a2o && EPR_BIN="$CARGO_TARGET_DIR/debug/epr" pnpm exec cucumber-js --profile collective-memory) || exit $?
