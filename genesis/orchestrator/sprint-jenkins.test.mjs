import assert from 'node:assert/strict';
import test from 'node:test';
import { waitJenkins } from './sprint-jenkins.mjs';

const job = 'elohim-orchestrator/dev';
const path = 'https://jenkins.ethosengine.com/job/elohim-orchestrator/job/dev';
const buildUrl = path + '/17/api/json?tree=number,building,result';
const done = { number: 17, building: false, result: 'SUCCESS' };
const running = { number: 17, building: true, result: null };

function fixture(...answers) {
  const urls = [];
  const delays = [];
  return {
    urls, delays,
    async request(url, options) {
      urls.push(url);
      assert.equal(options.method, 'GET');
      assert.equal(options.credentials, 'omit');
      assert.equal(options.headers, undefined);
      assert.equal(options.redirect, 'manual');
      assert.ok(options.signal instanceof AbortSignal);
      const answer = answers.shift();
      return answer instanceof Response ? answer : Response.json(answer);
    },
    async pause(ms) { delays.push(ms); },
  };
}

test('one named build, one anonymous read, no timer after a terminal result', async () => {
  for (const result of ['SUCCESS', 'FAILURE', 'ABORTED', 'UNSTABLE', 'NOT_BUILT']) {
    const f = fixture({ ...done, result });
    assert.deepEqual(await waitJenkins({ job, build: 17 }, f),
      { kind: 'jenkins', job, build: 17, result, summary: `${job} #17 · ${result}` });
    assert.deepEqual(f.urls, [buildUrl]);
    assert.deepEqual(f.delays, []);
  }
});

test('latest pins the current number and waits through an interim result', async () => {
  const f = fixture({ lastBuild: { number: 17 } }, { ...running, result: 'FAILURE' }, done);
  await waitJenkins({ job, build: 'latest' }, f);
  assert.deepEqual(f.urls, [path + '/api/json?tree=lastBuild[number]', buildUrl, buildUrl]);
  assert.deepEqual(f.delays, [5000]);
});

test('next tolerates a pre-start 404 and caps backoff while tracking only that build', async () => {
  const f = fixture({ nextBuildNumber: 17 }, new Response(null, { status: 404 }),
    ...Array(5).fill(running), done);
  await waitJenkins({ job, build: 'next' }, f);
  assert.deepEqual(f.urls, [path + '/api/json?tree=nextBuildNumber', ...Array(7).fill(buildUrl)]);
  assert.deepEqual(f.delays, [5000, 10000, 20000, 40000, 60000, 60000]);
  const missing = fixture({ nextBuildNumber: 17 }, running, new Response(null, { status: 404 }));
  await assert.rejects(waitJenkins({ job, build: 'next' }, missing), /404/);
});

test('invalid selectors, path traversal and URLs are refused before any network call', async () => {
  const f = fixture();
  for (const name of ['', null, '..', 'a/.', 'a//b', 'a/../b', 'https://other', 'a?b',
    '/job/name', 'a\\b', 'a%2eb', 'a#b', 'a\nb', 'name:secret@host']) {
    await assert.rejects(waitJenkins({ job: name, build: 1 }, f), /job name/);
  }
  for (const build of [-1, 0, 1.5, NaN, Infinity, null, '17/console', 'last']) {
    await assert.rejects(waitJenkins({ job, build }, f), /positive/);
  }
  assert.deepEqual(f.urls, []);
  const encoded = fixture(done);
  await waitJenkins({ job: 'folder/build/self%2Fchanges', build: 17 }, encoded);
  assert.ok(encoded.urls[0].includes('/job/folder/job/build/job/self%252Fchanges/17/'));
});

test('bad data, redirects and failures stop without leaking responses or exception details', async () => {
  for (const answer of [null, {}, { ...done, number: 18 }, { ...done, result: 'secret' },
    new Response('secret'), new Response('secret'.repeat(2000)),
    new Response('secret', { status: 302 }), new Response('secret', { status: 403 }),
    new Response('secret', { status: 404 }), new Response('secret', { status: 502 })]) {
    const f = fixture(answer);
    await assert.rejects(waitJenkins({ job, build: 17 }, f),
      error => /Jenkins/.test(error.message) && !error.message.includes('secret'));
    assert.deepEqual(f.delays, []);
  }
  await assert.rejects(waitJenkins({ job, build: 17 }, { request() { throw new Error('secret'); } }),
    { message: 'Jenkins metadata request failed' });
  await assert.rejects(waitJenkins({ job, build: 'latest' }, fixture({ lastBuild: null })), /no matching/);
});

test('shutdown interrupts both an in-flight request and a backoff without another read', async () => {
  for (const waiting of [false, true]) {
    const controller = new AbortController();
    let reads = 0;
    const result = waitJenkins({ job, build: 17, signal: controller.signal }, {
      async request(url, { signal }) {
        reads++;
        if (waiting) return Response.json(running);
        return new Promise((_, reject) => {
          signal.addEventListener('abort', () => reject(signal.reason), { once: true });
        });
      },
    });
    setImmediate(() => controller.abort());
    await assert.rejects(result, { name: 'AbortError' });
    assert.equal(reads, 1);
    await assert.rejects(waitJenkins({ job, build: 'next', signal: controller.signal }, fixture()),
      { name: 'AbortError' });
  }
});

test('only a complete recovery archive for a successful build is evidence', async () => {
  const { recovery } = await import('./sprint-jenkins.mjs');
  for (const measured of [0, 1, 2]) {
    const row = await recovery(new AbortController().signal, async url =>
      Response.json(url.endsWith('summary.json') ? { changed: 2, measured } : done));
    assert.equal(row?.build ?? null, measured === 2 ? 17 : null);
  }
});
