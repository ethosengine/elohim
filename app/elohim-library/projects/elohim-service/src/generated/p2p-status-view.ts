/* eslint-disable @typescript-eslint/consistent-indexed-object-style */
/* Generated from protocol schema: views/p2p-status-view.schema.json -- DO NOT EDIT */

/**
 * NAT status detected by autonat
 */
export type NatStatus = 'unknown' | 'public' | 'private';
/**
 * Relay mode this node is running in
 */
export type RelayMode = 'disabled' | 'client' | 'server' | 'both';

/**
 * P2P node status for observability. Source of truth: libp2p Swarm state + in-memory replication tracker + SQLite drain query (Operational, Category C). Reconstructed per request. Not persisted.
 */
export interface P2PStatusView {
  /**
   * libp2p PeerId (base58 encoded)
   */
  peerId: string;
  /**
   * Multiaddrs this node is listening on
   */
  listenAddresses: string[];
  /**
   * Number of currently connected peers
   */
  connectedPeers: number;
  /**
   * Configured bootstrap node multiaddrs
   */
  bootstrapNodes: string[];
  /**
   * Number of Automerge sync documents
   */
  syncDocuments: number;
  natStatus: NatStatus;
  /**
   * Number of active relay reservations
   */
  relayReservations: number;
  /**
   * Addresses announced to the network
   */
  announceAddresses: string[];
  relayMode: RelayMode;
  replication: ReplicationStatusView;
  /**
   * Drain queue state. null when DB pool or query unavailable — treat as 'data not available', NOT 'caught up'
   */
  drain?: DrainStatusView | null;
  /**
   * True when the unified SyncGate holds sync for ANY reason (operator pause, wifi-only on cellular, import/bulk backpressure, drain backlog). Operators and elohim agents use this to understand node load state; syncReasons names what holds it.
   */
  syncPaused: boolean;
  /**
   * Operator/device sync mode from the unified SyncGate. Sticky across restart (SQLite-persisted operational state, Category C).
   */
  syncMode: 'sync' | 'paused' | 'wifi-only';
  /**
   * Device-declared network class (declared via the API — never sniffed by the storage node). 'unknown' is honest and permissive: it never suppresses under wifi-only.
   */
  networkClass: 'wifi' | 'cellular' | 'unknown';
  /**
   * Reasons currently holding sync (kebab-case). Empty exactly when syncPaused is false.
   */
  syncReasons: (
    | 'operator-paused'
    | 'wifi-only-on-cellular'
    | 'import-in-progress'
    | 'bulk-write-in-progress'
    | 'drain-backlog'
  )[];
  /**
   * D.7 dedup LRU: number of unique CIDs currently in the dedup window.
   */
  dedupUniqueLen: number;
  /**
   * D.7 dedup LRU: cumulative insert calls (new + duplicate). Ratio (dedupTotalSeen - dedupUniqueLen) / dedupTotalSeen approximates duplication rate.
   */
  dedupTotalSeen: number;
  /**
   * T23 custody reconcile: total reconcile passes run since startup. CI asserts a custody reconcile pass ran without log scraping.
   */
  reconcilePassesTotal: number;
  /**
   * T23 custody reconcile: total fetch kicks fired across all passes. Non-zero confirms the reconciler emitted fetch requests for gaps.
   */
  kicksFiredTotal: number;
  /**
   * T23 custody reconcile: total placement gaps emitted across all passes.
   */
  placementGapsEmittedTotal: number;
  /**
   * Acquisition pull-queue rollup: does this peer hold what it has promised to keep. null until a local active-pin × presence reconcile completes — treat as 'keep waiting', NEVER as caught up. Once non-null, total=0 is an observed empty desired set (spec §4.3).
   */
  pull?: {
    total: number;
    fetched: number;
    pending: number;
    failed: number;
    caughtUp: boolean;
    /**
     * Additive/optional — OMITTED from the wire (never null) by a node older than this field, never present-but-empty. A current elohim-storage node always emits it. Closed derivation of the SAME total/fetched pair caughtUp uses, so the two can never disagree: 'idle' (total==0 — a completed reconcile observed an empty desired set, BY DESIGN, never a dead stream), 'active' (total>0, fetched<total — still fetching; a permanently-failed item sits in `failed` without moving `fetched`, so it reads as active, never caughtUp), 'caughtUp' (total>0, fetched==total). Lets a CI reader distinguish 'idle by design' from 'dead' without guessing from caughtUp:false alone — a reader that does not find this field MUST fall back to total/fetched (see substrate-verify.sh cmd_projection's legacy inference).
     */
    state?: 'idle' | 'active' | 'caughtUp';
    /**
     * Additive/optional — OMITTED by a node older than this field, whose counts above then include these. Active wants authored from a local read-miss: fetched, bounded and retired exactly as promised pins are, but not part of what this peer has promised to keep, so they never move caughtUp. An item that arrived stays here as fetched until somebody pins it on purpose.
     */
    requested?: {
      total: number;
      fetched: number;
      pending: number;
      failed: number;
    };
  } | null;
  /**
   * P1 projection-reconcile stream status. null when the reconcile task is not running (missing lamad HcClient / pool / disabled).
   */
  projectionReconcile?: {
    pending: number;
    completed: number;
    failed: number;
    /**
     * This SWEEP ended: every discovered gap was healed OR exhausted its retry budget. NOT a convergence signal — use `converged`.
     */
    caughtUp: boolean;
    peersAsked: number;
    divergentAnchor: number;
    healedTotal: number;
    sweeps: number;
    /**
     * Gaps abandoned at max_retries this sweep — healed nothing, retried no more.
     */
    exhausted: number;
    /**
     * This peer holds what its peers advertised: pending==0 AND exhausted==0 AND divergentAnchor==0. Strictly stronger than caughtUp; an SLO may be offered over this field, not that one.
     */
    converged: boolean;
  } | null;
  /**
   * Provide-loop + re-anchor-backfill observability. null when the holder is not wired (e.g. a P2PNode built without the builder).
   */
  provideLoop?: {
    /**
     * Where self_cid came from at boot. 'unset' means the provide-loop cannot spawn (the dark-card root cause).
     */
    selfCidSource: 'env' | 'derived-libp2p-peer-id' | 'unset';
    /**
     * True once the Slice-2b provide-loop authoring tick has spawned. False = dormant = card cannot light its content:<reach> counts.
     */
    active: boolean;
    /**
     * Content rows still lacking dht_anchor_hash after the last re-anchor sweep.
     */
    reanchorPending: number;
    /**
     * Content rows re-authored (anchor stamped) this process lifetime.
     */
    reanchorCompleted: number;
    /**
     * Re-author failures (non-fatal, retried on a future boot's sweep).
     */
    reanchorFailed: number;
    /**
     * True when the re-anchor backfill ran and nothing is left unhealed on either arm: no NULL-anchor row to author outside reanchorAwaitingChannel, and no dead-anchor row outside deadSettledByDeclaration. False before the first run or while unhealed candidates remain.
     */
    reanchorCaughtUp: boolean;
    /**
     * Additive/optional. The DEAD-anchor arm of reanchorPending on its own: rows anchored under an action no living chain can present, remaining after the last sweep. reanchorPending remains the SUM of both arms — this splits it so 'nothing to author, something to re-adopt' is directly readable. Omitted by nodes predating the stuck-vs-draining split.
     */
    reanchorDeadRemaining?: number;
    /**
     * Additive/optional. Consecutive sweeps the unhealed dead residue (reanchorDeadRemaining minus deadSettledByDeclaration) has sat at the same non-zero value. 0 while the residue is empty or moving. Ephemeral (Category C), in-memory only — resets to 0 on restart and is re-earned over the next few sweeps.
     */
    stuckSweeps?: number;
    /**
     * Additive/optional. True when the UNHEALED dead residue (reanchorDeadRemaining minus deadSettledByDeclaration) is WEDGED rather than draining (non-zero and unchanged for at least 3 consecutive sweeps). Read as 'wedged', NOT 'still healing'. It does not name the cause; the per-arm counts do: non-zero reanchorSkippedReach / reanchorSkippedContentType mean a seed-data correction is needed, while reanchorHeld / reanchorHeldBackoff covering the dead candidates (with reanchorHeldUnanswered beside them) mean the adopt-before-author pre-flight is holding the rows on probes nobody answered. Rows settled by a declaration never count toward it.
     */
    deadRemainingStuck?: boolean;
    /**
     * Additive/optional. Rows the LAST sweep skipped because their stored reach is outside the DNA vocabulary (never re-authorable). Non-zero beside deadRemainingStuck names the wedge.
     */
    reanchorSkippedReach?: number;
    /**
     * Additive/optional. Rows the LAST sweep skipped because their stored content_type is outside the vocabulary Content::validate() accepts. Same class as reanchorSkippedReach, same fix (correct the seed data).
     */
    reanchorSkippedContentType?: number;
    /**
     * Additive/optional. Rows the LAST sweep's adopt-before-author pre-flight ADOPTED a canonical head for (no root minted).
     */
    reanchorAdopted?: number;
    /**
     * Additive/optional. Rows the LAST sweep's pre-flight HELD or contested — neither adopted nor authored.
     */
    reanchorHeld?: number;
    /**
     * Additive/optional. Rows the LAST sweep skipped on a standing held verdict inside the held-backoff window (no conductor probe paid). Still unhealed unless settled.
     */
    reanchorHeldBackoff?: number;
    /**
     * Additive/optional. Rows the LAST sweep's pre-flight released to the author path because the records behind their declaration answered ABSENT on this network — a declaration pointing at a network that no longer exists. Each is then re-authored like an undeclared row.
     */
    reanchorHeldUnbacked?: number;
    /**
     * Additive/optional. Of reanchorHeld + reanchorHeldBackoff: holds that rest on an unanswered probe or a DB-pool error. Never counted as settled.
     */
    reanchorHeldUnanswered?: number;
    /**
     * Additive/optional. Dead-anchor rows (of reanchorDeadRemaining) whose last pre-flight held them on an ANSWER — settled by a declaration whose records are on this network. Their anchor stays dead (never laundered to live) and they stay in reanchorDeadRemaining and reanchorPending; reanchorCaughtUp and deadRemainingStuck read only the residue beside them.
     */
    deadSettledByDeclaration?: number;
    /**
     * Additive/optional. Never-authored rows (of reanchorPending's NULL arm) the LAST sweep held because their slug is bound to a release channel (metadata.releaseChannel), which owns their serving pointer. Not re-anchor work: each authors when its channel adopts. They stay in reanchorPending; reanchorCaughtUp reads only the rows beside them.
     */
    reanchorAwaitingChannel?: number;
    /**
     * Locally marked dead attestations awaiting their issuer's signed root. They remain pending and are excluded from the stuck detector.
     */
    reanchorDeadHeldForIssuer?: number;
    /**
     * Additive/optional. Dead-anchor rows (of reanchorDeadRemaining) this peer did not author, recounted after the LAST sweep. The receiver guard never selects them (minting their root is their author's act), so they wait for the author's root to be adopted. They stay dead and stay in reanchorDeadRemaining / reanchorPending (reanchorCaughtUp stays false); stuckSweeps and deadRemainingStuck read only the residue beside them. Omitted by nodes predating it.
     */
    reanchorDeadHeldNotAuthor?: number;
    /**
     * Additive/optional. Consecutive re-anchor sweeps that ended WITHOUT publishing a result since the last published one: the sweep's wall-clock budget elapsed and it was dropped, or it errored before its recount. Non-zero means every other reanchor* count here, stuckSweeps and deadRemainingStuck included, is that many sweeps OLD — the loop is running and the conductor is not answering inside the budget. 0 on a published sweep. Omitted by nodes predating it.
     */
    reanchorSweepsAbandoned?: number;
  } | null;
  /**
   * The co-resident iroh node's NodeId (64-char hex), when this node runs the iroh transport stack alongside libp2p. Additive/optional — OMITTED from the wire on a libp2p-only node (dual-stack boot is mode-exclusive today). Set at the main.rs dual block from iroh_n.node_id().
   */
  irohNodeId?: string;
}
/**
 * Identity-driven content replication progress
 */
export interface ReplicationStatusView {
  /**
   * Content IDs discovered but not yet fetched
   */
  pending: number;
  /**
   * Content IDs successfully replicated
   */
  completed: number;
  /**
   * Content IDs that failed fetch (will retry)
   */
  failed: number;
  /**
   * True when all discovered content has been fetched or failed with max retries
   */
  caughtUp: boolean;
}
/**
 * Drain queue state for DHT publication. Source of truth: SQLite aggregate query over p2p_published_at column (Operational, Category C).
 */
export interface DrainStatusView {
  /**
   * Total rows in the local content projection (scoped to lamad app)
   */
  total: number;
  /**
   * Rows successfully published to libp2p Kad DHT
   */
  published: number;
  /**
   * Rows not yet drained. 0 and stable = caught up
   */
  pending: number;
}
