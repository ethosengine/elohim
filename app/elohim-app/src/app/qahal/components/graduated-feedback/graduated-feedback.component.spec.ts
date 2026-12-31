import { signal } from '@angular/core';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import { GovernanceSignalService } from '@app/elohim/services/governance-signal.service';
import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';
import { GovernanceApiService } from '@elohim/service';
import { vi } from 'vitest';

import { GraduatedFeedbackComponent } from './graduated-feedback.component';

/** One answer as the node holds it. */
const kept = (humanId: string, signalValue: string, createdAt: string) => ({
  humanId,
  signalValue,
  signalType: 'graduated',
  createdAt,
});

describe('GraduatedFeedbackComponent', () => {
  let fixture: ComponentFixture<GraduatedFeedbackComponent>;
  let governanceApi: Record<string, ReturnType<typeof vi.fn>>;
  const humanId = signal<string | null>(null);

  async function settle(): Promise<void> {
    for (let turn = 0; turn < 3; turn++) {
      fixture.detectChanges();
      await fixture.whenStable();
      await fixture.nativeElement.querySelector('elohim-graduated-feedback')?.updateComplete;
    }
  }

  const words = (): string => fixture.nativeElement.textContent.replace(/\s+/g, ' ');
  const inScale = (selector: string): HTMLElement =>
    fixture.nativeElement
      .querySelector('elohim-graduated-feedback')
      .shadowRoot.querySelector(selector);
  const submitButton = (): HTMLButtonElement =>
    inScale('[data-testid="submit-feedback-btn"]') as HTMLButtonElement;

  async function answer(): Promise<void> {
    inScale('[role="radio"]:last-of-type').click();
    await settle();
    submitButton().click();
    await settle();
  }

  beforeEach(async () => {
    localStorage.clear();
    humanId.set('human-adam');
    governanceApi = {
      getSignals: vi.fn().mockResolvedValue([]),
      recordSignal: vi.fn().mockResolvedValue(undefined),
      postParticipation: vi.fn().mockResolvedValue(undefined),
    };
    await TestBed.configureTestingModule({
      imports: [GraduatedFeedbackComponent],
      providers: [
        provideRouter([]),
        { provide: GovernanceApiService, useValue: governanceApi },
        {
          provide: SignedInPersonService,
          useValue: { humanId, isSignedIn: () => humanId() !== null },
        },
      ],
    }).compileComponents();
    fixture = TestBed.createComponent(GraduatedFeedbackComponent);
    fixture.componentRef.setInput('entityId', 'garden-club');
  });

  it('keeps the answer under the signed-in person', async () => {
    await settle();
    await answer();

    expect(governanceApi['recordSignal']).toHaveBeenCalledWith(
      expect.objectContaining({
        humanId: 'human-adam',
        entityId: 'garden-club',
        signalType: 'graduated',
        signalValue: 'usefulness:transformative',
      })
    );
    expect(words()).toContain('Your answer is kept');
  });

  it('does not call an answer given when the node did not keep it', async () => {
    governanceApi['recordSignal'].mockRejectedValue(new Error('refused'));
    await settle();
    await answer();

    expect(words()).toContain('That was not saved');
    expect(submitButton().textContent).toContain('Submit');
    expect(governanceApi['postParticipation']).not.toHaveBeenCalled();
  });

  it('offers a signed-out person a way to sign in, and no scale', async () => {
    humanId.set(null);
    await settle();

    expect(fixture.nativeElement.querySelector('elohim-graduated-feedback')).toBeNull();
    expect(fixture.nativeElement.querySelector('[data-testid="sign-in-step"]')).not.toBeNull();
  });

  it('takes a block only with a reason, sends it as a block, and keeps the reason here', async () => {
    const onThisDevice = vi.spyOn(
      TestBed.inject(GovernanceSignalService),
      'recordGraduatedFeedback'
    );
    fixture.componentRef.setInput('entityType', 'proposal');
    fixture.componentRef.setInput('context', 'proposal');
    await settle();
    inScale('[data-testid="position-block"]').click();
    await settle();
    expect(submitButton().disabled).toBe(true);

    const reason = inScale('[data-testid="reasoning-textarea"]') as HTMLTextAreaElement;
    reason.value = 'It shuts people out';
    reason.dispatchEvent(new Event('input'));
    await settle();
    submitButton().click();
    await settle();

    expect(governanceApi['postParticipation']).toHaveBeenCalledWith(
      expect.objectContaining({ entityType: 'proposal', participationType: 'block' })
    );
    expect(governanceApi['recordSignal']).toHaveBeenCalledWith(
      expect.objectContaining({ signalValue: 'proposal:block' })
    );
    expect(JSON.stringify(governanceApi['recordSignal'].mock.calls)).not.toContain('shuts');
    expect(onThisDevice).toHaveBeenCalledWith(
      'garden-club',
      expect.objectContaining({ reasoning: 'It shuts people out' })
    );
  });

  it('counts each person once, by their newest answer to this question', async () => {
    governanceApi['getSignals'].mockResolvedValue([
      kept('human-eve', 'usefulness:very-useful', '2026-02-02T00:00:00Z'),
      kept('human-eve', 'usefulness:not-useful', '2026-01-01T00:00:00Z'),
      kept('human-ben', 'usefulness:useful', '2026-01-01T00:00:00Z'),
      kept('human-ben', 'clarity:confusing', '2026-03-03T00:00:00Z'),
    ]);
    await settle();

    expect(inScale('.aggregate-header').textContent).toContain('2 responses');
    const bar = inScale('[part="distribution-bar"]');
    expect(Array.from(bar.children).map(part => part.getAttribute('title'))).toEqual([
      'Useful: 50%',
      'Very Useful: 50%',
    ]);
  });

  it('knows a person who answered before, and offers to change the answer', async () => {
    governanceApi['getSignals'].mockResolvedValue([
      kept('human-adam', 'usefulness:useful', '2026-01-01T00:00:00Z'),
    ]);
    await settle();
    inScale('[role="radio"]:last-of-type').click();
    await settle();

    expect(submitButton().textContent).toContain('Update Feedback');
  });
});
