export const meta = {
  name: 'memory-stasis-loop',
  description: 'Drive the WHOLE memory discipline toward stasis in ONE loop: compaction debt + un-captured backlog + decompose-due + anti-dump equilibrium + MAP path-currency + roadmap-currency. Each round measure the full scoreboard, dispatch the EQUIPPED agent for the highest-leverage pressure with a broad goal, re-measure, repeat until every discipline hits stasis. Loop length tracks the REAL outstanding workload, not a guessed round-count.',
  phases: [{ title: 'Loop' }],
}

// STASIS = the FULL discipline at equilibrium, not just compaction:
//   (1) compaction — no content debt, every spec captured, context-coverage in band
//   (2) NO DUMPS — pressure dirs / archive / stale shifts all clean (the cardinal rule; a dump
//       is the one thing that cannot graduate to EPR, so it is fixed FIRST)
//   (3) decompose-due — landed plans dissolved to zero residue
//   (4) PATH currency — MAP.md (the walk) current with the architecture seeds (the graph)
//   (5) ROADMAP currency — the vision x readiness roadmap current with the station state x backlog intents x cluster-state
//   (6) MEMORY HEAD readable — 0 MEMORY.md index rows past the harness load cap (index_unloaded);
//       an entry that can never be read is debt the loop must not report as stasis
// One loop, every discipline. It never pre-guesses length: dispatch until the numbers stop falling
// (convergence) or every dimension hits stasis. Deterministic measurement; agents only for judgment residue.

// Station six round (b), 2026-09-11: `placement-audit.py` was deleted with the kit. Its four
// renderings are two native verbs now — the PLACEMENT report (--ledger / --coverage / --focus /
// --stasis) and the BOUNDS headline, which is a sibling of it, not a flag on it.
// The workflow runtime has no Node globals (`process` is undefined): the binary comes from
// `args.eprBin` when a caller passes an object, else `epr` on PATH.
const EPR = (args && typeof args === 'object' && args.eprBin) || 'epr'
const AUDIT = `${EPR} flow report placement`
const HEADLINE = `${EPR} flow report --headline`
const ROUND_CAP = 10 // backstop only; the real stop is stasis / convergence

const MEASURE = {
  type: 'object',
  properties: {
    pressure_total: { type: 'number' },   // compaction debt: NEEDS-TRIAGE+MEM-UNLINKED+CLAIMED-ONLY+REGRESSED+SUPERSEDED+UNKNOWN
    uncaptured: { type: 'number' },        // un-reviewed specs/plans (decompose-coverage)
    decompose_due: { type: 'number' },     // landed plans past-due to decompose-self (headline `decompose:`)
    dumps: { type: 'number' },             // anti-dump: NO-EXIT + DRIFT-DEAD + DUMP + archive files + shifts past the ~14d budget
    path_drift: { type: 'number' },        // architecture seeds changed since MAP.md update (headline `path:`)
    roadmap_stale: { type: 'boolean' },    // roadmap artifact stale vs the station state x backlog intents x cluster-state (headline `roadmap:`)
    fold_behind: { type: 'boolean' },  // the native semantic fold is behind the tree (headline `index:`) — a REAL lag only
    index_attention: { type: 'string' },  // the `index:` line verbatim when it is NOT a lag a fold can drain (unusable / unreadable / last fold failed); '' otherwise
    cites_legacy: { type: 'number' },      // legacy doc path-cites to migrate to content-addressed envelopes (audit CITE-FORMAT-CANDIDATE)
    index_unloaded: { type: 'number' },    // MEMORY.md index rows past the harness load cap — entries no session can ever read (memory-index-drift.json)
    open_gaps: { type: 'number' },        // optional: stations not yet fulfilled, if the placement report prints them (never read from gap-items/*.json, retired)
    claimed_gaps: { type: 'number' },
    pressure_dirs_empty: { type: 'boolean' },
    stasis_score: { type: 'number' },
    at_stasis: { type: 'boolean' },        // compaction context-coverage within band
    dominant: { type: 'string', enum: ['needs-triage', 'mem-unlinked', 'superseded', 'claimed', 'regression', 'none'] },
  },
  required: ['pressure_total', 'uncaptured', 'decompose_due', 'dumps', 'path_drift', 'roadmap_stale', 'fold_behind', 'cites_legacy', 'index_unloaded', 'pressure_dirs_empty', 'stasis_score', 'at_stasis', 'dominant'],
}

