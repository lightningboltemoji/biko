// "Stay unlocked on this device" (PLAN §6.8): the session token and account key
// are kept in IndexedDB, encrypted with a non-extractable WebCrypto key that is
// itself stored there. Script can use that key but never read it out, so the
// material can't be lifted from a copy of the profile's files alone.

import { keepClear, keepGet, keepPut } from "./storage";

export interface Kept {
  accountId: string;
  username: string;
  token: string;
  accountKey: Uint8Array;
}

interface Sealed {
  iv: Uint8Array;
  ct: ArrayBuffer;
}

const enc = new TextEncoder();
const dec = new TextDecoder();

function b64(b: Uint8Array): string {
  let s = "";
  for (const c of b) s += String.fromCharCode(c);
  return btoa(s);
}

function unb64(s: string): Uint8Array {
  return Uint8Array.from(atob(s), (c) => c.charCodeAt(0));
}

export async function keep(k: Kept): Promise<void> {
  const key = await crypto.subtle.generateKey({ name: "AES-GCM", length: 256 }, false, [
    "encrypt",
    "decrypt",
  ]);
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const plain = enc.encode(
    JSON.stringify({ ...k, accountKey: b64(k.accountKey) } satisfies Record<string, string>),
  );
  const ct = await crypto.subtle.encrypt({ name: "AES-GCM", iv }, key, plain);
  await keepPut("key", key);
  await keepPut("sealed", { iv, ct } satisfies Sealed);
}

export async function kept(): Promise<Kept | null> {
  try {
    const key = await keepGet<CryptoKey>("key");
    const sealed = await keepGet<Sealed>("sealed");
    if (!key || !sealed) return null;
    const plain = await crypto.subtle.decrypt(
      { name: "AES-GCM", iv: sealed.iv as Uint8Array<ArrayBuffer> },
      key,
      sealed.ct,
    );
    const v = JSON.parse(dec.decode(plain));
    return { ...v, accountKey: unb64(v.accountKey) };
  } catch {
    return null;
  }
}

export async function forget(): Promise<void> {
  await keepClear();
}
