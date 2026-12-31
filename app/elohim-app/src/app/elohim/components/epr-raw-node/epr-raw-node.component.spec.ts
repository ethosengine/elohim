/**
 * EprRawNodeComponent Tests
 *
 * The raw-node inspector renders an EPR AS AN ATOM — its own stored fields and
 * provenance — distinct from the rich pillar experience. These specs pin:
 *  - identity/type/reach/relations/provenance/metadata are rendered from the
 *    RAW wire shape (no blob resolution, no computed content path),
 *  - dhtAnchorHash: null is the expected dev/alpha anchor gap, NOT an error,
 *  - a null node renders a clear "not found" state with the requested id
 *    (NOT a blank/raw-JSON fallback).
 */

import { HttpClient, HttpErrorResponse } from '@angular/common/http';
import { signal } from '@angular/core';
import { vi, describe, it, expect, beforeEach } from 'vitest';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { RouterModule } from '@angular/router';
import { ActivatedRoute } from '@angular/router';
import { Observable, of, throwError } from 'rxjs';

import { EprRawNodeComponent } from './epr-raw-node.component';
import { SeoService } from '../../../services/seo.service';
import { StorageClientService } from '../../services/storage-client.service';
import { AuthService } from '@app/imagodei/services/auth.service';
import { byteCidOfText } from '@app/testing/byte-cid';

// ── Helpers ───────────────────────────────────────────────────────────────────

function query(fixture: ComponentFixture<EprRawNodeComponent>, testId: string): Element | null {
  return fixture.nativeElement.querySelector(`[data-testid="${testId}"]`);
}

function queryAll(
  fixture: ComponentFixture<EprRawNodeComponent>,
  testId: string
): NodeListOf<Element> {
  return fixture.nativeElement.querySelectorAll(`[data-testid="${testId}"]`);
}

function text(fixture: ComponentFixture<EprRawNodeComponent>): string {
  return fixture.nativeElement.textContent ?? '';
}

// Raw wire shape (ContentView), with the relations augmentation the inspector reads.
const BLOB_CID = byteCidOfText('fair exchange blob');

function makeNode(overrides: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    id: 'fair-exchange',
    hAppId: 'elohim',
    title: 'Fair Exchange',
    description: 'A concept node',
    contentType: 'concept',
    contentFormat: 'markdown',
    blobCid: BLOB_CID,
    contentSizeBytes: 2048,
    metadata: { difficulty: 'intro', author: 'matthew' },
    reach: 'commons',
    validationStatus: 'valid',
    createdBy: 'agent-xyz',
    createdAt: '2026-01-01T00:00:00Z',
    updatedAt: '2026-02-01T00:00:00Z',
    contentBody: '# Fair Exchange',
    dhtAnchorHash: 'uhCkk-anchor',
    relatedNodeIds: ['reciprocity', 'trust-game'],
    ...overrides,
  };
}

function setup(
  answer: Observable<unknown>,
  resourceId = 'fair-exchange'
): { fixture: ComponentFixture<EprRawNodeComponent>; get: ReturnType<typeof vi.fn> } {
  const get = vi.fn().mockReturnValue(answer);

  TestBed.configureTestingModule({
    imports: [EprRawNodeComponent, RouterModule.forRoot([])],
    providers: [
      { provide: HttpClient, useValue: { get } },
      {
        provide: StorageClientService,
        useValue: { getStorageBaseUrl: () => 'https://doorway.test' },
      },
      { provide: AuthService, useValue: { isAuthenticated: signal(false) } },
      {
        provide: ActivatedRoute,
        useValue: { snapshot: { paramMap: new Map([['resourceId', resourceId]]) } },
      },
    ],
  });

  const fixture = TestBed.createComponent(EprRawNodeComponent);
  fixture.detectChanges();
  return { fixture, get };
}

// ── Suite ─────────────────────────────────────────────────────────────────────

