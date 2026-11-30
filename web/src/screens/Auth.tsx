// Sign in and sign up (decisions/biko.md §2.7): the wordmark and one column
// of fields, in the Console look.

import { useAtomValue } from "jotai";
import { type FormEvent, type ReactNode, useEffect, useState } from "react";
import { Link, useLocation } from "wouter";
import { apiHost, apiUrl } from "../core/api";
import { rememberSecretKey, savedSecretKey } from "../core/secretKeys";
import { OpError, ok } from "../core/types";
import { authAtom, lastUserAtom } from "../state/atoms";
import { biko } from "../state/biko";
import { Button, Field } from "../ui/primitives";
import { SecretKeyBox } from "../ui/SecretKey";
import { checkSecretKey, generateSecretKey } from "../wasm/pkg/biko_wasm";

/** The wordmark over one column of fields. */
function Shell({ title, children }: { title: string; children: ReactNode }) {
  return (
    <div className="flex min-h-full items-start justify-center bg-page px-4 pt-[14vh] pb-10">
      <div className="w-full max-w-[360px]">
        <div className="mb-8 flex items-center gap-3">
          <span
            aria-hidden="true"
            className="grid h-9 w-9 place-items-center rounded-[9px] bg-press text-[22px] font-semibold text-accent"
          >
            ō
          </span>
          <div>
            <div
              className="text-[22px] leading-none font-semibold tracking-[-0.02em] text-head"
              aria-hidden="true"
            >
              bikō
            </div>
            <h1 className="m-0 mt-1.5 font-mono text-[11.5px] font-normal text-muted">{title}</h1>
          </div>
        </div>
        {children}
      </div>
    </div>
  );
}

function errorText(e: unknown): string {
  if (e instanceof OpError) return e.message;
  return String(e);
}

function ServerAddress() {
  return <Field label="Server" value={apiHost()} disabled readOnly />;
}

export function SignIn() {
  const last = useAtomValue(lastUserAtom);
  const auth = useAtomValue(authAtom);
  const [username, setUsername] = useState(auth.username ?? last);
  const [password, setPassword] = useState("");
  const [stay, setStay] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // The Secret Key: remembered on this device after the first sign-in, or typed.
  const [saved, setSaved] = useState<string | null>(null);
  const [typing, setTyping] = useState(false);
  const [typed, setTyped] = useState("");

  useEffect(() => {
    let live = true;
    void savedSecretKey(username).then((k) => live && setSaved(k));
    return () => {
      live = false;
    };
  }, [username]);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError(null);
    const secret = saved ?? (typing && typed.trim() ? typed : undefined);
    try {
      ok(await biko().op((en, op) => en.signIn(op, username, password, secret, stay)));
      const canonical = secret && checkSecretKey(secret);
      if (canonical && !saved) await rememberSecretKey(username, canonical);
    } catch (err) {
      setError(errorText(err));
      setBusy(false);
    }
  };

  return (
    <Shell title="Sign in to bikō">
      <form onSubmit={submit} className="space-y-5">
        <ServerAddress />
        <Field
          label="Username"
          value={username}
          onChange={(e) => setUsername(e.target.value)}
          autoComplete="username"
          autoCapitalize="off"
          spellCheck={false}
          autoFocus={!username}
          required
        />
        <Field
          label="Password"
          type="password"
          value={password}
          onChange={(e) => setPassword(e.target.value)}
          autoComplete="current-password"
          autoFocus={!!username}
          required
        />
        {saved ? (
          <p className="text-[12px] text-muted">This device has your Secret Key.</p>
        ) : typing ? (
          <Field
            label="Secret Key"
            value={typed}
            onChange={(e) => setTyped(e.target.value)}
            autoCapitalize="characters"
            autoComplete="off"
            spellCheck={false}
            placeholder="M1-XXXXXX-XXXXXX-XXXXX-XXXXX-XXXXX"
            className="font-mono"
            hint="Needed once on each new device. It's on the page you saved when you added it."
          />
        ) : (
          <button
            type="button"
            className="text-[13px] text-ink underline decoration-sep underline-offset-[3px] hover:decoration-ink2"
            onClick={() => setTyping(true)}
          >
            I use a Secret Key
          </button>
        )}
        <label className="flex items-center gap-2 pt-1 text-[13px]">
          <input
            type="checkbox"
            checked={stay}
            onChange={(e) => setStay(e.target.checked)}
            className="c-check"
          />
          Stay unlocked on this device
        </label>
        {error && (
          <p role="alert" className="text-[13px] text-danger">
            {error}
          </p>
        )}
        <Button
          kind="primary"
          type="submit"
          disabled={busy || !username || !password}
          className="mt-2 w-full"
        >
          {busy ? "Signing in…" : "Sign in"}
        </Button>
      </form>
      <p className="mt-5 text-center text-[13px]">
        <Link
          href="/signup"
          className="text-ink underline decoration-sep underline-offset-[3px] hover:decoration-ink2"
        >
          Create an account
        </Link>
      </p>
      <p className="mt-10 text-center font-mono text-[11.5px] text-muted">
        Your password never leaves this device.
      </p>
    </Shell>
  );
}

