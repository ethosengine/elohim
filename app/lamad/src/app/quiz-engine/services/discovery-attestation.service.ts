/**
 * Discovery Attestation Service - Links discovery assessments to ImagoDei.
 *
 * This service:
 * - Creates attestations from completed discovery assessments
 * - Stores discovery results as attestations
 * - Provides formatted display for profile/ImagoDei
 * - Syncs with Holochain when connected
 *
 * Discovery assessments differ from mastery quizzes:
 * - They reveal something about the user (Enneagram type, learning style, etc.)
 * - Results become part of the user's identity profile
 * - They are visible path steps, not hidden attestation signals
 */

import { Injectable, computed, inject, signal } from '@angular/core';

// @coverage: 100.0% (2026-02-24)

import { type LocalityLevel, localityEncompasses } from '@elohim/storage-client';
import { type Attestation } from '@elohim/identity';
import { type ResearchConsentScope } from '@app/lamad/models/knowledge-map.model';

import { LAMAD_AGENT, signedInPersonId } from '../../interfaces/agent.interface';
import { getDisplayConfigByFramework, getInstrument } from '../instruments/instrument-registry';
import { type AggregationContext } from '../models/community-insights.model';
import {
  type DiscoveryAssessment,
  type DiscoveryResult,
  type DiscoveryAttestation,
  type DiscoveryFramework,
  type DiscoveryCategory,
  type DiscoveryProfile,
  type DiscoveryResultSummary,
  formatDiscoveryResult,
  formatDiscoveryShort,
  getFrameworkDisplayName,
  getResultIcon,
} from '../models/discovery-assessment.model';

// =============================================================================
// Storage Keys
// =============================================================================

const STORAGE_KEYS = {
  DISCOVERY_RESULTS: 'elohim:discovery-results',
  DISCOVERY_ATTESTATIONS: 'elohim:discovery-attestations',
} as const;

/** Whose results they are when nobody is signed in. */
const VISITOR = 'anonymous';

// =============================================================================
// Consent Mapping
// =============================================================================

/** Maps the 4-value visibility enum to protocol LocalityLevel. */
export const VISIBILITY_TO_REACH: Record<DiscoveryAttestation['visibility'], LocalityLevel> = {
  private: 'private',
  trusted: 'invited',
  community: 'bioregional',
  public: 'commons',
};

/** Ordered consent levels for comparison. */
const CONSENT_ORDER: Record<ResearchConsentScope, number> = {
  none: 0,
  'aggregate-only': 1,
  anonymized: 2,
  identifiable: 3,
};

/**
 * Check if a consent scope meets or exceeds a required level.
 * Ordering: none < aggregate-only < anonymized < identifiable
 */
export function consentEncompasses(
  scope: ResearchConsentScope,
  required: ResearchConsentScope
): boolean {
  return CONSENT_ORDER[scope] >= CONSENT_ORDER[required];
}

// =============================================================================
// Service
// =============================================================================

@Injectable({ providedIn: 'root' })
export class DiscoveryAttestationService {
  // ---------------------------------------------------------------------------
  // State
  // ---------------------------------------------------------------------------

  private readonly agent = inject(LAMAD_AGENT);

  /** Every result this browser keeps, whoever's it is. */
  private readonly keptResults = signal<DiscoveryResult[]>([]);
  private readonly keptAttestations = signal<DiscoveryAttestation[]>([]);

  /**
   * Whose results to show and to record: the person signed in, or the visitor.
   * A visitor's results stay a visitor's. Several people can share a browser, so
   * they are never handed to whoever signs in next.
   */
  private readonly owner = computed(() => signedInPersonId(this.agent) ?? VISITOR);

  // ---------------------------------------------------------------------------
  // Public Signals
  // ---------------------------------------------------------------------------

  /** The current person's discovery results */
  readonly results = computed(() => this.keptResults().filter(result => this.isOwn(result)));

  /** The current person's discovery attestations */
  readonly attestations = computed(() =>
    this.keptAttestations().filter(attestation => this.isOwn(attestation))
  );

  /** Discovery results grouped by category */
  readonly resultsByCategory = computed(() => {
    const results = this.results();
    const grouped: Record<DiscoveryCategory, DiscoveryResult[]> = {
      personality: [],
      strengths: [],
      values: [],
      learning: [],
      emotional: [],
      relational: [],
      vocational: [],
      spiritual: [],
    };

    for (const result of results) {
      const bucket = grouped[result.category] ?? (grouped[result.category] = []);
      bucket.push(result);
    }

    return grouped;
  });

