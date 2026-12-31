import { CommonModule } from '@angular/common';
import { Component, Input, inject, CUSTOM_ELEMENTS_SCHEMA } from '@angular/core';

// @coverage: 46.7% (2026-02-24)

import { ContentNode } from '../../../models/content-node.model';
import { ContentFormatRegistryService } from '../../services/content-format-registry.service';
import { ContentIOService } from '../../services/content-io.service';

/**
 * Simple download button for content.
 *
 * Downloads content in its source format (contentFormat field).
 * Only visible if a plugin exists that can export this format.
 *
 * Usage:
 * <app-content-download [node]="contentNode"></app-content-download>
 */
@Component({
  selector: 'app-content-download',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [CommonModule],
  template: `
    <button
      *ngIf="canDownload"
      type="button"
      class="download-btn"
      (click)="download()"
      [disabled]="downloading"
      [title]="'Download as ' + formatLabel"
      data-testid="content-download"
    >
      <elohim-icon [attr.name]="downloading ? 'hourglass_top' : 'download'"></elohim-icon>
      <span class="label">{{ formatLabel }}</span>
    </button>
    <p class="download-problem" role="status">
      {{ failed ? "This couldn't be downloaded. Try again in a moment." : '' }}
    </p>
  `,
  styles: [
    `
      .download-btn {
        display: inline-flex;
        align-items: center;
        gap: 0.5rem;
        min-height: 44px;
        padding: 0 1rem;
        background: var(--el-surface);
        color: var(--el-text-strong);
        border: 1px solid var(--el-border-strong);
        border-radius: var(--el-radius-md);
        font-family: var(--el-font-ui);
        font-size: 1rem;
        font-weight: 500;
        cursor: pointer;
      }

      .download-btn:hover:not(:disabled) {
        background: var(--el-surface-hover);
      }

      .download-btn:focus-visible {
        outline: 2px solid var(--el-focus-ring);
        outline-offset: 2px;
      }

      .download-btn:disabled {
        color: var(--el-text-muted);
        cursor: default;
      }

      .download-problem {
        margin: 0;
        color: var(--el-error);
        font-family: var(--el-font-ui);
        font-size: 0.875rem;
      }

      .download-problem:not(:empty) {
        margin-top: 0.5rem;
      }
    `,
  ],
})
export class ContentDownloadComponent {
  @Input() node!: ContentNode;

  downloading = false;
  /** The last try gave the person nothing. */
  failed = false;

  private readonly contentIO = inject(ContentIOService);
  private readonly registry = inject(ContentFormatRegistryService);

  /**
   * Whether download is available for this content.
   */
  get canDownload(): boolean {
    if (!this.node?.contentFormat) return false;
    const plugin = this.registry.getPlugin(this.node.contentFormat);
    return !!plugin?.canExport;
  }

  /**
   * Human-readable format label.
   */
  get formatLabel(): string {
    if (!this.node?.contentFormat) return '';
    const plugin = this.registry.getPlugin(this.node.contentFormat);
    return plugin?.displayName ?? this.node.contentFormat;
  }

  /**
   * Download the content in its source format.
   */
  async download(): Promise<void> {
    if (!this.canDownload || this.downloading) return;

    this.downloading = true;
    this.failed = false;

    try {
      await this.contentIO.downloadAsFormat(
        {
          id: this.node.id,
          title: this.node.title,
          description: this.node.description,
          content: this.node.content,
          contentFormat: this.node.contentFormat,
          contentType: this.node.contentType,
          tags: this.node.tags,
          metadata: this.node.metadata,
          relatedNodeIds: this.node.relatedNodeIds,
        },
        this.node.contentFormat
      );
    } catch {
      this.failed = true;
    } finally {
      this.downloading = false;
    }
  }
}
