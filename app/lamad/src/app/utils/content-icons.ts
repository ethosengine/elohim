/**
 * Content Icon Utilities
 *
 * The one map from what a piece of content is to the icon that stands for it. Every view that
 * shows a content type reads it from here, and draws it with <elohim-icon>.
 */

import type { ContentType, ContentFormat } from '../models/content-node.model';

import type { IconName } from 'elohim-core/icons';

// @coverage: 69.4% (2026-02-24)

/**
 * Icon mappings for content types.
 * These represent the semantic category of content.
 */
export const CONTENT_TYPE_ICONS: Record<ContentType, IconName> = {
  // Wire types — core (DNA-notarized)
  epic: 'auto_stories',
  concept: 'lightbulb',
  lesson: 'learning',
  scenario: 'checklist',
  assessment: 'quiz',
  reflection: 'self_improvement',
  discussion: 'conversation',
  exercise: 'exercise',
  article: 'article',
  // Wire types — storageOnly (cross-domain references)
  human: 'person',
  role: 'badge',
  collective: 'community',
  // Wire types — extensible (community vocabulary)
  example: 'keep',
  reference: 'bookmark',
  feature: 'checklist',
  practice: 'exercise',
  contributor: 'person',
  video: 'movie',
  audio: 'headphones',
  book: 'learning',
  'book-chapter': 'learning',
  documentary: 'movie',
  'bible-verse': 'contract',
  activity: 'exercise',
  narrative: 'auto_stories',
  'course-module': 'folder',
  module: 'folder',
  quiz: 'quiz',
  podcast: 'headphones',
  simulation: 'science',
  'node-context': 'desktop_windows',
  'stewardship-context': 'stewardship',
  'work-story': 'assignment',
  'work-project': 'folder',
  'issue-report': 'bug_report',
  application: 'desktop_windows',
  'experience-story': 'auto_stories',
  'experience-moment': 'photo_camera',
  // Gate process declaration family (constitutional governance)
  'gate-process-declaration': 'governance',
  'universal-band-declaration': 'governance',
  'gate-rules-declaration': 'contract',
  'aggregation-spec': 'calculate',
  'escalation-target-spec': 'report',
  // App-layer extensions
  community: 'community',
  'discovery-assessment': 'psychology',
  instrument: 'science',
  tool: 'handyman',
  path: 'path',
  placeholder: 'construction',
  // Element registry types (added with schema-enums update)
  'element-registry': 'extension',
};

/**
 * Icon mappings for content formats.
 * These represent how content is rendered/consumed.
 */
export const CONTENT_FORMAT_ICONS: Record<ContentFormat, IconName> = {
  // Wire formats (from healing.rs)
  markdown: 'description',
  html: 'description',
  plaintext: 'article',
  text: 'description',
  plain: 'description',
  video: 'movie',
  audio: 'headphones',
  interactive: 'science',
  external: 'open_in_new',
  gherkin: 'checklist',
  perseus: 'quiz',
  'perseus-json': 'quiz',
  'perseus-quiz-json': 'quiz',
  'video-embed': 'movie',
  'audio-file': 'headphones',
  'html5-app': 'science',
  'human-json': 'person',
  'organization-json': 'community',
  json: 'code',
  sophia: 'quiz',
  'sophia-quiz-json': 'quiz',
  // App-layer extensions
  'video-file': 'movie',
  'instrument-json': 'science',
  'external-link': 'open_in_new',
  epub: 'learning',
  'epr-composite': 'map',
  'spa-bundle': 'desktop_windows',
  // Element registry format (added with schema-enums update)
  'element-registry-manifest': 'extension',
};

/**
 * Icon mappings for step types.
 * Used when content type is not available (metadata-only views).
 */
const STEP_TYPE_ICONS: Record<string, IconName> = {
  content: 'description',
  read: 'auto_stories',
  assessment: 'quiz',
  quiz: 'quiz',
  checkpoint: 'sports_score',
  path: 'path',
  external: 'open_in_new',
  video: 'movie',
  simulation: 'science',
};

/**
 * Default icon when type is unknown.
 */
const DEFAULT_ICON: IconName = 'description';

/**
 * Get icon for a content type.
 *
 * @param contentType - The semantic type of content
 * @returns Icon name representing the content type
 */
export function getContentTypeIcon(contentType: ContentType | string | undefined): IconName {
  if (!contentType) return DEFAULT_ICON;
  return CONTENT_TYPE_ICONS[contentType as ContentType] ?? DEFAULT_ICON;
}

