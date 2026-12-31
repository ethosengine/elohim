import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { signal } from '@angular/core';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';

import { ProxyVoteListComponent } from './proxy-vote-list.component';

describe('ProxyVoteListComponent', () => {
  let fixture: ComponentFixture<ProxyVoteListComponent>;
  const isSignedIn = signal(true);

  beforeEach(() => {
    TestBed.configureTestingModule({
      imports: [ProxyVoteListComponent],
      providers: [
        provideHttpClient(),
        provideHttpClientTesting(),
        provideRouter([]),
        { provide: SignedInPersonService, useValue: { isSignedIn } },
      ],
    });
    fixture = TestBed.createComponent(ProxyVoteListComponent);
  });

  // No request can list one person's votes, so "none" would be a claim nobody checked.
  it('says it cannot tell whether an agent voted for you, and asks for nobody’s votes', () => {
    isSignedIn.set(true);
    fixture.detectChanges();

    expect(fixture.nativeElement.textContent).toContain('This page is not built yet');
    expect(fixture.nativeElement.textContent).toContain('we cannot tell you whether there are any');
    TestBed.inject(HttpTestingController).verify();
  });

  it('offers a signed-out person a way to sign in', () => {
    isSignedIn.set(false);
    fixture.detectChanges();
    expect(fixture.nativeElement.querySelector('[data-testid="sign-in-step"]')).not.toBeNull();
  });
});
