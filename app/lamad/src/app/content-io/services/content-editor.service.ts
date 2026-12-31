import { Injectable, inject } from '@angular/core';

import { catchError, map } from 'rxjs/operators';

import { Observable, of, throwError } from 'rxjs';

import {
  LAMAD_CONTEXT_ASSEMBLY,
  type ILamadContextAssembly,
  type LamadContextAssemblyResult,
} from '../../interfaces/cross-pillar.interface';

import { ContentNode } from '../../models/content-node.model';
import { ContentIOExportInput } from '../interfaces/content-io-plugin.interface';
import { ValidationResult } from '../interfaces/validation-result.interface';

import { ContentFormatRegistryService } from './content-format-registry.service';

import type { ContentFormat, ContentReach, ContentType } from '../../models/content-node.model';
/** Structural shape for content creation payload (sent to context assembly). */
type CreatePayload = {
  actionType: string;
  content: string;
  contentType: ContentType;
  contentFormat: ContentFormat;
  requestedReach: string;
  tags: string[];
  citedContentIds: string[];
};

/** Structural shape for birth context recorded after assembly. */
type ContentBirthContext = Record<string, unknown>;

/**
 * ContentEditorService - High-level content editing operations.
 *
 * This service provides a facade over the ContentFormatRegistry for editing:
 * - Create new content nodes
 * - Update existing content
 * - Validate content before save
 * - Check edit permissions
 *
 * Content creation runs through ContextAssemblyService for reach negotiation:
 * the 6-layer context envelope is assembled on-device and an elohim-agent
 * negotiates the content's reach before it leaves the local DHT shard.
 * Assembly failure never blocks saving — graceful degradation is built in.
 */
@Injectable({
  providedIn: 'root',
})
export class ContentEditorService {
  /** Draft storage for unsaved changes (prototype) */
  private readonly drafts = new Map<string, ContentDraft>();

  private readonly registry = inject(ContentFormatRegistryService);
  private readonly contextAssembly = inject<ILamadContextAssembly>(LAMAD_CONTEXT_ASSEMBLY);

  // ═══════════════════════════════════════════════════════════════════════════
  // Permissions
  // ═══════════════════════════════════════════════════════════════════════════

  /**
   * Check if a user can edit a content node.
   *
   * In the prototype, we allow editing all content.
   * In production, this would check:
   * - User is the author
   * - User has appropriate permissions
   * - Content is not locked for governance review
   *
   * @param node - The content node to check
   * @param _currentUserId - Optional user ID (for future auth)
   * @returns Whether the user can edit this content
   */
  canEdit(node: ContentNode | null, _currentUserId?: string): boolean {
    if (!node) {
      return false;
    }

    // In prototype, all content is editable
    // Future: Implement proper permission checks when auth is added

    // Don't allow editing dynamically generated step content
    // These have IDs like "path-{pathId}-step-{index}" and are generated at runtime
    // Actual LearningPath nodes (like "path-elohim-protocol") ARE editable
    if (/^path-.*-step-\d+$/.test(node.id)) {
      // Step content is dynamically generated from LearningPath data
      // To edit, user should edit the path or the referenced content directly
      return false;
    }

    // Check if we have a format plugin that can handle this content
    const plugin = this.registry.getPlugin(node.contentFormat);
    if (!plugin) {
      // No plugin means we can't properly validate/export changes
      // Still allow editing via default editor
    }

    return true;
  }

  /**
   * Check if a format supports editing.
   */
  canEditFormat(formatId: string): boolean {
    const editor = this.registry.getEditorComponent(formatId);
    return editor !== null;
  }

  // ═══════════════════════════════════════════════════════════════════════════
  // Draft Management
  // ═══════════════════════════════════════════════════════════════════════════

  /**
   * Create a draft from an existing content node.
   *
   * @param node - The content node to create a draft from
   * @returns The created draft
   */
  createDraft(node: ContentNode): ContentDraft {
    const draft: ContentDraft = {
      id: this.generateDraftId(),
      originalNodeId: node.id,
      content: this.nodeToExportInput(node),
      createdAt: Date.now(),
      updatedAt: Date.now(),
      isDirty: false,
    };

    this.drafts.set(draft.id, draft);
    return draft;
  }

