import { signal } from '@angular/core';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';
import { GovernanceApiService } from '@elohim/service';
import { vi } from 'vitest';

import { ContributeStatementComponent } from './contribute-statement.component';

describe('ContributeStatementComponent', () => {
  let fixture: ComponentFixture<ContributeStatementComponent>;
  let governanceApi: Record<string, ReturnType<typeof vi.fn>>;
  const humanId = signal<string | null>(null);

  async function settle(): Promise<void> {
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();
  }

  const find = (testid: string): any =>
    fixture.nativeElement.querySelector(`[data-testid="${testid}"]`);

  beforeEach(async () => {
    humanId.set('human-adam');
    governanceApi = {
      getStatements: vi.fn().mockResolvedValue([
        { id: 's1', humanId: 'human-eve', text: 'Gates stay open' },
        { id: 's2', humanId: 'human-eve', text: 'Water at dawn' },
      ]),
      getStatementVotes: vi.fn().mockResolvedValue([]),
      voteOnStatement: vi.fn().mockResolvedValue({}),
      submitStatement: vi.fn(),
    };
    await TestBed.configureTestingModule({
      imports: [ContributeStatementComponent],
      providers: [
        provideRouter([]),
        { provide: GovernanceApiService, useValue: governanceApi },
        {
          provide: SignedInPersonService,
          useValue: { humanId, isSignedIn: () => humanId() !== null },
        },
      ],
    }).compileComponents();
    fixture = TestBed.createComponent(ContributeStatementComponent);
    fixture.componentRef.setInput('entityType', 'content');
    fixture.componentRef.setInput('entityId', 'manifesto');
  });

  it('moves on once an answer is kept, under the person who gave it', async () => {
    await settle();
    expect(find('statement-card').textContent).toContain('Gates stay open');

    find('vote-agree').click();
    await settle();
    expect(governanceApi['voteOnStatement']).toHaveBeenCalledWith('s1', {
      humanId: 'human-adam',
      vote: 'agree',
    });
    expect(find('statement-card').textContent).toContain('Water at dawn');
  });

  it('stays on the statement when the answer was not kept, and says so', async () => {
    governanceApi['voteOnStatement'].mockRejectedValue(new Error('refused'));
    await settle();
    find('vote-agree').click();
    await settle();

    expect(find('statement-card').textContent).toContain('Gates stay open');
    expect(find('not-saved')).not.toBeNull();
  });

  it('does not ask again what the person has already answered', async () => {
    governanceApi['getStatementVotes'].mockResolvedValue([
      { statementId: 's1', humanId: 'human-adam', vote: 'pass' },
    ]);
    await settle();
    expect(find('statement-card').textContent).toContain('Water at dawn');
  });

  it('lets a signed-out person read, and offers a way to sign in in place of answers', async () => {
    humanId.set(null);
    await settle();

    expect(find('contribute-read').textContent).toContain('Water at dawn');
    expect(find('vote-agree')).toBeNull();
    expect(find('sign-in-step')).not.toBeNull();
  });
});
