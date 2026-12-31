/**
 * EprRawNodeComponent — raw-node inspector for the universal EPR address.
 *
 * Renders an EPR AS AN ATOM (its own stored fields + provenance), distinct from
 * the rich pillar experience served by `/epr/{id}`. Mounted at
 * `/epr/{id}/raw`; the doorway serves the shell for this path (landed
 * separately). This is a blank-slate inspector: NO pillar chrome (no lamad
 * nav/mastery), NO blob-resolving/computed content path — it shows the atom as
 * stored, straight off the RAW wire shape from `GET /db/content/{id}`.
 *
 * The richer typed-relation neighborhood (closure walk) is a LATER slice;
 * relatedNodeIds (a flat sibling list) is enough here. The storage view carries
 * it inside `metadata`; a top-level list wins where one is served.
 *
 * Thin UI wrapper: the component shapes how the atom is SHOWN. It computes no
 * domain truth — identity (CID/anchor), reach grade, and validation status are
 * all backend-owned and displayed verbatim.
 */

import { CommonModule } from '@angular/common';
import { HttpClient } from '@angular/common/http';
import {
  ChangeDetectionStrategy,
  Component,
  computed,
  effect,
  inject,
  CUSTOM_ELEMENTS_SCHEMA,
} from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { ActivatedRoute, RouterModule } from '@angular/router';

import { Subject, map, startWith, switchMap } from 'rxjs';

import 'elohim-core/register';

import { AuthService } from '@app/imagodei/services/auth.service';

import { eprToUniversalHref } from '@elohim/service';

import { SeoService } from '../../../services/seo.service';
import { StorageClientService } from '../../services/storage-client.service';
import { readRecord } from '../epr-home/read-record';

// ── View model ──────────────────────────────────────────────────────────────
//
// The raw wire shape returned by GET /db/content/{id} is the protocol ContentView
// (camelCase, parsed JSON, proper booleans — delivered by the Rust boundary).
// We read it as delivered; no JSON.parse, no case conversion, no reshape. The
// inspector additionally reads `relatedNodeIds` defensively: it is a flat
// sibling list the storage layer may include on a node (present/empty).
//
// NOTE(wire-drift): the hand-written `StorageContentNode` interface that types
// `StorageClientService.getContent` has drifted from the authoritative
// `content-view.schema.json` / generated `ContentView` (it carries `metadataJson`
// + `tags` and lacks `metadata`/`dhtAnchorHash`). We read the live shape here
// rather than the stale interface. Reconciling the service interface to the
// generated `ContentView` is a separate, service-layer change.

interface RawNode {
  id: string;
  title: string;
  contentType: string;
  contentFormat: string;
  blobCid: string | null;
  contentSizeBytes: number | null;
  metadata: Record<string, unknown> | null;
  reach: string | null;
  validationStatus: string | null;
  createdBy: string | null;
  createdAt: string;
  updatedAt: string;
  dhtAnchorHash: string | null;
  relatedNodeIds: string[];
}

interface MetaEntry {
  key: string;
  value: string;
}

type LoadState =
  | { status: 'loading' }
  | { status: 'loaded'; node: RawNode }
  | { status: 'not-found' | 'held' | 'error' };

const PANEL_STATE: Readonly<Record<LoadState['status'], string>> = {
  loading: 'loading',
  loaded: 'loading',
  'not-found': 'empty',
  held: 'not-permitted',
  error: 'could-not-load',
};

// ── Wire → view-model projection (read-as-delivered, no reshape) ─────────────

function toRawNode(raw: Record<string, unknown>): RawNode {
  const metadata = (raw['metadata'] as Record<string, unknown> | null) ?? null;
  const related = raw['relatedNodeIds'] ?? metadata?.['relatedNodeIds'];
  return {
    id: String(raw['id'] ?? ''),
    title: String(raw['title'] ?? ''),
    contentType: String(raw['contentType'] ?? ''),
    contentFormat: String(raw['contentFormat'] ?? ''),
    blobCid: (raw['blobCid'] as string | null) ?? null,
    contentSizeBytes: (raw['contentSizeBytes'] as number | null) ?? null,
    metadata,
    reach: (raw['reach'] as string | null) ?? null,
    validationStatus: (raw['validationStatus'] as string | null) ?? null,
    createdBy: (raw['createdBy'] as string | null) ?? null,
    createdAt: String(raw['createdAt'] ?? ''),
    updatedAt: String(raw['updatedAt'] ?? ''),
    dhtAnchorHash: (raw['dhtAnchorHash'] as string | null) ?? null,
    relatedNodeIds: Array.isArray(related) ? (related as string[]) : [],
  };
}