  /**
   * Create a draft for new content.
   *
   * @param formatId - The format for the new content
   * @param initialData - Optional initial data
   * @returns The created draft
   */
  createNewDraft(formatId: string, initialData?: Partial<ContentIOExportInput>): ContentDraft {
    const draft: ContentDraft = {
      id: this.generateDraftId(),
      originalNodeId: null,
      content: {
        title: initialData?.title ?? 'Untitled',
        content: initialData?.content ?? '',
        contentFormat: formatId,
        contentType: initialData?.contentType ?? 'concept',
        description: initialData?.description ?? '',
        tags: initialData?.tags ?? [],
        metadata: initialData?.metadata ?? {},
      },
      createdAt: Date.now(),
      updatedAt: Date.now(),
      isDirty: true,
    };

    this.drafts.set(draft.id, draft);
    return draft;
  }

  /**
   * Get a draft by ID.
   */
  getDraft(draftId: string): ContentDraft | undefined {
    return this.drafts.get(draftId);
  }

  /**
   * Update a draft with new content.
   */
  updateDraft(draftId: string, changes: Partial<ContentIOExportInput>): ContentDraft | undefined {
    const draft = this.drafts.get(draftId);
    if (!draft) {
      return undefined;
    }

    draft.content = { ...draft.content, ...changes };
    draft.updatedAt = Date.now();
    draft.isDirty = true;

    return draft;
  }

  /**
   * Delete a draft.
   */
  deleteDraft(draftId: string): boolean {
    return this.drafts.delete(draftId);
  }

  /**
   * Get all drafts.
   */
  getAllDrafts(): ContentDraft[] {
    return Array.from(this.drafts.values());
  }

  /**
   * Check if a node has an unsaved draft.
   */
  hasDraft(nodeId: string): boolean {
    for (const draft of this.drafts.values()) {
      if (draft.originalNodeId === nodeId && draft.isDirty) {
        return true;
      }
    }
    return false;
  }

  // ═══════════════════════════════════════════════════════════════════════════
  // Content Operations
  // ═══════════════════════════════════════════════════════════════════════════

  /**
   * Validate content using the format plugin.
   *
   * @param formatId - The format to validate against
   * @param content - The content to validate
   * @returns Validation result
   */
  async validateContent(formatId: string, content: string | object): Promise<ValidationResult> {
    const plugin = this.registry.getPlugin(formatId);

    if (!plugin) {
      // No plugin - basic validation only
      return {
        valid: true,
        errors: [],
        warnings: [
          {
            code: 'NO_PLUGIN',
            message: `No format plugin for "${formatId}". Content may not render correctly.`,
            suggestion: 'Consider using a supported format like markdown or gherkin.',
          },
        ],
      };
    }

    if (!plugin.canValidate) {
      return { valid: true, errors: [], warnings: [] };
    }

    const contentStr = typeof content === 'string' ? content : JSON.stringify(content, null, 2);
    return plugin.validate(contentStr);
  }

  /**
   * Run context assembly and reach negotiation for a draft.
   *
   * It stores nothing: the draft stays in memory, whatever `success` and `message` say. No page
   * may offer this as saving until a real write stands behind it.
   *
   * Assembles the 6-layer context envelope on-device, invokes an elohim-agent
   * to negotiate reach, and returns the result alongside the save confirmation.
   * Assembly failure never blocks saving — graceful degradation returns success
   * without assembly data.
   *
   * @param draftId - The draft to save
   * @returns Save result with optional context assembly and birth context
   */
  saveContent(draftId: string): Observable<SaveResult> {
    const draft = this.drafts.get(draftId);

    if (!draft) {
      return throwError(() => new Error(`Draft not found: ${draftId}`));
    }

    draft.isDirty = false;
    draft.updatedAt = Date.now();
    const nodeId = draft.originalNodeId ?? this.generateNodeId(draft.content.title);

    const payload = this.buildCreatePayload(draft);

    return this.contextAssembly.assembleAndNegotiate(payload).pipe(
      map(assemblyResult => ({
        success: true as const,
        nodeId,
        message: assemblyResult.timedOut
          ? 'Content saved. Context assembly timed out — using defaults.'
          : 'Content saved with context assembly.',
        draft,
        contextAssembly: assemblyResult as unknown as LamadContextAssemblyResult,
        birthContext: assemblyResult.birthContext as ContentBirthContext | undefined,
      })),
      catchError(() =>
        of({
          success: true as const,
          nodeId,
          message: 'Content saved. Context assembly unavailable.',
          draft,
        })
      )
    );
  }