describe('EprRawNodeComponent', () => {
  beforeEach(() => {
    TestBed.resetTestingModule();
  });

  // ── Loaded state ──────────────────────────────────────────────────────────

  describe('loaded node', () => {
    it('renders the root inspector with its testid', () => {
      const { fixture } = setup(of(makeNode()));
      expect(query(fixture, 'epr-raw-node')).toBeTruthy();
    });

    it('asks the doorway for the record the address names', () => {
      const { get } = setup(of(makeNode()), 'reciprocity');
      expect(get).toHaveBeenCalledWith(
        'https://doorway.test/db/content/reciprocity',
        expect.anything()
      );
    });

    it('shows identity, type, reach and validation as stored', () => {
      const { fixture } = setup(of(makeNode()));
      const body = text(fixture);

      expect(body).toContain('fair-exchange'); // id / address
      expect(body).toContain('concept'); // contentType
      expect(body).toContain('markdown'); // contentFormat
      expect(body).toContain(BLOB_CID); // blobCid
      expect(body).toContain('commons'); // reach
      expect(body).toContain('valid'); // validationStatus
    });

    it('links the blobCid to /blob/{hash}', () => {
      const { fixture } = setup(of(makeNode()));
      const link = query(fixture, 'epr-raw-blob-link') as HTMLAnchorElement | null;

      expect(link).toBeTruthy();
      expect(link!.getAttribute('href')).toBe(`/blob/${BLOB_CID}`);
      // discernible link text for a11y
      expect((link!.textContent ?? '').trim().length).toBeGreaterThan(0);
    });

    it('renders one /epr/{relatedId} link per relatedNodeId', () => {
      const { fixture } = setup(of(makeNode()));
      const links = queryAll(fixture, 'epr-raw-relation-link');

      expect(links.length).toBe(2);
      const hrefs = Array.from(links).map(a => a.getAttribute('href'));
      expect(hrefs).toContain('/epr/reciprocity');
      expect(hrefs).toContain('/epr/trust-game');
    });

    it('reads the relations from metadata, where the storage view carries them', () => {
      const { fixture } = setup(
        of(
          makeNode({
            relatedNodeIds: undefined,
            metadata: { relatedNodeIds: ['manifesto', 'governance-epic'] },
          })
        )
      );
      const hrefs = Array.from(queryAll(fixture, 'epr-raw-relation-link')).map(a =>
        a.getAttribute('href')
      );
      expect(hrefs).toEqual(['/epr/manifesto', '/epr/governance-epic']);
      expect(query(fixture, 'epr-raw-relations-empty')).toBeNull();
    });

    it('has a way back to the page, and names the record in the tab', () => {
      const setTitle = vi.spyOn(SeoService.prototype, 'setTitle');
      const { fixture } = setup(of(makeNode()));
      const back = query(fixture, 'epr-raw-back')!;
      expect(back.getAttribute('href')).toBe('/epr/fair-exchange');
      expect(back.textContent).toContain('Fair Exchange');
      expect(setTitle).toHaveBeenCalledWith('Raw record: Fair Exchange');
      setTitle.mockRestore();
    });

    it('says what the bytes link gives you', () => {
      const { fixture } = setup(of(makeNode({ contentFormat: 'html5-app' })));
      expect(query(fixture, 'epr-raw-blob-link')?.textContent).toContain(
        'Download the files (zip)'
      );
    });

    it('renders an empty-relations note when there are no related nodes', () => {
      const { fixture } = setup(of(makeNode({ relatedNodeIds: [] })));

      expect(queryAll(fixture, 'epr-raw-relation-link').length).toBe(0);
      expect(query(fixture, 'epr-raw-relations-empty')).toBeTruthy();
    });

    it('renders provenance including createdAt and createdBy', () => {
      const { fixture } = setup(of(makeNode()));
      const prov = query(fixture, 'epr-raw-provenance');

      expect(prov).toBeTruthy();
      expect(prov!.textContent).toContain('2026-01-01T00:00:00Z'); // createdAt
      expect(prov!.textContent).toContain('agent-xyz'); // createdBy
    });

    it('says no signer is recorded, beside the author the record declares', () => {
      const { fixture } = setup(of(makeNode({ createdBy: null })));
      const prov = query(fixture, 'epr-raw-provenance');

      expect(prov!.textContent).toContain('no signer recorded');
      expect(prov!.textContent).toContain('Author, as declared');
      expect(prov!.textContent).toContain('matthew');
    });

    it('renders metadata object keys as a definition list', () => {
      const { fixture } = setup(of(makeNode()));
      const meta = query(fixture, 'epr-raw-metadata');

      expect(meta).toBeTruthy();
      expect(meta!.textContent).toContain('difficulty');
      expect(meta!.textContent).toContain('intro');
      expect(meta!.textContent).toContain('author');
      expect(meta!.textContent).toContain('matthew');
    });

    it('uses real heading structure (one h1, multiple h2)', () => {
      const { fixture } = setup(of(makeNode()));
      const h1s = fixture.nativeElement.querySelectorAll('h1');
      const h2s = fixture.nativeElement.querySelectorAll('h2');

      expect(h1s.length).toBe(1);
      expect(h2s.length).toBeGreaterThanOrEqual(5); // identity/type/reach/relations/provenance/metadata
    });
  });

  // ── Anchor gap ────────────────────────────────────────────────────────────

  describe('dhtAnchorHash gap', () => {
    it('renders "not yet anchored" (NOT an error) when dhtAnchorHash is null', () => {
      const { fixture } = setup(of(makeNode({ dhtAnchorHash: null })));

      expect(query(fixture, 'epr-raw-error')).toBeNull();
      expect(query(fixture, 'epr-raw-node')).toBeTruthy();
      expect(text(fixture)).toContain('not yet anchored');
    });

    it('shows the anchor hash when present', () => {
      const { fixture } = setup(of(makeNode()));
      expect(text(fixture)).toContain('uhCkk-anchor');
    });
  });

  // ── Not-found state ───────────────────────────────────────────────────────

  describe('not found', () => {
    it('renders a clear not-found state with the requested id when node is null', () => {
      const { fixture } = setup(of(null), 'ghost-id');

      const notFound = query(fixture, 'epr-raw-not-found');
      expect(notFound).toBeTruthy();
      expect(notFound!.textContent).toContain('ghost-id');
      expect(notFound!.textContent).toContain('It may be mistyped');
      expect(notFound!.querySelector('a[href="/"]')).toBeTruthy();
      // not a raw-JSON / blank fallback
      expect(query(fixture, 'epr-raw-metadata')).toBeNull();
      expect(text(fixture)).not.toContain('{');
    });

    it('says a held record is not open yet, and offers signing in', () => {
      const refused = throwError(() => new HttpErrorResponse({ status: 403 }));
      const { fixture } = setup(refused, 'elohim-lamad');
      const held = query(fixture, 'epr-raw-held');
      expect(held?.textContent).toContain('This record is not open to you yet');
      expect(query(fixture, 'epr-raw-sign-in')?.getAttribute('href')).toBe(
        '/identity/login?returnUrl=%2Fepr%2Felohim-lamad%2Fraw'
      );
    });
  });
});
