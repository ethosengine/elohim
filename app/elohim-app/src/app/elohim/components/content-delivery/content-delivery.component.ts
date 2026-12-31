import {
  ChangeDetectorRef,
  Component,
  CUSTOM_ELEMENTS_SCHEMA,
  OnDestroy,
  OnInit,
  inject,
} from '@angular/core';
import { ActivatedRoute, RouterLink } from '@angular/router';

import { takeUntil } from 'rxjs/operators';

import 'elohim-core/register';
import { ELOHIM_SEARCH_ROUTE } from 'elohim-core';
import { Subject } from 'rxjs';

import { SeoService } from '../../../services/seo.service';
import { EprFocalComponent, FocalNode } from '../epr-focal/epr-focal.component';

/**
 * Steward attribution row for the delivery view's provenance data.
 *
 * NOTE: The omnibar that consumed this is now runtime chrome (server-rendered
 * by the doorway), not a per-route Angular component — see
 * genesis/docs/superpowers/specs/2026-06-26-native-rust-epr-shell-ssr-design.md.
 * These fields stay populated as the provenance source the runtime chrome reads
 * once /deliver is brought under SSR (currently a CSR route — coverage gap).
 */
interface OmnibarSteward {
  humanId: string;
  displayName: string;
  ratio: number;
}

/** A path is drawn as a list of contents that opens with its own title and purpose. */
const TITLES_ITSELF = 'epr-composite';
/** Stored descriptions are cut at this length, so a longer one is the opening of the text, broken off. */
const CUT_AT = 499;

/** The record's description when it adds a line of purpose to the title, as words, not markdown. */
function purposeOf(node: FocalNode): string {
  const words = (node.description ?? '').replaceAll(/\[([^[\]]*)\]\([^()]*\)/g, '$1').trim();
  return words.length < CUT_AT && words !== node.title.trim() ? words : '';
}

/**
 * ContentDeliveryComponent — Full-page content delivery with protocol omnibar.
 *
 * This is NOT the learning viewer. It renders a ContentNode as the entire page,
 * with no Angular app chrome — just a way home, the record's title and the content.
 * Used for public content delivery via /deliver/:slug. Composes <app-epr-focal>
 * for the render itself; keeps provenance/SEO here.
 */
@Component({
  selector: 'app-content-delivery',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [RouterLink, EprFocalComponent],
  templateUrl: './content-delivery.component.html',
  styleUrls: ['./content-delivery.component.css'],
})
export class ContentDeliveryComponent implements OnInit, OnDestroy {
  slug = '';
  /** What the page says above the record; null while waiting, and when the record says it. */
  heading: { title: string; purpose: string } | null = null;
  absence: 'not-found' | 'could-not-load' | null = null;
  readonly searchHref = ELOHIM_SEARCH_ROUTE;

  // Omnibar data
  contentAddress = '';
  omnibarStewards: OmnibarSteward[] = [];
  reach = '';
  deliverySource = '';

  private readonly destroy$ = new Subject<void>();
  private readonly route = inject(ActivatedRoute);
  private readonly seoService = inject(SeoService);
  private readonly cdr = inject(ChangeDetectorRef);

  ngOnInit(): void {
    // Derive delivery source from current hostname
    if (typeof window !== 'undefined') {
      // eslint-disable-next-line no-restricted-syntax -- SSR-safe: guarded by the typeof check above
      this.deliverySource = `doorway ${window.location.hostname}`;
    }

    this.route.params.pipe(takeUntil(this.destroy$)).subscribe(params => {
      const slug = params['slug'] as string;
      if (slug) {
        this.slug = slug;
        this.absence = null;
        this.heading = null;
        this.cdr.markForCheck();
      }
    });
  }

  ngOnDestroy(): void {
    this.destroy$.next();
    this.destroy$.complete();
  }

  onNodeLoaded(node: FocalNode): void {
    this.heading =
      (node.contentFormat as string) === TITLES_ITSELF
        ? null
        : { title: node.title, purpose: purposeOf(node) };
    this.contentAddress = node.id;
    this.reach = (node.reach as string) || 'commons';
    this.omnibarStewards = (node.stewardedBy ?? []).map(s => ({
      humanId: s.humanId,
      displayName: s.humanId,
      ratio: s.affinity ?? 0,
    }));
    this.seoService.updateForContent({
      id: node.id,
      title: node.title,
      summary: node.description,
      contentType: node.contentType,
      thumbnailUrl: node.metadata?.['thumbnailUrl'],
      authors: node.metadata?.['authors'],
      createdAt: node.createdAt,
      updatedAt: node.updatedAt,
    });
    this.cdr.markForCheck();
  }

  onNotFound(): void {
    this.show('not-found');
  }

  onFailed(): void {
    this.show('could-not-load');
  }

  /** Ask again: the focal slot is drawn afresh, which is what makes it load. */
  retry(): void {
    this.absence = null;
    this.cdr.markForCheck();
  }

  private show(absence: 'not-found' | 'could-not-load'): void {
    this.absence = absence;
    this.seoService.updateSeo({
      title: absence === 'not-found' ? 'Page not found' : 'Not available',
      description: 'This page cannot be shown.',
      noIndex: true,
    });
    this.cdr.markForCheck();
  }
}
