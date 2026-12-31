import { signal } from '@angular/core';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import { GovernanceSignalService } from '@app/elohim/services/governance-signal.service';
import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';
import { GovernanceApiService } from '@elohim/service';
import { vi } from 'vitest';

import { ReactionBarComponent } from './reaction-bar.component';

/** One reaction as the node holds it. */
const kept = (humanId: string, signalValue: string) => ({
  humanId,
  signalValue,
  signalType: 'reaction',
});

describe('ReactionBarComponent', () => {
  let fixture: ComponentFixture<ReactionBarComponent>;
  let governanceApi: Record<string, ReturnType<typeof vi.fn>>;
  let mediationNoted: ReturnType<typeof vi.spyOn>;
  const humanId = signal<string | null>(null);

  async function settle(): Promise<void> {
    for (let turn = 0; turn < 3; turn++) {
      fixture.detectChanges();
      await fixture.whenStable();
      await fixture.nativeElement.querySelector('elohim-reaction-bar')?.updateComplete;
    }
  }

  const words = (): string => fixture.nativeElement.textContent.replace(/\s+/g, ' ');
  const reaction = (type: string): HTMLButtonElement =>
    fixture.nativeElement
      .querySelector('elohim-reaction-bar')
      .shadowRoot.querySelector(`[data-testid="reaction-${type}"]`);

  const inDialog = (id: string): HTMLButtonElement =>
    fixture.nativeElement
      .querySelector('elohim-reaction-bar')
      .shadowRoot.querySelector(`[data-testid="mediation-${id}"]`);

  async function mount(contentType = 'learning-content'): Promise<void> {
    fixture = TestBed.createComponent(ReactionBarComponent);
    fixture.componentRef.setInput('contentType', contentType);
    fixture.componentRef.setInput('entityType', 'collective');
    fixture.componentRef.setInput('entityId', 'garden-club');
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
      imports: [ReactionBarComponent],
      providers: [
        provideRouter([]),
        { provide: GovernanceApiService, useValue: governanceApi },
        {
          provide: SignedInPersonService,
          useValue: { humanId, isSignedIn: () => humanId() !== null },
        },
      ],
    }).compileComponents();
    mediationNoted = vi.spyOn(TestBed.inject(GovernanceSignalService), 'recordMediationProceed');
  });

  it('keeps a reaction under the signed-in person, about the thing on the page', async () => {
    await mount();
    governanceApi['getSignals'].mockResolvedValue([kept('human-adam', 'moved')]);
    reaction('moved').click();
    await settle();

    expect(governanceApi['recordSignal']).toHaveBeenCalledWith(
      expect.objectContaining({
        humanId: 'human-adam',
        entityType: 'collective',
        entityId: 'garden-club',
        signalValue: 'moved',
      })
    );
    expect(reaction('moved').getAttribute('aria-pressed')).toBe('true');
  });

  it('shows a kept reaction as yours even when the list cannot be read again', async () => {
    await mount();
    governanceApi['getSignals'].mockRejectedValue(new Error('down'));
    reaction('moved').click();
    await settle();

    expect(words()).toContain('Your reaction is kept');
    expect(reaction('moved').getAttribute('aria-pressed')).toBe('true');
  });

  it('does not show a reaction as yours when the node did not keep it', async () => {
    governanceApi['recordSignal'].mockRejectedValue(new Error('refused'));
    await mount();
    reaction('moved').click();
    await settle();

    expect(reaction('moved').getAttribute('aria-pressed')).toBe('false');
    expect(words()).toContain('That was not saved');
    expect(governanceApi['postParticipation']).not.toHaveBeenCalled();
  });

  it('offers a signed-out person a way to sign in, and no reactions', async () => {
    humanId.set(null);
    await mount();

    expect(fixture.nativeElement.querySelector('elohim-reaction-bar')).toBeNull();
    expect(fixture.nativeElement.querySelector('[data-testid="sign-in-step"]')).not.toBeNull();
  });

  it('counts people, not presses', async () => {
    governanceApi['getSignals'].mockResolvedValue([
      kept('human-eve', 'hopeful'),
      kept('human-eve', 'hopeful'),
      kept('human-adam', 'hopeful'),
    ]);
    await mount();

    expect(reaction('hopeful').querySelector('[part="count"]')?.textContent).toContain('2');
    expect(reaction('hopeful').getAttribute('aria-pressed')).toBe('true');
  });

  it('says a reaction cannot be taken back yet, and sends nothing', async () => {
    governanceApi['getSignals'].mockResolvedValue([kept('human-adam', 'moved')]);
    await mount();
    reaction('moved').click();
    await settle();

    expect(words()).toContain('cannot be taken back yet');
    expect(governanceApi['recordSignal']).not.toHaveBeenCalled();
  });

  describe('when a reaction can hurt', () => {
    const dialog = HTMLDialogElement.prototype;
    const { showModal, close } = dialog;

    // jsdom draws a dialog and has no way to open one.
    beforeEach(() => {
      dialog.showModal = function () {
        this.open = true;
      };
      dialog.close = function () {
        this.open = false;
      };
    });

    afterEach(() => Object.assign(dialog, { showModal, close }));

    it('asks a person to think again before a hurtful reaction, and sends nothing yet', async () => {
      await mount('personal-testimony');
      reaction('uncomfortable').click();
      await settle();

      expect(inDialog('dialog').textContent).toContain('A moment of reflection');
      expect(governanceApi['recordSignal']).not.toHaveBeenCalled();
    });

    it('keeps a hurtful reaction on this device when the person goes ahead, and says so', async () => {
      await mount('personal-testimony');
      reaction('uncomfortable').click();
      await settle();
      inDialog('proceed-btn').click();
      await settle();

      expect(governanceApi['recordSignal']).not.toHaveBeenCalled();
      expect(words()).toContain('Nobody else sees it');
      expect(mediationNoted).toHaveBeenCalledWith(
        expect.objectContaining({
          userId: 'human-adam',
          contentId: 'garden-club',
          reactionType: 'uncomfortable',
          proceededAnyway: true,
        })
      );
    });

    it('sends the kinder reaction when the person chooses it instead', async () => {
      await mount('personal-testimony');
      reaction('challenged').click();
      await settle();
      inDialog('alt-moved').click();
      await settle();

      expect(governanceApi['recordSignal']).toHaveBeenCalledTimes(1);
      expect(governanceApi['recordSignal']).toHaveBeenCalledWith(
        expect.objectContaining({ signalValue: 'moved' })
      );
      expect(mediationNoted).toHaveBeenCalledWith(
        expect.objectContaining({ proceededAnyway: false, alternativeChosen: 'moved' })
      );
    });
  });
});
