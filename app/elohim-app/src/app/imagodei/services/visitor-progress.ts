import type { AgentProgress } from '@elohim/service/angular/models/agent.model';

/*
 * Learning progress on this device is kept under the id of whoever made it: in
 * localStorage, and in the browser cache as well (DataLoaderService writes and
 * reads both). These are its keys.
 */
const localKey = (agentId: string, pathId = ''): string => `lamad-progress-${agentId}-${pathId}`;
const cacheKey = (agentId: string, pathId = ''): string => `progress-${agentId}-${pathId}`;
const CACHE_DB = 'elohim-cache';
const CACHE_STORE = 'metadata';

/** Not a path: the lessons finished anywhere, whichever path they were met on. */
const ALL_PATHS = '__global__';

/**
 * Make a visitor's progress the signed-in person's, and leave none of it under
 * the visitor's id for whoever uses this device next.
 *
 * Where the person already has a record for a path, theirs stands. Nothing of
 * the visitor's is removed until all of it is safely theirs, so when this
 * rejects the visitor's records are still there and it can be run again.
 *
 * @returns how many records changed hands.
 */
export async function giveVisitorProgressTo(personId: string, visitorId: string): Promise<number> {
  const cache = await openCache();
  try {
    const cached = await cachedRecords(cache, visitorId);
    const local = localRecords(visitorId);
    // The local copy is written first on every step, so it is never the older one.
    const records = new Map([...cached, ...local]);

    let given = 0;
    for (const [pathId, record] of records) {
      const own =
        localRecord(localKey(personId, pathId)) ??
        (await cachedRecord(cache, cacheKey(personId, pathId)));
      if (own && pathId !== ALL_PATHS) continue;

      const theirs: AgentProgress = own
        ? { ...own, completedContentIds: union(own, record) }
        : { ...record, agentId: personId };
      // eslint-disable-next-line no-restricted-syntax -- SSR-safe: runs only after a sign-in, in the browser
      localStorage.setItem(localKey(personId, pathId), JSON.stringify(theirs));
      given++;
    }

    await forgetCached(cache, visitorId);
    // eslint-disable-next-line no-restricted-syntax -- SSR-safe: runs only after a sign-in, in the browser
    for (const pathId of local.keys()) localStorage.removeItem(localKey(visitorId, pathId));
    return given;
  } finally {
    cache?.close();
  }
}

function union(own: AgentProgress, visitors: AgentProgress): string[] {
  return [
    ...new Set([...(own.completedContentIds ?? []), ...(visitors.completedContentIds ?? [])]),
  ];
}

function localRecords(agentId: string): Map<string, AgentProgress> {
  const prefix = localKey(agentId);
  const records = new Map<string, AgentProgress>();
  for (const key of Object.keys(localStorage)) {
    const record = key.startsWith(prefix) ? localRecord(key) : null;
    if (record) records.set(key.slice(prefix.length), record);
  }
  return records;
}

function localRecord(key: string): AgentProgress | null {
  // eslint-disable-next-line no-restricted-syntax -- SSR-safe: runs only after a sign-in, in the browser
  const stored = localStorage.getItem(key);
  try {
    return stored ? (JSON.parse(stored) as AgentProgress) : null;
  } catch {
    // Unreadable to the pages that show progress too, so it counts as none.
    return null;
  }
}

/** The cache as it stands, or null where there is none. Never creates it: that is its own service's work. */
async function openCache(): Promise<IDBDatabase | null> {
  if (!('indexedDB' in globalThis)) return null;
  return new Promise((resolve, reject) => {
    const request = globalThis.indexedDB.open(CACHE_DB);
    let absent = false;
    request.onupgradeneeded = () => {
      absent = true;
      request.transaction?.abort();
    };
    request.onsuccess = () => {
      if (request.result.objectStoreNames.contains(CACHE_STORE)) {
        resolve(request.result);
      } else {
        request.result.close();
        resolve(null);
      }
    };
    request.onerror = () => {
      if (absent) resolve(null);
      else reject(new Error('The learning progress kept in this browser could not be opened'));
    };
  });
}

async function cachedRecords(
  cache: IDBDatabase | null,
  agentId: string
): Promise<Map<string, AgentProgress>> {
  if (!cache) return new Map();
  const store = cache.transaction(CACHE_STORE).objectStore(CACHE_STORE);
  const range = keysOf(agentId);
  const [keys, values] = await Promise.all([
    answer(store.getAllKeys(range)),
    answer(store.getAll(range) as IDBRequest<AgentProgress[]>),
  ]);
  const prefix = cacheKey(agentId);
  return new Map(keys.map((key, i) => [String(key).slice(prefix.length), values[i]]));
}

async function cachedRecord(
  cache: IDBDatabase | null,
  key: string
): Promise<AgentProgress | undefined> {
  if (!cache) return undefined;
  const store = cache.transaction(CACHE_STORE).objectStore(CACHE_STORE);
  return answer(store.get(key) as IDBRequest<AgentProgress | undefined>);
}

async function forgetCached(cache: IDBDatabase | null, agentId: string): Promise<void> {
  if (!cache) return;
  const store = cache.transaction(CACHE_STORE, 'readwrite').objectStore(CACHE_STORE);
  await answer(store.delete(keysOf(agentId)));
}

/** Every cache key that begins with this agent's prefix. */
function keysOf(agentId: string): IDBKeyRange {
  return IDBKeyRange.bound(cacheKey(agentId), cacheKey(agentId, '\uffff'));
}

async function answer<T>(request: IDBRequest<T>): Promise<T> {
  return new Promise((resolve, reject) => {
    request.onsuccess = () => resolve(request.result);
    request.onerror = () =>
      reject(new Error('The learning progress kept in this browser could not be read'));
  });
}
