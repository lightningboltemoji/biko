// IndexedDB: the engine's sealed records, and the material kept by
// "Stay unlocked on this device".

const DB = "biko";
const KV = "kv";
const KEEP = "keep";

let opening: Promise<IDBDatabase> | null = null;

function db(): Promise<IDBDatabase> {
  opening ??= new Promise((resolve, reject) => {
    const req = indexedDB.open(DB, 1);
    req.onupgradeneeded = () => {
      req.result.createObjectStore(KV);
      req.result.createObjectStore(KEEP);
    };
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
  return opening;
}

function done(tx: IDBTransaction): Promise<void> {
  return new Promise((resolve, reject) => {
    tx.oncomplete = () => resolve();
    tx.onerror = () => reject(tx.error);
    tx.onabort = () => reject(tx.error);
  });
}

function req<T>(r: IDBRequest<T>): Promise<T> {
  return new Promise((resolve, reject) => {
    r.onsuccess = () => resolve(r.result);
    r.onerror = () => reject(r.error);
  });
}

/** The key range for every key starting with `prefix`. */
function prefixRange(prefix: string): IDBKeyRange {
  return IDBKeyRange.bound(prefix, `${prefix}￿`, false, false);
}

export async function put(key: string, value: Uint8Array): Promise<void> {
  const tx = (await db()).transaction(KV, "readwrite");
  tx.objectStore(KV).put(value, key);
  return done(tx);
}

export async function remove(key: string): Promise<void> {
  const tx = (await db()).transaction(KV, "readwrite");
  tx.objectStore(KV).delete(key);
  return done(tx);
}

export async function removePrefix(prefix: string): Promise<void> {
  const tx = (await db()).transaction(KV, "readwrite");
  tx.objectStore(KV).delete(prefixRange(prefix));
  return done(tx);
}

export async function get(key: string): Promise<Uint8Array | undefined> {
  const tx = (await db()).transaction(KV, "readonly");
  return req(tx.objectStore(KV).get(key));
}

export async function getAll(prefix: string): Promise<[string, Uint8Array][]> {
  const tx = (await db()).transaction(KV, "readonly");
  const store = tx.objectStore(KV);
  const range = prefixRange(prefix);
  const [keys, values] = await Promise.all([
    req(store.getAllKeys(range)),
    req(store.getAll(range)),
  ]);
  return keys.map((k, i) => [k as string, values[i] as Uint8Array]);
}

/** Any structured-cloneable value (a CryptoKey, say), outside the engine's prefixes. */
export async function putValue(key: string, value: unknown): Promise<void> {
  const tx = (await db()).transaction(KV, "readwrite");
  tx.objectStore(KV).put(value, key);
  return done(tx);
}

export async function getValue<T>(key: string): Promise<T | undefined> {
  const tx = (await db()).transaction(KV, "readonly");
  return req(tx.objectStore(KV).get(key));
}

/** A batch of writes in one transaction, applied in order. */
export type Write =
  | { put: string; value: Uint8Array }
  | { remove: string }
  | { removePrefix: string };

export async function writeBatch(writes: Write[]): Promise<void> {
  if (!writes.length) return;
  const tx = (await db()).transaction(KV, "readwrite");
  const s = tx.objectStore(KV);
  for (const w of writes) {
    if ("put" in w) s.put(w.value, w.put);
    else if ("remove" in w) s.delete(w.remove);
    else s.delete(prefixRange(w.removePrefix));
  }
  return done(tx);
}

export async function keepGet<T>(key: string): Promise<T | undefined> {
  const tx = (await db()).transaction(KEEP, "readonly");
  return req(tx.objectStore(KEEP).get(key));
}

export async function keepPut(key: string, value: unknown): Promise<void> {
  const tx = (await db()).transaction(KEEP, "readwrite");
  tx.objectStore(KEEP).put(value, key);
  return done(tx);
}

export async function keepClear(): Promise<void> {
  const tx = (await db()).transaction(KEEP, "readwrite");
  tx.objectStore(KEEP).clear();
  return done(tx);
}