// who drains what — equipped agents, BROAD goal, never step-by-step
const DISPATCH = {
  capture: { agentType: 'cartographer', goal: 'Capture the un-captured (needs-agent prose) specs/plans as named work: each stage worth a name becomes a station in its habit (use the `station-keeping` skill: `epr flow station add`, or `adopt` for a plan whose habit has no stations file yet), and each problem or ask becomes a backlog row (a new number, never a renumber). Cite source lines. Run `' + AUDIT + ' --coverage` for the queue. Lower `uncaptured` toward 0.' },
  'needs-triage': { agentType: 'librarian', goal: 'Classify NEEDS-TRIAGE docs (give a status + a place in the graph) and link UNLINKED memory; drive those numbers down. Your call which to act on.' },
  'mem-unlinked': { agentType: 'librarian', goal: 'Give unlinked memory entries a `cites:` to the system they describe, or let them go (forget). Lower MEM-UNLINKED.' },
  superseded: { agentType: 'historian', goal: 'Distill SUPERSEDED/abandoned docs into curated history records (gotcha + present-as-pointer + bidirectional canonical link) and retire the bodies to git. Empty the SUPERSEDED slots.' },
  claimed: { agentType: 'cartographer', goal: 'Rank the CLAIMED-ONLY items for verification (ci-investigator); do NOT trust checked boxes: a station is fulfilled when `epr flow context <habit atom>` says so. Order by leverage toward lowering the CLAIMED count.' },
  regression: { agentType: 'cartographer', goal: 'Surface the REGRESSED items as the rework queue (highest priority); rank them for a fix sprint.' },
  'decompose-due': { agentType: 'librarian', goal: 'A landed/superseded plan in an ACTIVE home is past-due to DECOMPOSE-SELF (headline `decompose:`). Dissolve it to ZERO residue per the compaction-loop spec + PLACEMENT.md: durable truth -> canonical seed, lesson -> curated history (present-as-pointer), unfinished -> backlog, body -> git. No dumping ground. Lower the decompose-due count.' },
  dumps: { agentType: 'historian', goal: 'A DUMP is forming (EQUILIBRIUM: NO-EXIT / DRIFT-DEAD / archive non-empty / shifts past the ~14-day budget). This is the CARDINAL violation — a dump cannot graduate to EPR. Decompose it to zero residue NOW: distill any lesson to curated history, retire the body to git, clear the dump. Restore structural equilibrium.' },
  'map-drift': { agentType: 'librarian', goal: 'Architecture seed(s) changed since MAP.md was last updated (headline `path:`) — the WALK is stale vs the GRAPH. Reconcile genesis/docs/content/elohim-protocol/architecture/MAP.md: update the affected domain stanza + the gap ledger so the new-developer spine still resolves. Keep INDEX (graph) and MAP (walk) consistent. Lower path-drift to 0.' },
  'roadmap-stale': { agentType: 'cartographer', goal: 'The roadmap is stale vs the station state x backlog intents x cluster-state x vision (headline `roadmap:`). Regenerate genesis/data/timeline/roadmap/vision-readiness-sprint-roadmap.md: re-rank by vision x readiness from the live station state (`epr flow context <habit atom>`, `epr flow stations --arrival`) + backlog intents (`epr flow backlog`) + cluster-state availability + the household-living-core gospel; refresh the single highest-leverage next move. The roadmap is a maintained readout, never a snapshot.' },
  cites: { agentType: 'librarian', goal: 'Un-sealed cite debt remains — docs authored this sprint whose cites are still plain paths (audit CITE-FORMAT-CANDIDATE; headline `cites:`). Run the deterministic born-linked sweep: `epr flow cites seal --all` (assigns id: slugs + converts legacy doc-cites to `<slug> | desc | fingerprint` envelopes + verifies, idempotent, ~0.1s when clean). Content-addressed cites survive file moves — this is what makes relocations free (held/ moves never break a link). If the sweep reports `✍ N cite(s) on the title-default desc`, author the relationship hints — dispatch the corpus-describe workflow or run `epr flow cites describe <doc> --slug <ref> --desc \'<hint>\'` per doc — that is the progressive-discovery payload. Lower `cites_legacy` toward 0.' },
  head: { agentType: 'storyteller', goal: 'MEMORY.md index rows sit past the harness load cap (the `unloadedRows` of `epr flow memory project --index --json`) — entries that cost tokens to write and that NO session can ever read. This is the HEAD-COMPACTION lane of /memory-ceremony Phase 1c and it is yours: triage the lowest-value index rows with your three verbs. Memorialize a project note whose incident an umbrella already carries, a history doc, or a spec into that umbrella as an `index: false` member; graduate a row whose lesson a canonical story can carry to genesis/data/stories/; hold what is not ready. Feedback notes stay unless a surviving entry duplicates them. Then re-project: `epr flow memory project --index --budget memory-index-bytes@1 --out .claude/memory/MEMORY.md`. Per-entry description trimming is necessary and NOT sufficient — real relief is population work. Lower `index_unloaded` to 0.' },
  fold: { agentType: 'librarian', goal: 'The native semantic fold is behind the tree (headline `index:` — `index-fold-lag-ceiling@1`, derive fold-lag) — the semantic route would answer from a stale view. Read `epr flow memory index status` for the lag, then run `epr flow memory index fold` (it folds at most `limits.fold_files_per_run` files a run; repeat until the lag is 0 and the attestation reads `complete`). The fold is flock-guarded, so a `busy` reply means another fold already holds the store — wait and re-read, never force. MemPalace is the optional visitor, no longer a headline gate: re-mining the palace is not part of this drain. Restore index freshness.' },
}