  /** Discovery results grouped by framework */
  readonly resultsByFramework = computed(() => {
    const results = this.results();
    const grouped = new Map<DiscoveryFramework, DiscoveryResult[]>();

    for (const result of results) {
      const existing = grouped.get(result.framework) ?? [];
      existing.push(result);
      grouped.set(result.framework, existing);
    }

    return grouped;
  });

  /** Featured discovery results for profile display */
  readonly featuredResults = computed(() => {
    const attestations = this.attestations();
    return attestations
      .filter(a => a.featured)
      .sort((a, b) => a.displayOrder - b.displayOrder)
      .map(a => a.result);
  });

  /** Results eligible for community aggregation (bioregional reach + aggregate-only consent) */
  readonly aggregatableResults = computed(() =>
    this.getResultsForContext({ requiredReach: 'bioregional', minimumConsent: 'aggregate-only' })
  );

  /** Aggregated discovery profile for path adaptation and recommendations. */
  readonly discoveryProfile = computed(() => {
    const results = this.results();
    if (results.length === 0) return null;

    const byCategory = this.resultsByCategory();
    const featured = this.featuredResults();

    // Extract top traits from featured results for path recommendation context
    const topTraits = featured.slice(0, 3).map(r => ({
      framework: r.framework,
      label: r.shortDisplay,
    }));

    return { byCategory, featured, totalAssessments: results.length, topTraits };
  });

  // ---------------------------------------------------------------------------
  // Lifecycle
  // ---------------------------------------------------------------------------

  constructor() {
    this.loadFromStorage();
  }

  // ---------------------------------------------------------------------------
  // Public Methods
  // ---------------------------------------------------------------------------

  /**
   * Record a discovery assessment completion and create an attestation.
   */
  recordDiscoveryResult(
    assessment: DiscoveryAssessment,
    subscaleScores: Record<string, number>,
    primaryType: DiscoveryResultSummary,
    secondaryTypes?: DiscoveryResultSummary[]
  ): DiscoveryResult {
    const now = new Date().toISOString();
    const id = `discovery-${assessment.id}-${Date.now()}`;

    // Create the discovery result
    const result: DiscoveryResult = {
      id,
      assessmentId: assessment.id,
      assessmentTitle: assessment.title,
      contentNodeId: assessment.contentNodeId,
      framework: assessment.framework,
      category: assessment.category,
      humanId: this.owner(),
      completedAt: now,
      primaryType,
      secondaryTypes,
      subscaleScores,
      displayString: '', // Will be set below
      shortDisplay: '', // Will be set below
    };

    // Generate display strings
    result.displayString = formatDiscoveryResult(result);
    result.shortDisplay = formatDiscoveryShort(result);

    // Create attestation wrapper
    const attestation: DiscoveryAttestation = {
      id: `attest-${id}`,
      humanId: result.humanId,
      type: 'discovery',
      result,
      earnedAt: now,
      visibility: 'community', // Default visibility
      reach: VISIBILITY_TO_REACH['community'], // Derived from default visibility
      featured: this.shouldAutoFeature(assessment.framework),
      displayOrder: this.getNextDisplayOrder(),
    };

    // Update state
    this.keptResults.update(results => {
      // Replace this person's existing result for the same assessment, or add new
      const filtered = results.filter(r => !this.isOwn(r) || r.assessmentId !== assessment.id);
      return [...filtered, result];
    });

    this.keptAttestations.update(attestations => {
      const filtered = attestations.filter(
        a => !this.isOwn(a) || a.result.assessmentId !== assessment.id
      );
      return [...filtered, attestation];
    });

    // Persist
    this.saveToStorage();

    return result;
  }

  /**
   * Record a discovery result from raw completion data.
   *
   * Bridge method for completion flows (SophiaRenderer, DiscoveryQuiz) that
   * don't have a full DiscoveryAssessment object. Looks up the instrument
   * registry to derive framework and category, then delegates to
   * recordDiscoveryResult().
   */
  recordFromCompletion(params: {
    contentNodeId: string;
    assessmentTitle: string;
    instrumentId: string;
    subscaleScores: Record<string, number>;
    primaryType: DiscoveryResultSummary;
    secondaryTypes?: DiscoveryResultSummary[];
  }): DiscoveryResult {
    const instrument = getInstrument(params.instrumentId);
    const framework: DiscoveryFramework =
      instrument?.displayConfig?.framework ?? instrument?.config.id ?? 'custom';
    const category: DiscoveryCategory = instrument?.config.category ?? 'personality';

    const assessment: DiscoveryAssessment = {
      id: params.instrumentId,
      title: params.assessmentTitle,
      description: '',
      category,
      framework,
      contentNodeId: params.contentNodeId,
      estimatedMinutes: 0,
      questions: [],
      scoring: { subscales: Object.keys(params.subscaleScores), method: 'highest-subscale' },
      resultTypes: [],
      allowRetake: true,
    };

    return this.recordDiscoveryResult(
      assessment,
      params.subscaleScores,
      params.primaryType,
      params.secondaryTypes
    );
  }