function metaEntries(metadata: Record<string, unknown> | null): MetaEntry[] {
  if (!metadata) return [];
  return Object.entries(metadata).map(([key, value]) => ({
    key,
    value: typeof value === 'string' ? value : JSON.stringify(value),
  }));
}

@Component({
  selector: 'app-epr-raw-node',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [CommonModule, RouterModule],
  changeDetection: ChangeDetectionStrategy.OnPush,
  styleUrl: './epr-raw-node.component.css',
  templateUrl: './epr-raw-node.component.html',
})
export class EprRawNodeComponent {
  private readonly route = inject(ActivatedRoute);
  private readonly http = inject(HttpClient);
  private readonly storage = inject(StorageClientService);
  /** The reader is signed in, so signing in is not what is missing. */
  readonly signedIn = inject(AuthService).isAuthenticated;
  private readonly seo = inject(SeoService);

  /**
   * The requested EPR address/slug from the route. Read from the SNAPSHOT (not
   * the paramMap Observable) deliberately: this inspector is a dead-end surface —
   * relation links target the bare `/epr/{relId}` (the rich viewer), never a
   * raw→raw `/epr/{relId}/raw` neighbor — so the component is never reused across
   * a param change. If raw-to-raw navigation is ever added, switch this to the
   * paramMap Observable + restructure the state signal.
   */
  readonly resourceId = this.route.snapshot.paramMap.get('resourceId') ?? '';

  /** This page's own address, to come back to after signing in. */
  readonly address = `${eprToUniversalHref({ id: this.resourceId, tier: 'head' })}/raw`;

  readonly searchHref = '/lamad/search'; // route-literal-ok: cross-bundle mount link, not a minted content link

  private readonly retries = new Subject<void>();
  private readonly state = toSignal(
    this.retries.pipe(
      startWith(undefined),
      switchMap(() =>
        readRecord(this.http, this.storage.getStorageBaseUrl(), this.resourceId, false).pipe(
          map(
            (answer): LoadState =>
              answer.status === 'loaded'
                ? { status: 'loaded', node: toRawNode(answer.raw) }
                : { status: answer.status }
          ),
          startWith<LoadState>({ status: 'loading' })
        )
      )
    ),
    { initialValue: { status: 'loading' } as LoadState }
  );

  readonly status = computed(() => this.state().status);
  readonly node = computed<RawNode | null>(() => {
    const s = this.state();
    return s.status === 'loaded' ? s.node : null;
  });
  readonly metadata = computed<MetaEntry[]>(() => metaEntries(this.node()?.metadata ?? null));

  /** The author the record declares about itself: a claim in it, not its signer. */
  readonly author = computed(() => {
    const author = this.node()?.metadata?.['author'];
    return typeof author === 'string' && author ? author : null;
  });
  readonly panelState = computed(() => PANEL_STATE[this.status()]);
  /** The stored bytes are the record's picture, not its content. */
  readonly bytesAreCover = computed(() => {
    const n = this.node();
    const cover = n?.metadata?.['thumbnailUrl'];
    return !!n?.blobCid && typeof cover === 'string' && cover.endsWith(n.blobCid);
  });
  readonly blobLabel = computed(() => {
    if (this.bytesAreCover()) return 'Open the cover image';
    // An app's bytes are a zip of its files.
    return this.node()?.contentFormat === 'html5-app'
      ? 'Download the files (zip)'
      : 'Open the stored bytes';
  });

  constructor() {
    effect(() => {
      const s = this.state();
      if (s.status === 'loaded') this.seo.setTitle(`Raw record: ${s.node.title || s.node.id}`);
      if (s.status === 'not-found') this.seo.setTitle('Out of reach');
      if (s.status === 'held') this.seo.setTitle('Not open to you yet');
      if (s.status === 'error') this.seo.setTitle("Couldn't load this record");
    });
  }

  retry(): void {
    this.retries.next();
  }

  /** Plain href to the canonical blob path (same-origin, served by storage/doorway). */
  blobHref(hash: string): string {
    return `/blob/${hash}`;
  }
}