/**
 * Get icon for a content format.
 *
 * @param contentFormat - How the content is rendered
 * @returns Icon name representing the format
 */
export function getContentFormatIcon(contentFormat: ContentFormat | string | undefined): IconName {
  if (!contentFormat) return DEFAULT_ICON;
  return CONTENT_FORMAT_ICONS[contentFormat as ContentFormat] ?? DEFAULT_ICON;
}

/**
 * Get icon for a step type.
 *
 * @param stepType - The type of step in a learning path
 * @returns Icon name representing the step type
 */
export function getStepTypeIcon(stepType: string | undefined): IconName {
  if (!stepType) return DEFAULT_ICON;
  return STEP_TYPE_ICONS[stepType] ?? DEFAULT_ICON;
}

/**
 * Get the best icon for content, preferring type over format.
 *
 * Priority:
 * 1. Content type (semantic category) - most meaningful
 * 2. Content format (rendering format) - fallback
 * 3. Default icon
 *
 * @param contentType - The semantic type of content
 * @param contentFormat - How the content is rendered
 * @returns Icon name representing the content
 */
export function getContentIcon(
  contentType?: ContentType | string,
  contentFormat?: ContentFormat | string
): IconName {
  // Content type takes priority as it's more semantically meaningful
  if (contentType && contentType !== 'concept') {
    const typeIcon = CONTENT_TYPE_ICONS[contentType as ContentType];
    if (typeIcon) return typeIcon;
  }

  // Fall back to format-based icon
  if (contentFormat) {
    const formatIcon = CONTENT_FORMAT_ICONS[contentFormat as ContentFormat];
    if (formatIcon) return formatIcon;
  }

  // If we have a generic 'concept' type, use default
  if (contentType === 'concept') {
    return CONTENT_TYPE_ICONS['concept'];
  }

  return DEFAULT_ICON;
}

/**
 * Infer content type from content ID patterns (fallback when type is not available).
 *
 * This is less reliable than using actual content type, but useful for
 * metadata-only views where content isn't loaded.
 *
 * @param contentId - The content node ID
 * @returns Inferred content type or 'concept' as default
 */
export function inferContentTypeFromId(contentId: string): ContentType {
  const id = contentId.toLowerCase();

  // The forms a recomposed course names in its atom ids (lesson, story, gathering,
  // practice lanes, the one assignment, check, reflection, lab, scripture).
  if (/-(counter-)?story$/.test(id)) return 'narrative';
  if (id.endsWith('-discussion')) return 'discussion';
  if (/-(lane-[a-z-]+|application|homework|practice)$/.test(id)) return 'practice';
  if (/-reflection(-\d+)?$/.test(id)) return 'reflection';
  if (id.startsWith('fct-bible-') || id.includes('bible-verse')) return 'bible-verse';
  if (id.includes('-lab-') || id === 'evolution-of-trust') return 'simulation';
  if (
    /^fct-module-\d{2}-[a-z0-9]+(-[a-z0-9]+)*$/.test(id) &&
    !/-(quiz|dashboard|covenant|liturgy|holds|gap)$/.test(id)
  ) {
    return 'lesson';
  }

  if (id.includes('quiz') || id.includes('assessment')) return 'assessment';
  if (id.includes('discovery-assessment')) return 'discovery-assessment';
  if (id.includes('video')) return 'reference';
  if (id.includes('simulation') || id.includes('app-')) return 'reference';
  if (id.includes('scenario')) return 'scenario';
  if (id.includes('feature')) return 'scenario';
  if (id.includes('epic')) return 'epic';
  if (id.includes('book-chapter') || id.includes('chapter')) return 'reference';
  if (id.includes('tool')) return 'tool';
  if (id.includes('organization') || id.includes('org-')) return 'collective';
  if (id.includes('path-')) return 'path';

  return 'concept';
}

/**
 * Get icon for content by ID (using inference as fallback).
 *
 * Use this when you only have the content ID and no type information.
 *
 * @param contentId - The content node ID
 * @param contentType - Optional actual content type (preferred if available)
 * @param contentFormat - Optional content format (used as fallback)
 * @returns Icon name representing the content
 */
export function getIconForContent(
  contentId: string,
  contentType?: ContentType | string,
  contentFormat?: ContentFormat | string
): IconName {
  // If we have actual type info, use it
  if (contentType) {
    return getContentIcon(contentType, contentFormat);
  }

  // Otherwise, infer from ID
  const inferredType = inferContentTypeFromId(contentId);
  return getContentTypeIcon(inferredType);
}