phase('Loop')
let prevRemaining = Infinity
let dry = 0
let round = 0
const history = []

while (round < ROUND_CAP) {
  round++

  // 1. MEASURE (deterministic, cheap) — an agent runs the tools and returns the FULL scoreboard
  const m = await agent(
    `Run, from /projects/elohim, and return the numbers as the schema. Edit NOTHING.\n` +
    `  ${AUDIT} --ledger --json   -> pressure_total = sum of rows whose state is one of NEEDS-TRIAGE, MEM-UNLINKED, CLAIMED-ONLY, REGRESSED, SUPERSEDED, UNKNOWN-STATUS; dominant = the largest of those classes ('none' if pressure_total is 0); open_gaps/claimed_gaps only if the report prints them (the `gap-items/*.json` store is retired; station state is read with `epr flow stations --arrival` and `epr flow context <habit atom>`).\n` +
    `  ${AUDIT} --coverage --json -> uncaptured.\n` +
    `  ${HEADLINE}                -> fold_behind = true ONLY for a real lag a fold can drain: the \`index:\` line reports \`N files behind the fold\` and does not end \`✅\` (past the hard bound, or \`⚠ last fold degraded\`). Every other reading is NOT behind: \`index: skipped — no fold\` (nothing folded; a first-fold decision for the operator), \`index: skipped — fold unusable (…)\`, \`index: skipped — fold status unreadable …\` and \`index: ⚠ last fold failed (…)\` — a fold dispatched into those would fail the same way. For those four, set index_attention = the \`index:\` line verbatim (else '') so the loop REPORTS it instead of draining it. There is no \`mempalace:\` dimension any more: the palace is the declared visitor and its mine left the headline 2026-09-24. There is no \`memkit:\` dimension any more: the report tier it bounded was removed 2026-09-11 and its bound is \`status: superseded\`, so the headline prints \`memkit: retired\` and nothing reads it.\n` +
    `  ${AUDIT} --ledger --json   -> decompose_due = the count of rows whose state is SUPERSEDED or REGRESSED in an ACTIVE home (the \`decompose:\` number); roadmap_stale / path_drift come from the same payload's \`gaps\` and the map-currency bound (\`${EPR} flow report --bound map-currency-drift-ceiling --json\` -> contributingFolds).\n` +
    `  ${AUDIT} --stasis           -> STRUCTURAL EQUILIBRIUM section: dumps = NO-EXIT + DRIFT-DEAD + DUMP + archive(_retired) file count; pressure_dirs_empty = true iff every pressure dir shows 0 docs.\n` +
    `  epr flow cites stamp --all 2>/dev/null | grep -oE "stamped: [0-9]+" ; python3 .epr-meta/elohim/lenses/memory/memory-coherence-audit.py 2>/dev/null | grep -oE "format-candidate \\(cites_legacy\\): [0-9]+"  -> cites_legacy = the format-candidate count (legacy doc-cites to migrate to envelopes).\n` +
    `  Also run: find .claude/shifts -name '*.md' -mtime +14 2>/dev/null | wc -l  -> ADD that count to dumps (stale shift narration past the ~14-day budget is a dump).\n` +
    `  epr flow memory project --index --budget memory-index-bytes@1 --json  -> index_unloaded = the LENGTH of the \`unloadedRows\` array (MEMORY.md rows past the harness load cap).\n` +
    `  ${AUDIT} --stasis --json   -> stasis_score (composite context-coverage) and at_stasis (within +-margin band AND hard dims pass).\n` +
    `Return only the measured numbers.`,
    { label: `measure:r${round}`, phase: 'Loop', schema: MEASURE, model: 'haiku' },
  )

  const remaining = m.pressure_total + m.uncaptured + m.decompose_due + m.dumps + m.path_drift + m.index_unloaded + (m.roadmap_stale ? 1 : 0) + (m.fold_behind ? 1 : 0)
  history.push({ round, remaining, stasis_score: m.stasis_score, uncaptured: m.uncaptured, pressure: m.pressure_total, decompose_due: m.decompose_due, dumps: m.dumps, path_drift: m.path_drift, roadmap_stale: m.roadmap_stale, fold_behind: m.fold_behind, index_unloaded: m.index_unloaded })
  log(`round ${round}: coverage=${(m.stasis_score * 100).toFixed(1)}% · pressure=${m.pressure_total} · uncaptured=${m.uncaptured} · decompose-due=${m.decompose_due} · dumps=${m.dumps} · path-drift=${m.path_drift} · roadmap-stale=${m.roadmap_stale} · fold-behind=${m.fold_behind} · index-unloaded=${m.index_unloaded}`)
  if (m.index_attention) log(`round ${round}: index needs the operator, not a fold — ${m.index_attention}`)

  // 2. STASIS? "done" = EVERY discipline at equilibrium: compaction in band + captured + no dumps +
  //    decompose-due drained + MAP current + roadmap current + index fresh
  //    + the MEMORY.md head inside the harness load cap (no index row is unreadable).
  if (m.at_stasis && m.uncaptured === 0 && m.decompose_due === 0 && m.dumps === 0 && m.path_drift === 0 && !m.roadmap_stale && !m.fold_behind && m.index_unloaded === 0) {
    log(`STASIS reached at round ${round}: all disciplines at equilibrium (compaction ${(m.stasis_score * 100).toFixed(1)}%, no dumps, MAP + roadmap current, capture complete).`)
    break
  }
  // 3. CONVERGENCE? (numbers stopped falling — diminishing returns / operator-or-env residual)
  if (remaining >= prevRemaining) {
    dry++
    if (dry >= 2) {
      log(`Convergence: remaining (${remaining}) has not fallen for 2 rounds — stopping. Residual needs operator judgment / verification (ci-investigator) / blocked-by-env.`)
      break
    }
  } else {
    dry = 0
  }
  prevRemaining = remaining

  // 4. DISPATCH the highest-leverage pressure. Priority: DUMPS first (cardinal: no dumps, ever) ->
  //    capture (can't drain what isn't surfaced) -> decompose-due -> compaction debt -> path -> roadmap -> claimed.
  const which =
    m.dumps > 0 ? 'dumps' :
    m.uncaptured > 0 ? 'capture' :
    m.decompose_due > 0 ? 'decompose-due' :
    (m.pressure_total > 0 && m.dominant !== 'none') ? m.dominant :
    m.path_drift > 0 ? 'map-drift' :
    m.roadmap_stale ? 'roadmap-stale' :
    m.fold_behind ? 'fold' :
    m.index_unloaded > 0 ? 'head' :
    m.cites_legacy > 0 ? 'cites' :
    'claimed'
  const d = DISPATCH[which] || DISPATCH.capture
  log(`round ${round}: dispatching ${d.agentType} for "${which}" (highest-leverage drain).`)
  await agent(
    `${d.goal}\n\nYou are draining the unified memory-stasis budget toward 0; this is round ${round}. Use the deterministic tools ` +
    `(\`${AUDIT} --ledger / --coverage / --focus / --stasis\`, \`${HEADLINE}\`, \`${EPR} flow project\`, ` +
    `\`.epr-meta/elohim/lenses/prior-art/spec-coherence-index.py\`) per ` +
    `.epr-meta/elohim/lenses/LIFECYCLE.md, genesis/docs/PLACEMENT.md, and the compaction-loop spec ` +
    `(genesis/docs/superpowers/specs/2026-06-02-spec-plan-compaction-loop-design.md). Lower YOUR pressure number; how is your judgment. ` +
    `Cardinal rule: NO DUMPING GROUNDS — decompose to zero residue, curated history is present-as-pointer. ` +
    `Do not touch BLOCKED-BY-ENV work (it can't be validated). When done, the next round re-measures.`,
    { label: `drain:r${round}:${which}`, phase: 'Loop', agentType: d.agentType },
  )
}

// final measurement so the return reflects reality after the last drain
const finalCov = await agent(
  `Run from /projects/elohim: ${AUDIT} --stasis --json, ${AUDIT} --coverage --json, ${AUDIT} --ledger --json and ${HEADLINE}. Return the MEASURE schema ` +
  `(pressure_total, uncaptured, decompose_due, dumps, path_drift, roadmap_stale, fold_behind, index_attention (per the same rule as the round measure), open_gaps, claimed_gaps, pressure_dirs_empty, stasis_score, at_stasis, dominant), plus index_unloaded = the length of \`unloadedRows\` from \`epr flow memory project --index --json\`. Edit nothing.`,
  { label: 'measure:final', phase: 'Loop', schema: MEASURE, model: 'haiku' },
)

const reached = finalCov.at_stasis && finalCov.uncaptured === 0 && finalCov.decompose_due === 0 && finalCov.dumps === 0 && finalCov.path_drift === 0 && !finalCov.roadmap_stale && !finalCov.fold_behind && finalCov.index_unloaded === 0

return {
  rounds: round,
  reached_stasis: reached,
  final_score: finalCov.stasis_score,
  index_attention: finalCov.index_attention || '',  // an index reading a fold cannot drain — the operator's, not the loop's
  final: { uncaptured: finalCov.uncaptured, decompose_due: finalCov.decompose_due, dumps: finalCov.dumps, path_drift: finalCov.path_drift, roadmap_stale: finalCov.roadmap_stale, pressure: finalCov.pressure_total, index_unloaded: finalCov.index_unloaded },
  history,
  note: 'One loop, every discipline. It drains compaction debt, un-captured prose, decompose-due plans, forming dumps (cardinal — fixed first), MAP path-drift, and roadmap staleness until all hit equilibrium or stop falling. Residual unfulfilled stations and backlog rows are the implementation work for /plan; CLAIMED items await ci-investigator; blocked-by-env is held, not failed.',
}
