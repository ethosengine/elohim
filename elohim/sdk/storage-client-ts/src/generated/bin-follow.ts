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
 * This attempt's own terminal outcome, so a caller tells a refusal that still exits zero from nothing to do without reading the private follow record. Optional: an output without it, from an older epr or a follow the device does not declare, still validates. No identifier or time, so the same inputs print the same bytes.
 */
export interface BinFollowAttempt {
  outcome: 'landed' | 'unchanged' | 'observed' | 'refused';
  /**
   * For a refusal, the refusal code its REFUSED line would carry.
   */
  kind?: string;
}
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
