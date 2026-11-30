// The Secret Key shown for saving (spec/envelope.md §4.1).

import { useState } from "react";
import { Button } from "./primitives";

export function SecretKeyBox({ value }: { value: string }) {
  const [copied, setCopied] = useState(false);
  return (
    <div className="rounded-lg border border-ctl bg-page p-3">
      <div className="mb-1.5 flex items-center justify-between">
        <span className="smallcaps text-muted">Your Secret Key</span>
        <Button
          type="button"
          onClick={async () => {
            await navigator.clipboard?.writeText(value).catch(() => undefined);
            setCopied(true);
          }}
        >
          {copied ? "Copied" : "Copy"}
        </Button>
      </div>
      <code
        data-testid="secret-key"
        className="block font-mono text-[13px] whitespace-nowrap select-all"
      >
        {value}
      </code>
      <p className="mt-2 text-[12px] leading-snug text-muted">
        Save it in a password manager or print it. bikō keeps a copy on each device you sign in on,
        but can't show it to you anywhere else.
      </p>
    </div>
  );
}
