import { signal } from '@angular/core';
import { ComponentFixture, TestBed } from '@angular/core/testing';

import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';

import { OpinionClusterComponent } from './opinion-cluster.component';

import type { SensemakingResultView } from '@elohim/storage-client/generated';

const statement = (id: string, text: string) => ({ id, text });

const RESULT = {
  clusters: [
    { id: 'c-a', memberCount: 2, characteristicStatements: [statement('s1', 'Gates stay open')] },
    { id: 'c-b', memberCount: 1, characteristicStatements: [] },
  ],
  bridgingStatements: [],
  divisiveStatements: [],
  statementMetrics: [],
  participantPositions: [
    { humanId: 'human-eve', x: -3, y: 1, clusterId: 'c-a' },
    { humanId: 'human-adam', x: -2.5, y: 0.5, clusterId: 'c-a' },
    { humanId: 'human-gertrude', x: 4, y: -2, clusterId: 'c-b' },
  ],
  totalParticipants: 3,
  totalStatements: 5,
} as unknown as SensemakingResultView;

describe('OpinionClusterComponent', () => {
  let fixture: ComponentFixture<OpinionClusterComponent>;
  const humanId = signal<string | null>(null);

  const words = (): string => fixture.nativeElement.textContent.replace(/\s+/g, ' ');
  const dots = (): Element[] => [...fixture.nativeElement.querySelectorAll('svg g')];

  beforeEach(() => {
    humanId.set(null);
    TestBed.configureTestingModule({
      imports: [OpinionClusterComponent],
      providers: [{ provide: SignedInPersonService, useValue: { humanId } }],
    });
    fixture = TestBed.createComponent(OpinionClusterComponent);
    fixture.componentRef.setInput('result', RESULT);
    fixture.detectChanges();
  });

  it('draws one dot for each person, marked with their group, inside the frame', () => {
    expect(dots().map(dot => dot.textContent?.trim())).toEqual(['1', '1', '2']);
    for (const dot of dots()) {
      const [x, y] = dot
        .getAttribute('transform')!
        .match(/[\d.]+/g)!
        .map(Number);
      expect(x).toBeGreaterThan(0);
      expect(x).toBeLessThan(360);
      expect(y).toBeGreaterThan(0);
      expect(y).toBeLessThan(240);
    }
  });

  it('says the same in words, without anyone’s id', () => {
    expect(fixture.nativeElement.querySelector('svg').getAttribute('aria-label')).toBe(
      'A map of 3 people: group 1 has 2 people, group 2 has 1 person.'
    );
    expect(words()).toContain('Group 1 (2 people) agrees that “Gates stay open”');
    expect(fixture.nativeElement.innerHTML).not.toContain('human-eve');
  });

  it('shows a signed-in person where they stand, and a visitor no such claim', () => {
    expect(words()).not.toContain('You are');

    humanId.set('human-adam');
    fixture.detectChanges();
    expect(dots()[1].textContent).toContain('You');
    expect(words()).toContain('You are in group 1.');
  });

  it('puts people who answered alike closer together than people who did not', () => {
    const [eve, adam, gertrude] = dots().map(
      dot =>
        dot
          .getAttribute('transform')!
          .match(/[\d.]+/g)!
          .map(Number) as [number, number]
    );
    const apart = (a: [number, number], b: [number, number]) =>
      Math.hypot(a[0] - b[0], a[1] - b[1]);
    expect(apart(eve, adam)).toBeLessThan(apart(eve, gertrude));
  });

  it('tells a person on the map that they are in no group yet', () => {
    fixture.componentRef.setInput('result', {
      ...RESULT,
      clusters: [],
      participantPositions: [{ humanId: 'human-adam', x: 0, y: 0, clusterId: '' }],
    });
    humanId.set('human-adam');
    fixture.detectChanges();

    expect(dots()[0].getAttribute('transform')).toBe('translate(180 120)');
    expect(words()).toContain('You are on the map, and not in a group yet.');
  });
});
