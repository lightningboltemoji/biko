// Decrypted attachments as blob: URLs, cached per space and attachment.

import type { Biko } from "../core/biko";
import { type AttachmentInfo, ok } from "../core/types";

const urls = new Map<string, Promise<string>>();

export function attachmentInfo(biko: Biko, space: string, id: string): AttachmentInfo | null {
  try {
    return biko.engine.attachmentInfo(space, id) as AttachmentInfo | null;
  } catch {
    return null;
  }
}

/** A blob: URL for an attachment, fetched and decrypted once. */
export function attachmentUrl(biko: Biko, space: string, id: string): Promise<string> {
  const key = `${space}/${id}`;
  let p = urls.get(key);
  if (!p) {
    p = biko
      .op((e, op) => e.getAttachment(op, space, id))
      .then((r) => {
        const bytes = ok<Uint8Array>(r);
        const info = attachmentInfo(biko, space, id);
        const blob = new Blob([bytes as BlobPart], {
          type: info?.mime ?? "application/octet-stream",
        });
        return URL.createObjectURL(blob);
      });
    p.catch(() => urls.delete(key));
    urls.set(key, p);
  }
  return p;
}

export async function downloadAttachment(biko: Biko, space: string, id: string) {
  const url = await attachmentUrl(biko, space, id);
  const info = attachmentInfo(biko, space, id);
  const a = document.createElement("a");
  a.href = url;
  a.download = info?.name ?? "attachment";
  a.click();
}

export function humanSize(n: number): string {
  if (n < 1024) return `${n} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let v = n / 1024;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v < 10 ? v.toFixed(1) : Math.round(v)} ${units[i]}`;
}

/** The attachment ID in an `attachment:<id>` URL. */
export function attachmentId(url: string): string | null {
  const m = /^attachment:([A-Za-z0-9_-]{22})$/.exec(url.trim());
  return m?.[1] ?? null;
}
