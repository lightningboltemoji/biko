// The Secret Key of each account that signs in here (spec/envelope.md §4.1),
// so it's typed once per device. Sealed with a non-extractable WebCrypto key,
// like "stay unlocked", but kept across locks: it goes when the account signs
// out of this device.

import { getValue, putValue, remove } from "./storage";

const WRAP = "secret-key/wrap";
const item = (username: string) => `secret-key/u/${username.trim().toLowerCase()}`;

interface Sealed {
  iv: Uint8Array;
  ct: ArrayBuffer;
}

async function wrapKey(): Promise<CryptoKey> {
  const have = await getValue<CryptoKey>(WRAP);
  if (have) return have;
  const key = await crypto.subtle.generateKey({ name: "AES-GCM", length: 256 }, false, [
    "encrypt",
    "decrypt",
  ]);
  await putValue(WRAP, key);
  return key;
}

export async function rememberSecretKey(username: string, secretKey: string): Promise<void> {
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const ct = await crypto.subtle.encrypt(
    { name: "AES-GCM", iv },
    await wrapKey(),
    new TextEncoder().encode(secretKey),
  );
  await putValue(item(username), { iv, ct } satisfies Sealed);
}

export async function savedSecretKey(username: string): Promise<string | null> {
  if (!username.trim()) return null;
  try {
    const sealed = await getValue<Sealed>(item(username));
    const key = await getValue<CryptoKey>(WRAP);
    if (!sealed || !key) return null;
    const plain = await crypto.subtle.decrypt(
      { name: "AES-GCM", iv: sealed.iv as Uint8Array<ArrayBuffer> },
      key,
      sealed.ct,
    );
    return new TextDecoder().decode(plain);
  } catch {
    return null;
  }
}

export async function forgetSecretKey(username: string): Promise<void> {
  await remove(item(username));
}