  /**
   * Get the current discovery profile for path recommendations.
   * Returns null if no discovery assessments have been completed.
   */
  getDiscoveryProfile(): DiscoveryProfile | null {
    return this.discoveryProfile();
  }

  /**
   * Get discovery result for a specific assessment.
   */
  getResultForAssessment(assessmentId: string): DiscoveryResult | undefined {
    return this.results().find(r => r.assessmentId === assessmentId);
  }

  /**
   * Get discovery result for a specific framework.
   */
  getResultForFramework(framework: DiscoveryFramework): DiscoveryResult | undefined {
    return this.results().find(r => r.framework === framework);
  }

  /**
   * Check if user has completed a specific assessment.
   */
  hasCompletedAssessment(assessmentId: string): boolean {
    return this.results().some(r => r.assessmentId === assessmentId);
  }

  /**
   * Get results filtered by an aggregation context (reach + consent).
   *
   * For each attestation, checks:
   * 1. Attestation reach encompasses the required reach
   * 2. Result's research consent (or user default 'aggregate-only') meets minimum
   * 3. Result category is not in excluded domains
   */
  getResultsForContext(context: AggregationContext): DiscoveryResult[] {
    const attestations = this.attestations();
    const filtered: DiscoveryResult[] = [];

    for (const attestation of attestations) {
      // Check reach scope
      if (!localityEncompasses(attestation.reach, context.requiredReach)) continue;

      // Check research consent (per-result override or default 'aggregate-only')
      const effectiveConsent = attestation.result.researchConsent ?? 'aggregate-only';
      if (!consentEncompasses(effectiveConsent, context.minimumConsent)) continue;

      // Check excluded domains
      if (context.excludedDomains?.includes(attestation.result.category)) continue;

      filtered.push(attestation.result);
    }

    return filtered;
  }

  /**
   * Update visibility for a discovery result.
   */
  updateVisibility(
    resultId: string,
    visibility: 'private' | 'trusted' | 'community' | 'public'
  ): void {
    // Update attestation (visibility + derived reach)
    this.keptAttestations.update(attestations =>
      attestations.map(a =>
        a.result.id === resultId ? { ...a, visibility, reach: VISIBILITY_TO_REACH[visibility] } : a
      )
    );

    this.saveToStorage();
  }

  /**
   * Toggle featured status for a discovery result.
   */
  toggleFeatured(resultId: string): void {
    this.keptAttestations.update(attestations =>
      attestations.map(a => (a.result.id === resultId ? { ...a, featured: !a.featured } : a))
    );

    this.saveToStorage();
  }

  /**
   * Update display order for featured results.
   */
  updateDisplayOrder(resultId: string, newOrder: number): void {
    this.keptAttestations.update(attestations =>
      attestations.map(a => (a.result.id === resultId ? { ...a, displayOrder: newOrder } : a))
    );

    this.saveToStorage();
  }

  /**
   * Add a reflection to a discovery result.
   */
  addReflection(resultId: string, reflection: string): void {
    this.keptResults.update(results =>
      results.map(r => (r.id === resultId ? { ...r, reflection } : r))
    );

    this.keptAttestations.update(attestations =>
      attestations.map(a =>
        a.result.id === resultId ? { ...a, result: { ...a.result, reflection } } : a
      )
    );

    this.saveToStorage();
  }

  /**
   * Convert discovery attestation to standard attestation format.
   * This is used when integrating with the main attestation system.
   */
  toStandardAttestation(discoveryAttestation: DiscoveryAttestation): Attestation {
    const result = discoveryAttestation.result;

    return {
      id: discoveryAttestation.id,
      name: `${getFrameworkDisplayName(result.framework)}: ${result.displayString}`,
      description: `Completed ${result.assessmentTitle} on ${new Date(result.completedAt).toLocaleDateString()}`,
      type: 'discovery',
      earnedAt: discoveryAttestation.earnedAt,
      revocable: false,
      metadata: {
        framework: result.framework,
        category: result.category,
        displayString: result.displayString,
        shortDisplay: result.shortDisplay,
        subscaleScores: result.subscaleScores,
        primaryType: result.primaryType,
        secondaryTypes: result.secondaryTypes,
        reflection: result.reflection,
        icon: getResultIcon(result),
      },
    };
  }

