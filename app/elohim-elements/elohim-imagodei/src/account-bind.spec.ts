import { expect } from '@open-wc/testing';

import { parseAccountBindChallenge, returnFragment, signAccountBind } from './account-bind.js';

const nonce = 'ab'.repeat(32);
const text = [
  'elohim:doorway-account-bind:v1',
  'audience=doorway.example',
  'identifier=person@example.org',
  'human=human-1',
  'from=uhCAk-old',
  `nonce=${nonce}`,
  'expires=2026-10-16T20:15:00Z',
].join('\n');
const now = () => Date.parse('2026-10-16T20:14:00Z');

describe('account-bind challenge', () => {
  it('parses the exact fields with an injected clock', () => {
    expect(parseAccountBindChallenge(text, now)).to.deep.equal({
      audience: 'doorway.example',
      identifier: 'person@example.org',
      human: 'human-1',
      from: 'uhCAk-old',
      nonce,
      expires: '2026-10-16T20:15:00Z',
    });
  });

  for (const [name, challenge] of [
    ['wrong order', text.replace('human=human-1\nfrom=uhCAk-old', 'from=uhCAk-old\nhuman=human-1')],
    ['extra line', text + '\n'],
    ['bad nonce', text.replace(nonce, 'AB'.repeat(32))],
    ['short nonce', text.replace(nonce, 'ab')],
    ['CR', text.replace(/\n/g, '\r\n')],
    ['oversize bytes', text.replace('human-1', 'é'.repeat(512))],
    ['wrong purpose', text.replace(':v1', ':v2')],
    ['empty field', text.replace('human=human-1', 'human=')],
    ['bad calendar date', text.replace('2026-10-16', '2026-02-30')],
    ['fractional seconds', text.replace('20:15:00Z', '20:15:00.000Z')],
    ['offset', text.replace('20:15:00Z', '20:15:00+00:00')],
  ] as const) {
    it(`refuses ${name}`, () => {
      expect(parseAccountBindChallenge(challenge, now)).to.deep.equal({
        refused: 'NOT_A_BIND_CHALLENGE',
      });
    });
  }

  it('refuses expired challenges including the exact expiry', () => {
    for (const date of ['2026-10-16T20:15:00Z', '2026-10-16T20:16:00Z']) {
      expect(parseAccountBindChallenge(text, () => Date.parse(date))).to.deep.equal({
        refused: 'CHALLENGE_EXPIRED',
      });
    }
  });
});

describe('account-bind return fragment', () => {
  it('encodes the key and converts standard base64 to unpadded base64url', () => {
    const fragment = returnFragment({
      challengeId: nonce,
      agentPubKey: 'uhCAk+/?',
      signature: '+/8=',
    });
    expect(fragment.startsWith('#challengeId=')).to.equal(true);
    expect(Object.fromEntries(new URLSearchParams(fragment.slice(1)))).to.deep.equal({
      challengeId: nonce,
      agentPubKey: 'uhCAk+/?',
      signature: '-_8',
    });
  });

  it('returns only the refusal', () => {
    expect(returnFragment({ refused: 'DECLINED' })).to.equal('#refused=DECLINED');
  });
});

describe('account-bind signing', () => {
  it('posts unchanged text through the same-origin transport and invokes its prover', async () => {
    const sent: { url: string; init?: RequestInit }[] = [];
    let proved = 0;
    const answer = await signAccountBind(
      {
        fetch: async (url, init) => {
          sent.push({ url: String(url), init });
          return new Response(JSON.stringify({ agentPubKey: 'key', signature: '+/8=' }));
        },
        prove: async () => {
          proved += 1;
          return null;
        },
      },
      text
    );
    expect(answer).to.deep.equal({ ok: true, body: { agentPubKey: 'key', signature: '+/8=' } });
    expect(proved).to.equal(1);
    expect(sent).to.have.lengthOf(1);
    expect(sent[0]!.url).to.equal('/api/v1/identity/account-bind/sign');
    expect(sent[0]!.init).to.include({
      method: 'POST',
      credentials: 'same-origin',
      body: JSON.stringify({ challenge: text }),
    });
  });

  it('preserves the node refusal code', async () => {
    const body = { error: 'Bind your session first', code: 'SESSION_NOT_BOUND' };
    const fetch = async () => new Response(JSON.stringify(body), { status: 403 });
    expect(await signAccountBind({ fetch }, text)).to.deep.equal({ ok: false, status: 403, body });
  });
});
