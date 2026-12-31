import { signal } from '@angular/core';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';
import { GovernanceApiService } from '@elohim/service';
import { vi } from 'vitest';

import { FileChallengeComponent } from './file-challenge.component';

const WHAT_I_SAW = 'The harvest table counts the north field twice. '.repeat(3).trim();

describe('FileChallengeComponent', () => {
  let fixture: ComponentFixture<FileChallengeComponent>;
  let fileChallenge: ReturnType<typeof vi.fn>;
  const humanId = signal<string | null>(null);

  async function settle(): Promise<void> {
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();
  }

  const find = (selector: string): any => fixture.nativeElement.querySelector(selector);

  async function fillAndFile(): Promise<void> {
    const choose = (name: string): void => {
      const select = find(`select[name="${name}"]`);
      select.selectedIndex = 1;
      select.dispatchEvent(new Event('change'));
    };
    choose('grounds');
    choose('standingBasis');
    find('textarea').value = WHAT_I_SAW;
    find('textarea').dispatchEvent(new Event('input'));
    await settle();
    find('button[type="submit"]').click();
    await settle();
  }

  beforeEach(async () => {
    humanId.set('human-adam');
    fileChallenge = vi.fn().mockResolvedValue({ id: 'c-1' });
    await TestBed.configureTestingModule({
      imports: [FileChallengeComponent],
      providers: [
        provideRouter([]),
        { provide: GovernanceApiService, useValue: { fileChallenge } },
        {
          provide: SignedInPersonService,
          useValue: { humanId, isSignedIn: () => humanId() !== null },
        },
      ],
    }).compileComponents();
    fixture = TestBed.createComponent(FileChallengeComponent);
    fixture.componentRef.setInput('entityType', 'content');
    fixture.componentRef.setInput('entityId', 'manifesto');
    await settle();
  });

  it('files a challenge under the person who wrote it', async () => {
    await fillAndFile();
    expect(fileChallenge).toHaveBeenCalledWith(
      expect.objectContaining({
        challengerId: 'human-adam',
        entityId: 'manifesto',
        evidence: WHAT_I_SAW,
      })
    );
  });

  it('says when it was not filed, and keeps the words', async () => {
    fileChallenge.mockRejectedValue(new Error('refused'));
    await fillAndFile();

    expect(find('[role="alert"]').textContent).toContain('Your challenge was not filed');
    expect(find('textarea').value).toBe(WHAT_I_SAW);
  });

  it('offers a signed-out person a way to sign in, and no form', async () => {
    humanId.set(null);
    await settle();

    expect(find('form')).toBeNull();
    expect(find('[data-testid="sign-in-step"]')).not.toBeNull();
  });
});
