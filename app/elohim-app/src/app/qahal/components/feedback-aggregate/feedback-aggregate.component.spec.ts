import { ComponentFixture, TestBed } from '@angular/core/testing';

import { GovernanceApiService } from '@elohim/service';
import { vi } from 'vitest';

import { FeedbackAggregateComponent } from './feedback-aggregate.component';

describe('FeedbackAggregateComponent', () => {
  let fixture: ComponentFixture<FeedbackAggregateComponent>;
  let getSignalAggregate: ReturnType<typeof vi.fn>;

  async function wordsFor(aggregate: object): Promise<string> {
    getSignalAggregate.mockResolvedValue(aggregate);
    return words();
  }

  async function words(): Promise<string> {
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();
    return fixture.nativeElement.textContent.replace(/\s+/g, ' ').trim();
  }

  beforeEach(async () => {
    getSignalAggregate = vi.fn();
    await TestBed.configureTestingModule({
      imports: [FeedbackAggregateComponent],
      providers: [{ provide: GovernanceApiService, useValue: { getSignalAggregate } }],
    }).compileComponents();

    fixture = TestBed.createComponent(FeedbackAggregateComponent);
    fixture.componentRef.setInput('entityType', 'content');
    fixture.componentRef.setInput('entityId', 'content-1');
  });

  // The service rejects when the numbers do not arrive. This must not become an
  // unhandled rejection, and must not read as nobody having responded.
  it('should leave the aggregate null when the load rejects', async () => {
    getSignalAggregate.mockRejectedValue(new Error('aggregate unavailable'));

    expect(await words()).toBe('');
    expect(getSignalAggregate).toHaveBeenCalledWith('content', 'content-1');
  });

  it('says nobody has responded, and finds no disagreement among nobody', async () => {
    const shown = await wordsFor({
      totalSignals: 0,
      uniqueParticipants: 0,
      byValue: {},
      consensusStrength: 0,
    });
    expect(shown).toBe('No one has responded yet.');
  });

  it('says what people said in words, and compares them only when there are two', async () => {
    const shown = await wordsFor({
      totalSignals: 1,
      uniqueParticipants: 1,
      byValue: { 'usefulness:very-useful': 1 },
      consensusStrength: 1,
    });
    expect(shown).toContain('1 person has responded.');
    expect(shown).toContain('Very useful');
    expect(shown).not.toContain('agree');
  });
});