  /**
   * Get all discovery attestations as standard attestations.
   */
  getAsStandardAttestations(): Attestation[] {
    return this.attestations().map(a => this.toStandardAttestation(a));
  }

  /**
   * Clear all discovery data this browser keeps, whoever's it is (for testing/reset).
   */
  clearAll(): void {
    this.keptResults.set([]);
    this.keptAttestations.set([]);
    localStorage.removeItem(STORAGE_KEYS.DISCOVERY_RESULTS);
    localStorage.removeItem(STORAGE_KEYS.DISCOVERY_ATTESTATIONS);
  }

  // ---------------------------------------------------------------------------
  // Display Helpers
  // ---------------------------------------------------------------------------

  /**
   * Get formatted display card for a discovery result.
   */
  getDisplayCard(result: DiscoveryResult): {
    icon: string;
    framework: string;
    title: string;
    shortCode: string;
    category: string;
    completedAt: string;
  } {
    return {
      icon: getResultIcon(result),
      framework: getFrameworkDisplayName(result.framework),
      title: result.displayString,
      shortCode: result.shortDisplay,
      category: result.category,
      completedAt: new Date(result.completedAt).toLocaleDateString(),
    };
  }

  /**
   * Get badge-style display for profile chips.
   */
  getBadgeDisplay(result: DiscoveryResult): {
    label: string;
    icon: string;
    color: string;
  } {
    const colors: Record<DiscoveryCategory, string> = {
      personality: 'var(--el-rest)',
      strengths: 'var(--el-success)',
      values: 'var(--el-caution)',
      learning: 'var(--el-info)',
      emotional: 'var(--el-error)',
      relational: 'var(--el-caution)', // Orange
      vocational: 'var(--el-info)', // Indigo
      spiritual: 'var(--el-action)', // Teal
    };

    return {
      label: result.shortDisplay,
      icon: getResultIcon(result),
      color: result.primaryType.color ?? colors[result.category],
    };
  }

  // ---------------------------------------------------------------------------
  // Private Helpers
  // ---------------------------------------------------------------------------

  private isOwn(record: { humanId: string }): boolean {
    return record.humanId === this.owner();
  }

  private shouldAutoFeature(framework: DiscoveryFramework): boolean {
    // Try registry first (data-driven instruments carry autoFeature flag)
    const displayConfig = getDisplayConfigByFramework(framework);
    if (displayConfig !== undefined) return displayConfig.autoFeature;

    // Fall back to hardcoded list for known frameworks without registered instruments
    const autoFeatured: DiscoveryFramework[] = [
      'enneagram',
      'mbti',
      'clifton-strengths',
      'big-five',
    ];
    return autoFeatured.includes(framework);
  }

  private getNextDisplayOrder(): number {
    const current = this.attestations();
    if (current.length === 0) return 0;
    return Math.max(...current.map(a => a.displayOrder)) + 1;
  }

  private loadFromStorage(): void {
    try {
      const resultsJson = localStorage.getItem(STORAGE_KEYS.DISCOVERY_RESULTS);
      const attestationsJson = localStorage.getItem(STORAGE_KEYS.DISCOVERY_ATTESTATIONS);

      if (resultsJson) {
        this.keptResults.set(JSON.parse(resultsJson) as DiscoveryResult[]);
      }

      if (attestationsJson) {
        // Migrate old attestations without `reach` field
        const parsed = JSON.parse(attestationsJson) as DiscoveryAttestation[];
        const migrated = parsed.map(a =>
          a.reach ? a : { ...a, reach: VISIBILITY_TO_REACH[a.visibility] }
        );
        this.keptAttestations.set(migrated);
      }
    } catch {
      // localStorage read failed - fall back to empty state
    }
  }

  private saveToStorage(): void {
    try {
      localStorage.setItem(STORAGE_KEYS.DISCOVERY_RESULTS, JSON.stringify(this.keptResults()));
      localStorage.setItem(
        STORAGE_KEYS.DISCOVERY_ATTESTATIONS,
        JSON.stringify(this.keptAttestations())
      );
    } catch {
      // localStorage write failed - cache write is non-critical
    }
  }
}