export function SignUp() {
  const [, navigate] = useLocation();
  const [openSignup, setOpenSignup] = useState<boolean | null>(null);
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [repeat, setRepeat] = useState("");
  const [invite, setInvite] = useState("");
  const [understood, setUnderstood] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [withKey, setWithKey] = useState(false);
  const [secretKey] = useState(() => generateSecretKey());
  const [keySaved, setKeySaved] = useState(false);

  useEffect(() => {
    fetch(apiUrl("/v1/info"))
      .then((r) => r.json())
      .then((i) => setOpenSignup(Boolean(i.open_signup)))
      .catch(() => setOpenSignup(false));
  }, []);

  const mismatch = repeat.length > 0 && repeat !== password;
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    if (password !== repeat) return setError("The passwords don't match.");
    setBusy(true);
    setError(null);
    try {
      const secret = withKey ? secretKey : undefined;
      ok(
        await biko().op((en, op) =>
          en.signUp(op, username, password, secret, openSignup ? undefined : invite, false),
        ),
      );
      if (secret) await rememberSecretKey(username, secret);
      navigate("/");
    } catch (err) {
      setError(errorText(err));
      setBusy(false);
    }
  };

  return (
    <Shell title="Create an account">
      <form onSubmit={submit} className="space-y-5">
        <ServerAddress />
        <Field
          label="Username"
          value={username}
          onChange={(e) => setUsername(e.target.value)}
          autoComplete="username"
          autoCapitalize="off"
          spellCheck={false}
          autoFocus
          required
          hint="3–32 letters, digits, hyphens or underscores."
        />
        <Field
          label="Password"
          type="password"
          value={password}
          onChange={(e) => setPassword(e.target.value)}
          autoComplete="new-password"
          required
        />
        <Field
          label="Password again"
          type="password"
          value={repeat}
          onChange={(e) => setRepeat(e.target.value)}
          autoComplete="new-password"
          required
          hint={
            mismatch ? <span className="text-danger">The passwords don't match.</span> : undefined
          }
        />
        {openSignup === false && (
          <Field
            label="Invite code"
            value={invite}
            onChange={(e) => setInvite(e.target.value)}
            autoCapitalize="characters"
            spellCheck={false}
            placeholder="XXXX-XXXX-XXXX-XXXX"
            required
          />
        )}
        <label className="flex items-start gap-2 pt-1 text-[13px]">
          <input
            type="checkbox"
            checked={withKey}
            onChange={(e) => setWithKey(e.target.checked)}
            className="mt-[3px] c-check"
          />
          <span>
            Add a Secret Key
            <span className="block text-[12px] text-muted">
              Random characters you keep with your password. Even someone with the server's database
              can't guess your password without it. You type it once on each new device.
            </span>
          </span>
        </label>
        {withKey && (
          <>
            <SecretKeyBox value={secretKey} />
            <label className="flex items-center gap-2 text-[13px]">
              <input
                type="checkbox"
                checked={keySaved}
                onChange={(e) => setKeySaved(e.target.checked)}
                className="c-check"
              />
              I've saved my Secret Key somewhere safe
            </label>
          </>
        )}
        <div className="rounded-lg border border-[rgba(245,181,68,0.35)] bg-[rgba(245,181,68,0.07)] p-3 text-[13px] leading-[1.55] text-ink2">
          bikō can't reset passwords. There's no email and no recovery key, so if you forget this
          password{withKey ? " or lose your Secret Key" : ""}, your notes are gone.
        </div>
        <label className="flex items-center gap-2 text-[13px]">
          <input
            type="checkbox"
            checked={understood}
            onChange={(e) => setUnderstood(e.target.checked)}
            className="c-check"
          />
          I understand
        </label>
        {error && (
          <p role="alert" className="text-[13px] text-danger">
            {error}
          </p>
        )}
        <Button
          kind="primary"
          type="submit"
          disabled={
            busy ||
            !understood ||
            (withKey && !keySaved) ||
            !username ||
            !password ||
            password !== repeat ||
            openSignup === null
          }
          className="mt-1 w-full"
        >
          {busy ? "Creating account…" : "Create account"}
        </Button>
      </form>
      <p className="mt-5 text-center text-[13px]">
        <Link
          href="/signin"
          className="text-ink underline decoration-sep underline-offset-[3px] hover:decoration-ink2"
        >
          Sign in instead
        </Link>
      </p>
    </Shell>
  );
}

export function Splash() {
  return <div className="h-full bg-page" />;
}

export function Elsewhere({ onTakeOver }: { onTakeOver: () => void }) {
  return (
    <Shell title="bikō is open in another tab">
      <p className="mb-8 text-[13px] leading-relaxed text-ink2">
        To keep your notes consistent, bikō runs in one tab at a time.
      </p>
      <Button kind="primary" className="w-full" onClick={onTakeOver}>
        Use bikō here
      </Button>
    </Shell>
  );
}
