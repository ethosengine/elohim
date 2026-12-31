/**
 * What this service sends, held against what the node reads. The node ignores a query
 * name it does not know and answers with every record, and an address it does not have
 * is a plain "not found", so nothing else would say that the two had drifted apart.
 */
import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';

import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';

import { PresenceApiService } from './presence-api.service';

// gate-reads: elohim/elohim-storage/src/api/presence.rs
// gate-reads: elohim/elohim-storage/src/db/contributor_presences.rs
const NODE = Object.values(
  import.meta.glob(
    [
      '../../../../../../elohim/elohim-storage/src/api/presence.rs',
      '../../../../../../elohim/elohim-storage/src/db/contributor_presences.rs',
    ],
    { query: '?raw', import: 'default', eager: true }
  ) as Record<string, string>
).join('\n');

/** The fields of one of the node's request structs, as they are written on the wire. */
function fieldsOf(struct: string): string[] {
  const body = new RegExp(`struct ${struct} \\{([^}]*)\\}`).exec(NODE)?.[1] ?? '';
  return [...body.matchAll(/^\s*pub (\w+):/gm)].map(([, name]) =>
    name.replace(/_(\w)/g, (_, letter: string) => letter.toUpperCase())
  );
}

const POST_ACTIONS = [...NODE.matchAll(/&Method::POST, Some\("([\w-]+)"\)/g)].map(m => m[1]);

describe('PresenceApiService', () => {
  let service: PresenceApiService;
  let http: HttpTestingController;

  beforeEach(() => {
    TestBed.configureTestingModule({
      providers: [
        provideHttpClient(),
        provideHttpClientTesting(),
        { provide: SignedInPersonService, useValue: { require: () => ({ humanId: 'human-me' }) } },
      ],
    });
    service = TestBed.inject(PresenceApiService);
    http = TestBed.inject(HttpTestingController);
  });

  afterEach(() => http.verify());

  const sent = () => http.expectOne(() => true);

  it.each([
    {
      does: 'looks after someone',
      call: async () => service.beginStewardship('p1'),
      struct: 'BeginStewardshipRequest',
      body: { stewardAgentId: 'human-me' },
    },
    {
      does: 'says "this is me"',
      call: async () =>
        service.initiateClaim({ presenceId: 'p1', verificationMethod: 'email', claimEvidence: {} }),
      struct: 'InitiateClaimRequest',
      body: { claimingAgentId: 'human-me', verificationMethod: 'email', claimEvidence: {} },
    },
    {
      does: 'confirms a claim',
      call: async () => service.verifyClaim('p1'),
      struct: null,
      body: {},
    },
  ])('$does at an address the node answers, in fields it reads', async ({ call, struct, body }) => {
    const answer = call();
    const waiting = sent();
    const { request } = waiting;
    const [, action] = /^\/api\/v1\/presence\/p1\/([\w-]+)$/.exec(request.url) ?? [];

    expect(request.method).toBe('POST');
    expect(POST_ACTIONS).toContain(action);
    expect(request.body).toEqual(body);
    if (struct) expect(fieldsOf(struct)).toEqual(expect.arrayContaining(Object.keys(body)));

    waiting.flush({ id: 'p1' });
    expect(await answer).toEqual({ id: 'p1' });
  });

  it.each([
    { ask: async () => service.getPresencesByState('claimed'), want: ['presenceState', 'claimed'] },
    { ask: async () => service.getMyStewardedPresences(), want: ['stewardId', 'human-me'] },
  ])('narrows a list by $want.0, a name the node knows', async ({ ask, want: [name, value] }) => {
    const answer = ask();
    const request = sent();

    expect(request.request.url).toBe('/api/v1/presence');
    expect(request.request.params.keys()).toEqual([name]);
    expect(request.request.params.get(name)).toBe(value);
    expect(fieldsOf('ContributorPresenceQuery')).toContain(name);

    request.flush([{ id: 'p1' }]);
    expect(await answer).toEqual([{ id: 'p1' }]);
  });

  it.each([
    async () => service.getPresencesByState('unclaimed'),
    async () => service.getMyStewardedPresences(),
    async () => service.getPresenceById('p1'),
  ])('passes on a read that failed, never as an empty answer', async ask => {
    const answer = ask();
    sent().flush('', { status: 500, statusText: 'Server Error' });
    await expect(answer).rejects.toMatchObject({ status: 500 });
  });

  it('answers null for a record the node does not have', async () => {
    const answer = service.getPresenceById('p1');
    sent().flush('', { status: 404, statusText: 'Not Found' });
    expect(await answer).toBeNull();
  });
});
