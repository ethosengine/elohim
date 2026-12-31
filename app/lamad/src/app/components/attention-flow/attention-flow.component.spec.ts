import { ComponentFixture, TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import { of, throwError } from 'rxjs';
import { vi, type Mock } from 'vitest';

import { LAMAD_STORAGE_CLIENT } from '../../interfaces/storage.interface';

import { AttentionFlowComponent } from './attention-flow.component';

const seen = (subjectCid: string, observedAt: number, title?: string) => ({
  observedAt,
  kind: 'lamad:content-viewed',
  subjectCid,
  title,
  dwellMs: 4000,
  scrollDepthPct: 50,
});

/** As the node answers: the newest first. */
const ENTRIES = [
  seen('concept-care', 1_790_000_300),
  seen('concept-trust', 1_790_000_200, 'What trust is'),
  seen('concept-care', 1_790_000_100),
];

describe('AttentionFlowComponent', () => {
  let fixture: ComponentFixture<AttentionFlowComponent>;
  let getObservationStream: Mock;

  const page = (): HTMLElement => fixture.nativeElement as HTMLElement;
  const panel = (): HTMLElement | null => page().querySelector('elohim-state-panel');
  const rows = (): HTMLElement[] =>
    Array.from(page().querySelectorAll<HTMLElement>('[data-testid="attention-event"]'));

  function open(): void {
    TestBed.configureTestingModule({
      imports: [AttentionFlowComponent],
      providers: [
        provideRouter([]),
        { provide: LAMAD_STORAGE_CLIENT, useValue: { getObservationStream } },
      ],
    });
    fixture = TestBed.createComponent(AttentionFlowComponent);
    fixture.detectChanges();
  }

  beforeEach(() => {
    getObservationStream = vi.fn(() => of({ entries: ENTRIES }));
  });

  it('lists each thing opened once, latest first, by name and never by id', () => {
    open();
    expect(rows().map(row => row.querySelector('a')?.getAttribute('href'))).toEqual([
      '/epr/concept-care',
      '/epr/concept-trust',
    ]);
    expect(rows()[0].textContent).toContain('Something whose name has not arrived');
    expect(rows()[1].textContent).toContain('What trust is');
    expect(page().textContent).not.toContain('concept-');
  });

  it('asks a visitor to sign in', () => {
    getObservationStream.mockReturnValue(of(null));
    open();
    expect(panel()?.getAttribute('state')).toBe('not-permitted');
    expect(panel()?.querySelector('a')?.getAttribute('href')).toContain('/identity/login');
  });

  it('never reads a failed answer as an empty history', () => {
    getObservationStream.mockReturnValue(throwError(() => new Error('offline')));
    open();
    expect(panel()?.getAttribute('state')).toBe('could-not-load');

    getObservationStream.mockReturnValue(of({ entries: [] }));
    panel()!.dispatchEvent(new Event('retry'));
    fixture.detectChanges();
    expect(panel()?.getAttribute('state')).toBe('empty');
  });
});
