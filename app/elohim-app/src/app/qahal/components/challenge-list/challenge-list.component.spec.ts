import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { ActivatedRoute, convertToParamMap, provideRouter } from '@angular/router';

import { of } from 'rxjs';

import { GovernanceApiService } from '@elohim/service';
import { vi } from 'vitest';

import { ChallengeListComponent } from './challenge-list.component';

describe('ChallengeListComponent', () => {
  let fixture: ComponentFixture<ChallengeListComponent>;
  let getChallengesForEntity: ReturnType<typeof vi.fn>;

  function mount(address: Record<string, string>): void {
    getChallengesForEntity = vi.fn().mockResolvedValue([]);
    TestBed.configureTestingModule({
      imports: [ChallengeListComponent],
      providers: [
        provideHttpClient(),
        provideHttpClientTesting(),
        provideRouter([]),
        { provide: GovernanceApiService, useValue: { getChallengesForEntity } },
        { provide: ActivatedRoute, useValue: { queryParamMap: of(convertToParamMap(address)) } },
      ],
    });
    fixture = TestBed.createComponent(ChallengeListComponent);
  }

  async function words(): Promise<string> {
    for (let turn = 0; turn < 2; turn++) {
      fixture.detectChanges();
      await fixture.whenStable();
    }
    fixture.detectChanges();
    return fixture.nativeElement.textContent.replace(/\s+/g, ' ');
  }

  // There is no list of every challenge to ask for, so an empty answer would be invented.
  it('says where to start when the address names nothing, and does not claim there are none', async () => {
    mount({});
    expect(await words()).toContain('Start from the thing you want to question');
    expect(await words()).not.toContain('Nobody has challenged');
    expect(getChallengesForEntity).not.toHaveBeenCalled();
  });

  it('says what was questioned in words, and what it is about by its title', async () => {
    mount({ entityType: 'content', entityId: 'manifesto' });
    getChallengesForEntity.mockResolvedValue([
      {
        id: 'c-1',
        entityType: 'content',
        entityId: 'manifesto',
        groundsPrimary: 'factual-error',
        state: 'pending',
        createdAt: '2026-01-01T00:00:00Z',
      },
    ]);
    fixture.detectChanges();
    TestBed.inject(HttpTestingController)
      .expectOne('/db/content/manifesto')
      .flush({ title: 'The Manifesto' });

    expect(await words()).toContain('What people have questioned about “The Manifesto”');
    expect(await words()).not.toContain('factual-error');
    expect(fixture.nativeElement.querySelector('article a').getAttribute('href')).toContain('c-1');
  });

  it('does not call a failed request an empty list', async () => {
    mount({ entityType: 'content', entityId: 'manifesto' });
    getChallengesForEntity.mockRejectedValue(new Error('unavailable'));

    expect(await words()).toContain("We couldn't load the challenges");
  });
});
