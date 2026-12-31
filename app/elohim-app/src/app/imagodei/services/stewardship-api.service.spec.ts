import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';

import { SignedInPersonService } from '../../elohim/services/signed-in-person.service';

import { StewardshipApiService } from './stewardship-api.service';

describe('StewardshipApiService', () => {
  let service: StewardshipApiService;
  let http: HttpTestingController;

  beforeEach(() => {
    TestBed.configureTestingModule({
      providers: [
        provideHttpClient(),
        provideHttpClientTesting(),
        { provide: SignedInPersonService, useValue: { humanId: signal('human-adam') } },
      ],
    });
    service = TestBed.inject(StewardshipApiService);
    http = TestBed.inject(HttpTestingController);
  });

  afterEach(() => http.verify());

  it('names the signed-in person where the server requires it', async () => {
    const asked = [service.getMyPolicy(), service.getMyPolicyChain(), service.checkTimeAccess()];

    for (const path of ['policy', 'policies/me/chain', 'access/time']) {
      http.expectOne(`/api/v1/stewardship/${path}?agentId=human-adam`).flush({});
    }
    await Promise.all(asked);
  });

  it('does not say someone is not looked after when that could not be read', async () => {
    const grant = service.getGrantForSubject('human-eve');
    http
      .expectOne('/api/v1/stewardship/subjects')
      .flush({}, { status: 404, statusText: 'Not Found' });

    await expect(grant).rejects.toMatchObject({ status: 404 });
  });
});