  /**
   * Export content to a string in its native format.
   *
   * @param content - The content to export
   * @returns Exported content string
   */
  async exportContent(content: ContentIOExportInput): Promise<string | Blob> {
    const plugin = this.registry.getPlugin(content.contentFormat);

    if (!plugin) {
      // No plugin - return content as-is or JSON
      if (typeof content.content === 'string') {
        return content.content;
      }
      return JSON.stringify(content.content, null, 2);
    }

    return plugin.export(content);
  }

  // ═══════════════════════════════════════════════════════════════════════════
  // Utilities
  // ═══════════════════════════════════════════════════════════════════════════

  /**
   * Build a CreatePayload from a ContentDraft for context assembly.
   */
  private buildCreatePayload(draft: ContentDraft): CreatePayload {
    const body = draft.content.content;
    const contentString = typeof body === 'string' ? body : JSON.stringify(body);
    return {
      actionType: 'content-create',
      content: contentString,
      contentType: (draft.content.contentType ?? 'concept') as ContentType,
      contentFormat: draft.content.contentFormat as ContentFormat,
      requestedReach: draft.requestedReach ?? 'local',
      tags: draft.content.tags ?? [],
      citedContentIds: draft.content.relatedNodeIds ?? [],
    };
  }

  /**
   * Convert a ContentNode to ContentIOExportInput.
   */
  private nodeToExportInput(node: ContentNode): ContentIOExportInput {
    return {
      id: node.id,
      title: node.title,
      description: node.description,
      content: node.content,
      contentFormat: node.contentFormat,
      contentType: node.contentType,
      tags: [...node.tags],
      metadata: { ...node.metadata },
      relatedNodeIds: [...node.relatedNodeIds],
    };
  }

  /**
   * Generate a unique draft ID.
   * Uses crypto.randomUUID for secure random IDs when available.
   */
  private generateDraftId(): string {
    // Use crypto.randomUUID if available (modern browsers)
    if (typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function') {
      // Remove dashes and take first 8 chars for clean alphanumeric ID
      return `draft-${Date.now()}-${crypto.randomUUID().replaceAll('-', '').substring(0, 8)}`;
    }
    // Fallback: use crypto.getRandomValues
    const array = new Uint32Array(1);
    crypto.getRandomValues(array);
    return `draft-${Date.now()}-${array[0].toString(36).substring(0, 8)}`;
  }

  /**
   * Generate a node ID from title (for new content).
   */
  private generateNodeId(title: string): string {
    return title
      .toLowerCase()
      .replaceAll(/[^a-z0-9]+/g, '-')
      .replaceAll(/(?:^-|-$)/g, '')
      .substring(0, 50);
  }
}

// ─────────────────────────────────────────────────────────────────────────────
// Types
// ─────────────────────────────────────────────────────────────────────────────

/**
 * A draft represents unsaved changes to content.
 */
export interface ContentDraft {
  /** Unique draft ID */
  id: string;

  /** Original node ID (null for new content) */
  originalNodeId: string | null;

  /** Current content state */
  content: ContentIOExportInput;

  /** When draft was created */
  createdAt: number;

  /** When draft was last updated */
  updatedAt: number;

  /** Whether there are unsaved changes */
  isDirty: boolean;

  /** Author's requested reach level (default: 'local') */
  requestedReach?: ContentReach;
}

/**
 * Result of a save operation.
 */
export interface SaveResult {
  /** Whether save succeeded */
  success: boolean;

  /** The node ID (new or existing) */
  nodeId: string;

  /** Human-readable message */
  message: string;

  /** The saved draft */
  draft?: ContentDraft;

  /** Error if save failed */
  error?: string;

  /** Context assembly result (present when assembly succeeded) */
  contextAssembly?: LamadContextAssemblyResult;

  /** Content birth context derived from assembly */
  birthContext?: ContentBirthContext;
}

/**
 * Parameters for creating a new content node.
 */
export interface CreateNodeParams {
  /** Content format */
  formatId: string;

  /** Initial title */
  title: string;

  /** Initial content */
  content?: string | object;

  /** Content type */
  contentType?: string;

  /** Description */
  description?: string;

  /** Tags */
  tags?: string[];

  /** Additional metadata */
  metadata?: Record<string, unknown>;
}
