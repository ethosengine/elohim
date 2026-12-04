/* eslint-disable @typescript-eslint/consistent-indexed-object-style */
/* Generated from protocol schema: views/bin-follow.schema.json -- DO NOT EDIT */

/**
 * Device-local CLI output; reconstructed from private custody and runtime observations. No network authority.
 */
export type BinFollow =
  | {
      followed: false;
      why: string;
      attempt?: BinFollowAttempt;
    }
  | (BinRelease & {
      followed: true;
      attempt?: BinFollowAttempt;
      [k: string]: unknown;
    })
  | {
      followed: boolean;
      observed: string;
      mode: 'observe' | 'canary' | 'apply';
      attempt?: BinFollowAttempt;
    };
/**
 * This attempt's own terminal outcome, so a caller tells a refusal that still exits zero from nothing to do without reading the private follow record. Optional: an output without it, from an older epr or a follow the device does not declare, still validates. Discriminated by outcome: a landing and an unchanged head name the head they leave, an unchanged head says why it already is the checkout's, and a refusal names its kind. No identifier or time, so the same inputs print the same bytes.
 */
export type BinFollowAttempt =
  | {
      outcome: 'landed';
      /**
       * The device head this attempt ended on.
       */
      head: string;
    }
  | {
      outcome: 'unchanged';
      /**
       * Why the device head already is what the checkout declares.
       */
      kind: 'head-is-checkout' | 'no-source-change' | 'already-current';
      /**
       * The device head this attempt ended on.
       */
      head: string;
    }
  | {
      outcome: 'observed';
      /**
       * The device head this attempt ended on.
       */
      head?: string;
    }
  | {
      outcome: 'refused';
      /**
       * The refusal code its REFUSED line would carry.
       */
      kind: string;
      /**
       * The device head this attempt ended on.
       */
      head?: string;
    };

/**
 * Device-local CLI output; reconstructed from private custody and runtime observations. No network authority.
 */
export interface BinRelease {
  cid: string;
  rcid: string;
  tool: string;
  bins: {
    [k: string]: string;
  };
  version: string | null;
  sourceCommit: string;
  treeClean: boolean;
  gateRun: string | null;
  ingestedAt: string;
  sources: {
    sourceCommit: string;
    treeClean: boolean;
    gateRun: string | null;
    ingestedAt: string;
  }[];
  ring: string;
  attestations: {
    [k: string]: unknown;
  };
  /**
   * Adoption route, cache for a verified cached ancestor.
   */
  source?: string;
  [k: string]: unknown;
}
