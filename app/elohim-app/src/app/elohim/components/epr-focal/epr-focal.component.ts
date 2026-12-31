import { CommonModule } from '@angular/common';
import {
  AfterViewChecked,
  CUSTOM_ELEMENTS_SCHEMA,
  ChangeDetectionStrategy,
  ChangeDetectorRef,
  Component,
  ComponentRef,
  EventEmitter,
  Input,
  OnChanges,
  OnDestroy,
  Output,
  SimpleChanges,
  ViewChild,
  ViewContainerRef,
  inject,
} from '@angular/core';

import { takeUntil } from 'rxjs/operators';

import 'elohim-core/register';
import { Subject } from 'rxjs';

import { ContentNode } from '@app/lamad/models/content-node.model';
import { RendererInitializerService } from '@app/lamad/renderers/renderer-initializer.service';
import {
  ContentRenderer,
  RendererRegistryService,
} from '@app/lamad/renderers/renderer-registry.service';
import { ContentService } from '@app/lamad/services/content.service';

import { ContentBackendService } from '../../services/content.service';
import { isByteCid } from '../../utils/raw-cid-verify';

/**
 * The node shape the focal slot loads and hands back. Shell consumers import
 * THIS alias so the lamad content substrate is referenced from one shell file
 * only (the cross-workspace import ratchet counts specifiers per file).
 */
export type FocalNode = ContentNode;

/**
 * The signed-in read answers a failure with a stand-in record, or with the
 * address of the bytes it could not fetch. Neither is the content.
 */
function bodyArrived(node: FocalNode): boolean {
  return (
    (node.contentType as string) !== 'placeholder' &&
    !(typeof node.content === 'string' && isByteCid(node.content))
  );
}

/**
 * EprFocalComponent — the focal render slot of the EPR atom home.
 *
 * Extracted from ContentDeliveryComponent (count-neutral under the import
 * ratchet): slug in, registered renderer hosted, node handed back to the
 * frame. Owns NO chrome, NO legs, NO provenance — only the content itself.
 * Renderer registration is manifest-driven through RendererInitializerService,
 * which must be injected here because this slot mounts outside LamadLayout.
 */
@Component({
  selector: 'app-epr-focal',
  standalone: true,
  imports: [CommonModule],
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  changeDetection: ChangeDetectionStrategy.OnPush,
  templateUrl: './epr-focal.component.html',
  styleUrl: './epr-focal.component.css',
})
export class EprFocalComponent implements OnChanges, AfterViewChecked, OnDestroy {
  @Input({ required: true }) slug!: string;
  @Input() anonymousPublicRead = false;
  @Output() readonly nodeLoaded = new EventEmitter<FocalNode>();
  @Output() readonly notFound = new EventEmitter<string>();
  @Output() readonly failed = new EventEmitter<string>();
  /** The rendered content asked to leave Focus (Escape pressed inside a framed app). */
  @Output() readonly leaveFocus = new EventEmitter<void>();
  /** The reader followed a link to another record inside a framed app. */
  @Output() readonly openRecord = new EventEmitter<{ id: string; section: string | null }>();

  @ViewChild('rendererHost', { read: ViewContainerRef, static: false })
  rendererHost!: ViewContainerRef;

  node: FocalNode | null = null;
  isLoading = true;
  hasRegisteredRenderer = false;

  private rendererRef: ComponentRef<ContentRenderer> | null = null;
  private pendingRendererLoad = false;
  private readonly destroy$ = new Subject<void>();
  private readonly contentService = inject(ContentService);
  private readonly publicContent = inject(ContentBackendService);
  private readonly rendererRegistry = inject(RendererRegistryService);
  // Injecting triggers manifest-driven renderer registration (side effect).
  private readonly _rendererInit = inject(RendererInitializerService);
  private readonly cdr = inject(ChangeDetectorRef);

  ngOnChanges(changes: SimpleChanges): void {
    if (changes['slug'] && this.slug) this.load(this.slug);
  }

  ngAfterViewChecked(): void {
    if (this.pendingRendererLoad && this.node && this.rendererHost) {
      this.pendingRendererLoad = false;
      this.loadRenderer();
    }
  }

  ngOnDestroy(): void {
    this.destroy$.next();
    this.destroy$.complete();
    this.destroyRenderer();
  }

  getStringContent(content: string | object): string {
    return typeof content === 'string' ? content : JSON.stringify(content, null, 2);
  }

  private load(slug: string): void {
    this.isLoading = true;
    this.node = null;
    this.destroyRenderer();
    (this.anonymousPublicRead
      ? this.publicContent.getContent(slug, true)
      : this.contentService.getContentBySlug(slug)
    )
      .pipe(takeUntil(this.destroy$))
      .subscribe({
        next: node => {
          this.isLoading = false;
          if (node && !bodyArrived(node)) {
            this.fail(slug);
            return;
          }
          if (!node) {
            this.publicContent.invalidateContent(slug);
            this.notFound.emit(slug);
            this.cdr.markForCheck();
            return;
          }
          this.node = node;
          // The registry is synchronous, so decide here: the template must never show the raw
          // fallback for a format that has a renderer while creation waits for a later check.
          this.hasRegisteredRenderer = this.rendererRegistry.getRenderer(node) !== null;
          if (this.rendererHost) {
            this.loadRenderer();
          } else {
            this.pendingRendererLoad = true;
          }
          this.nodeLoaded.emit(node);
          this.cdr.markForCheck();
        },
        error: () => this.fail(slug),
      });
  }

  private fail(slug: string): void {
    this.isLoading = false;
    // The signed-in read keeps its answer, failures included; asking again must ask.
    this.publicContent.invalidateContent(slug);
    this.failed.emit(slug);
    this.cdr.markForCheck();
  }

  private loadRenderer(): void {
    if (!this.node || !this.rendererHost) return;
    this.destroyRenderer();
    this.rendererHost.clear();
    const rendererComponent = this.rendererRegistry.getRenderer(this.node);
    if (!rendererComponent) {
      this.hasRegisteredRenderer = false;
      this.cdr.markForCheck();
      return;
    }
    this.hasRegisteredRenderer = true;
    this.rendererRef = this.rendererHost.createComponent(rendererComponent);
    this.rendererRef.setInput('node', this.node);
    // The page around this slot shows the record's title, so the renderer must not repeat it.
    if ('titleShown' in this.rendererRef.instance) {
      this.rendererRef.setInput('titleShown', true);
    }
    // Only a framed renderer offers this: keys pressed in its frame never reach the page.
    const { leaveFocus, openRecord } = this.rendererRef.instance as Partial<
      Pick<EprFocalComponent, 'leaveFocus' | 'openRecord'>
    >;
    leaveFocus?.pipe(takeUntil(this.destroy$)).subscribe(() => this.leaveFocus.emit());
    openRecord?.pipe(takeUntil(this.destroy$)).subscribe(asked => this.openRecord.emit(asked));
    this.cdr.markForCheck();
  }

  private destroyRenderer(): void {
    if (this.rendererRef) {
      this.rendererRef.destroy();
      this.rendererRef = null;
    }
  }
}
