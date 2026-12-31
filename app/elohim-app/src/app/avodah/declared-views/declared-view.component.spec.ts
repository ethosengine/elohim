import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { ActivatedRoute, provideRouter } from '@angular/router';
import { describe, expect, it, vi } from 'vitest';

import { RequestFailure } from '@app/elohim/utils/request-failure';

import { DeclaredViewComponent } from './declared-view.component';
import { DeclaredViewService, PROJECTION_FEED } from './declared-view.service';
import { OfflineViewRepository } from './offline-view.repository';
import { presentation, type Reading } from './view-reading';
import type { Subject } from './view-contract';

describe('a view with nothing to show', () => {
  const open = async (failure: Error) => {
    const refuse = vi.fn().mockRejectedValue(failure);
    TestBed.configureTestingModule({
      providers: [
        provideRouter([]),
        {
          provide: ActivatedRoute,
          useValue: { snapshot: { paramMap: { get: () => 'anything' } } },
        },
        { provide: OfflineViewRepository, useValue: { load: async () => undefined } },
        {
          provide: PROJECTION_FEED,
          useValue: {
            open: vi.fn().mockResolvedValue(undefined),
            capture: refuse,
            history: refuse,
          },
        },
      ],
    });
    const fixture = TestBed.createComponent(DeclaredViewComponent);
    await fixture.whenStable();
    const page = fixture.nativeElement as HTMLElement;
    await vi.waitFor(() => {
      fixture.detectChanges();
      expect(page.querySelector('elohim-state-panel[state="loading"]')).toBeNull();
    });
    return page;
  };

  it.each([
    [new RequestFailure('Not Found', 404), 'empty'],
    [new RequestFailure('expired', 401), 'not-permitted'],
    [new TypeError('Failed to fetch'), 'could-not-load'],
  ])('%s: says what happened and claims no kept copy', async (failure, state) => {
    const page = await open(failure);
    expect(page.querySelector('elohim-state-panel')?.getAttribute('state')).toBe(state);
    expect(page.textContent).not.toMatch(/Offline|still here|kept copy|Not Found|Failed to fetch/);
  });
});

describe('observation-bound detail selection', () => {
  it('renders a plan and keeps sibling delivery separate when a new capture arrives', async () => {
    const capture = (sequence: number, household: string): Reading => ({
      observation: {
        sequence,
        snapshotCid: 's' + sequence,
        declarationCid: 'd1',
        observedAt: '2026-12-20T00:00:00Z',
      },
      presentation: presentation({ titleField: 'title', statusField: 'status' }),
      projection: {
        version: 1,
        purpose: 'Orchard',
        declaration: 'view.json',
        declaration_cid: 'd1',
        method: 'native',
        reader_versions: {},
        sources: {},
        input_versions: {},
        governance: {},
        diagnostics: [],
        subjects: [
          {
            identity: 'orchard',
            source: 'orchard.md',
            version: 'v1',
            fields: { title: 'Water the trees', status: 'active' },
            relationships: {},
            readings: {
              evidence: {
                reader: 'reconciliation',
                state: 'available',
                value: { assertions: [] },
                stationRollup: [
                  {
                    address: 'tend/B',
                    device: 'no claim',
                    household,
                    peers:
                      sequence > 1
                        ? [{ store: 'orchard-store', lines: ['fulfilled on North'] }]
                        : [],
                  },
                ],
              },
            },
          },
        ],
      },
    });
    const readings = signal([capture(1, 'no claim')]);
    const selected = signal(0);
    const view = {
      readings,
      selected,
      open: vi.fn(),
      busy: signal(false),
      offline: signal(false),
      retained: signal(false),
      error: signal(''),
      failure: signal(null),
    };
    await TestBed.configureTestingModule({
      imports: [DeclaredViewComponent],
      providers: [
        provideRouter([]),
        { provide: ActivatedRoute, useValue: { snapshot: { paramMap: { get: () => 'plan' } } } },
      ],
    })
      .overrideComponent(DeclaredViewComponent, {
        set: { providers: [{ provide: DeclaredViewService, useValue: view }] },
      })
      .compileComponents();
    const fixture = TestBed.createComponent(DeclaredViewComponent);
    fixture.detectChanges();
    const page: HTMLElement = fixture.nativeElement;
    expect(page.querySelector('h3')?.textContent).toContain('Water the trees');
    expect(page.querySelector('[data-testid="station-rollup"] tbody')?.textContent).toContain(
      'tend/B'
    );
    readings.update(history => [...history, capture(2, 'fulfilled')]);
    selected.set(1);
    fixture.detectChanges();
    const cells = page.querySelectorAll('[data-testid="station-rollup"] td');
    expect(cells[0].textContent).toContain('no claim');
    expect(cells[1].textContent).toContain('fulfilled · differs');
    const records = cells[1].querySelector('details');
    expect(records?.open).toBe(false);
    records?.querySelector('summary')?.click();
    expect(records?.open).toBe(true);
    expect(records?.textContent).toContain('fulfilled on North');
    expect(page.textContent).toContain('Unchanged reading');
    expect(page.textContent).not.toContain('Evidence changed');
  });

  it('clears open card and source when refresh replaces the reading and removes that source', () => {
    const subject: Subject = {
      identity: 'north',
      source: 'north.md',
      version: 'v1',
      fields: { $group: 'goals', $title: 'North orchard' },
      readings: {},
      relationships: {},
    };
    const first: Reading = {
      observation: {
        sequence: 1,
        snapshotCid: 's1',
        declarationCid: 'd1',
        observedAt: '2026-10-13T00:00:00Z',
      },
      projection: {
        version: 2,
        composition: {
          authority: 'Local interpretation',
          views: ['Progress', 'Board', 'Burndown', 'Sources'],
          links: [],
          groups: [
            { id: 'goals', label: 'Goals', role: 'focus', presentation: presentation() },
            { id: 'plots', label: 'Plots', role: 'work', presentation: presentation() },
          ],
        },
        purpose: 'orchard',
        declaration: 'view.json',
        declaration_cid: 'd1',
        method: 'native',
        reader_versions: {},
        subjects: [subject],
        sources: { 'north.md': 'v1' },
        input_versions: {},
        governance: {},
        diagnostics: [],
      },
      presentation: presentation(),
    };
    const readings = signal([first]);
    const source = vi.fn(() => 'original captured bytes');
    TestBed.configureTestingModule({
      providers: [
        { provide: DeclaredViewService, useValue: { readings, selected: signal(0), source } },
        { provide: ActivatedRoute, useValue: {} },
      ],
    });
    const component = TestBed.runInInjectionContext(() => new DeclaredViewComponent());
    expect(component.tab()).toBe('Progress');
    expect(component.progressSubjects()).toHaveLength(1);
    component.progressQuery.set('missing');
    expect(component.progressSubjects()).toHaveLength(0);
    expect(component.focusSubjects()).toHaveLength(1);
    component.group.set('goals');
    component.detail.set(subject);
    component.showSource('north.md');
    expect(component.sourceText()).toBe('original captured bytes');
    readings.set([
      {
        ...first,
        observation: { ...first.observation, sequence: 2 },
        projection: { ...first.projection, subjects: [], sources: {} },
      },
    ]);
    expect(component.detail()).toBeNull();
    expect(component.sourceText()).toBe('');
    expect(component.tab()).toBe('Sources');
    expect(component.group()).toBe('goals');
    expect(source).toHaveBeenCalledTimes(1);
  });
});
