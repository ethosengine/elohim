/**
 * Shared Trust Badge Configuration
 *
 * This module contains configuration objects that are shared across
 * different pillars (elohim, lamad, etc.) to avoid code duplication.
 *
 * These configurations define the visual representation and metadata
 * for trust badges, reach levels, and warnings.
 */

import { REACH_ICONS } from 'elohim-core/icons';

import type {
  ContentAttestationType,
  ContentReach,
  BadgeDisplay,
  BadgeWarning,
  BadgeColor,
} from '@app/elohim/models/trust-badge.model';

// @coverage: 100.0% (2026-02-24)

// ============================================================================
// Badge Configuration
// ============================================================================

/**
 * Badge display configuration for each attestation type.
 */
export const ATTESTATION_BADGE_CONFIG: Record<
  ContentAttestationType,
  Omit<BadgeDisplay, 'grantedBy' | 'grantedAt' | 'attestationType'>
> = {
  'author-verified': {
    type: 'author',
    icon: 'check',
    label: 'Verified Author',
    description: 'Author identity has been cryptographically verified',
    color: 'gray',
    verified: true,
  },
  'steward-approved': {
    type: 'review',
    icon: 'shield',
    label: 'Steward Approved',
    description: 'Reviewed and approved by a domain steward',
    color: 'green',
    verified: true,
  },
  'community-endorsed': {
    type: 'community',
    icon: 'community',
    label: 'Community Endorsed',
    description: 'Endorsed by community members',
    color: 'green',
    verified: false,
  },
  'peer-reviewed': {
    type: 'review',
    icon: 'contract',
    label: 'Peer Reviewed',
    description: 'Formally reviewed by qualified peers',
    color: 'blue',
    verified: true,
  },
  'governance-ratified': {
    type: 'canonical',
    icon: 'governance',
    label: 'Governance Ratified',
    description: 'Approved through formal governance process',
    color: 'gold',
    verified: true,
  },
  'curriculum-canonical': {
    type: 'canonical',
    icon: 'learning',
    label: 'Official Curriculum',
    description: 'Designated as official learning content',
    color: 'gold',
    verified: true,
  },
  'safety-reviewed': {
    type: 'safety',
    icon: 'lock',
    label: 'Safety Reviewed',
    description: 'Checked for harmful content and constitutional alignment',
    color: 'blue',
    verified: true,
  },
  'accuracy-verified': {
    type: 'review',
    icon: 'task_alt',
    label: 'Accuracy Verified',
    description: 'Factual accuracy has been validated',
    color: 'blue',
    verified: true,
  },
  'accessibility-checked': {
    type: 'accessibility',
    icon: 'accessible',
    label: 'Accessible',
    description: 'Meets accessibility standards',
    color: 'green',
    verified: true,
  },
  'license-cleared': {
    type: 'license',
    icon: 'contract',
    label: 'License Cleared',
    description: 'Intellectual property and licensing verified',
    color: 'gray',
    verified: true,
  },
};

/**
 * Reach level display configuration.
 */
export const REACH_BADGE_CONFIG: Record<
  ContentReach,
  { icon: string; label: string; color: BadgeColor; description: string }
> = {
  private: {
    icon: REACH_ICONS.private,
    label: 'Private',
    color: 'gray',
    description: 'Only visible to the author',
  },
  invited: {
    icon: REACH_ICONS.invited,
    label: 'Invited',
    color: 'gray',
    description: 'Shared with specific people',
  },
  local: {
    icon: REACH_ICONS.local,
    label: 'Local',
    color: 'gray',
    description: 'Visible to household',
  },
  neighborhood: {
    icon: REACH_ICONS.neighborhood,
    label: 'Neighborhood',
    color: 'gray',
    description: 'Visible to immediate area',
  },
  municipal: {
    icon: REACH_ICONS.municipal,
    label: 'Municipal',
    color: 'green',
    description: 'Available to city/town',
  },
  bioregional: {
    icon: REACH_ICONS.bioregional,
    label: 'Bioregional',
    color: 'green',
    description: 'Available to watershed/ecosystem',
  },
  regional: {
    icon: REACH_ICONS.regional,
    label: 'Regional',
    color: 'blue',
    description: 'Available to state/province',
  },
  commons: {
    icon: REACH_ICONS.commons,
    label: 'Commons',
    color: 'gold',
    description: 'Public - available to everyone',
  },
};

/**
 * Warning display configuration.
 */
export const WARNING_CONFIG: Record<BadgeWarning['type'], Omit<BadgeWarning, 'flaggedAt'>> = {
  disputed: {
    type: 'disputed',
    icon: 'warning',
    label: 'Disputed',
    description: 'The accuracy or appropriateness of this content is being disputed',
    color: 'orange',
  },
  outdated: {
    type: 'outdated',
    icon: 'event',
    label: 'Outdated',
    description: 'This content may be out of date',
    color: 'orange',
  },
  'under-review': {
    type: 'under-review',
    icon: 'search',
    label: 'Under Review',
    description: 'This content is currently being reviewed',
    color: 'orange',
  },
  'appeal-pending': {
    type: 'appeal-pending',
    icon: 'hourglass_top',
    label: 'Appeal Pending',
    description: 'A decision about this content is being appealed',
    color: 'orange',
  },
  'partial-revocation': {
    type: 'partial-revocation',
    icon: 'bolt',
    label: 'Partially Revoked',
    description: 'Some attestations for this content have been revoked',
    color: 'red',
  },
};
