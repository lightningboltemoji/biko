// Settings, in a tab (decisions/biko.md §2.7): account, password, Secret Key,
// devices, storage, import, about.

import { useAtomValue, useSetAtom } from "jotai";
import { type FormEvent, useCallback, useEffect, useState } from "react";
import { apiUrl, deployedBuild } from "../core/api";
import { forgetSecretKey, rememberSecretKey, savedSecretKey } from "../core/secretKeys";
import { type Device, ok, type Usage } from "../core/types";
import { humanSize } from "../editor/attachments";
import { authAtom, statusAtom, toastAtom } from "../state/atoms";
import { biko } from "../state/biko";
import { generateSecretKey } from "../wasm/pkg/biko_wasm";
import { Button, Field, relativeTime } from "./primitives";
import { SecretKeyBox } from "./SecretKey";
import { importFolder } from "./transfer";

function Section({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <section className="grid gap-x-10 gap-y-3 border-t border-rule py-6 first:border-0 md:grid-cols-[160px_minmax(0,1fr)]">
      <h3 className="c-label m-0 pt-0.5">{title}</h3>
      <div className="min-w-0 text-ink">{children}</div>
    </section>
  );
}

export function Settings({ space }: { space: string }) {
  const auth = useAtomValue(authAtom);
  const status = useAtomValue(statusAtom);
  const toast = useSetAtom(toastAtom);
  const [devices, setDevices] = useState<Device[] | null>(null);
  const [usage, setUsage] = useState<Usage | null>(null);
  const username = auth.username ?? "";
  // undefined while loading; null when this device has none.
  const [secret, setSecret] = useState<string | null | undefined>(undefined);
  useEffect(() => {
    void savedSecretKey(username).then(setSecret);
  }, [username]);

  const loadDevices = useCallback(
    () =>
      biko()
        .op((e, op) => e.sessions(op))
        .then((r) => setDevices(ok<Device[]>(r)))
        .catch(() => setDevices([])),
    [],
  );

  useEffect(() => {
    void loadDevices();
    void biko()
      .op((e, op) => e.refreshUsage(op))
      .then((r) => setUsage(ok<Usage>(r)))
      .catch(() => setUsage(null));
  }, [loadDevices]);

  return (
    <div className="c-body">
      <div className="c-scroll">
        <div className="mx-auto max-w-[760px] px-6 pt-10 pb-32">
          <h1 className="c-h1 mb-8">Settings</h1>
          <Section title="Account">
            <p className="text-[13px]">
              Signed in as <span className="font-medium">{auth.username}</span>
            </p>
          </Section>
          <Section title="Password">
            <ChangePassword secret={secret ?? null} />
          </Section>
          <Section title="Secret Key">
            {secret !== undefined && (
              <SecretKeySettings username={username} secret={secret} onChange={setSecret} />
            )}
          </Section>
          <Section title="Devices">
            {devices === null && <p className="text-[13px] text-faint">Loading…</p>}
            <ul className="space-y-1">
              {devices?.map((d) => (
                <li key={d.id} className="flex items-center gap-3 py-1.5">
                  <div className="min-w-0 flex-1">
                    <div className="truncate text-[13px] font-medium">
                      {d.label}
                      {d.current && (
                        <span className="ml-2 font-normal text-muted">This device</span>
                      )}
                    </div>
                    <div className="text-[12px] text-muted">{relativeTime(d.last_seen_at)}</div>
                  </div>
                  {!d.current && (
                    <Button
                      onClick={async () => {
                        try {
                          ok(await biko().op((e, op) => e.revokeSession(op, d.id)));
                          void loadDevices();
                        } catch (err) {
                          toast(String(err));
                        }
                      }}
                    >
                      Sign out
                    </Button>
                  )}
                </li>
              ))}
            </ul>
          </Section>
          <Section title="Storage">
            {usage ? (
              <div className="text-[13px]">
                <div className="mb-2">
                  {humanSize(usage.used_bytes)} used
                  {usage.quota_bytes != null && (
                    <span className="text-muted"> of {humanSize(usage.quota_bytes)}</span>
                  )}
                </div>
                {usage.quota_bytes != null && (
                  <div className="h-[3px] overflow-hidden rounded-sm bg-rule">
                    <div
                      className="h-full bg-accent"
                      style={{
                        width: `${Math.min(100, (usage.used_bytes / usage.quota_bytes) * 100)}%`,
                      }}
                    />
                  </div>
                )}
              </div>
            ) : (
              <p className="text-[13px] text-faint">
                {status.online ? "Loading…" : "Unavailable offline."}
              </p>
            )}
          </Section>
          <Section title="Import">
            <Button onClick={() => importFolder(space, toast)}>Import folder…</Button>
          </Section>
          <Section title="About">
            <About />
          </Section>
          <Section title="This device">
            <div className="flex items-center gap-3">
              <p className="flex-1 text-[13px] text-muted">
                Signing out deletes this device's copy of your notes.
                {status.pending > 0 && (
                  <span className="text-danger"> {status.pending} edits haven't synced yet.</span>
                )}
              </p>
              <Button
                kind="danger"
                onClick={() => {
                  void forgetSecretKey(username);
                  void biko().op((e, op) => e.signOut(op));
                }}
              >
                Sign out
              </Button>
            </div>
          </Section>
        </div>
      </div>
    </div>
  );
}

/**
 * The server's version and this web build's hash (spec/reproducible-builds.md):
 * from config.json when the app is deployed on its own, else from the server
 * that serves it.
 */
function About() {
  const [info, setInfo] = useState<{ server_version: string; web_build: string } | null>(null);
  useEffect(() => {
    fetch(apiUrl("/v1/info"))
      .then((r) => r.json())
      .then(setInfo)
      .catch(() => setInfo(null));
  }, []);
  const build = deployedBuild() ?? info?.web_build;
  return (
    <div className="space-y-1 text-[13px]">
      {info ? <p>bikō server {info.server_version}</p> : <p className="text-faint">…</p>}
      {build && (
        <p className="text-muted">
          Web build{" "}
          <code
            className="font-mono text-[11.5px] break-all select-all"
            title="SHA-256 of this build's manifest. Compare it with the hash published for the release."
          >
            {build}
          </code>
        </p>
      )}
      <MplNotice />
    </div>
  );
}

// MPL-2.0 (§3.2) asks anyone distributing these in executable form, as the
// wasm does, to say where their source is.
const MPL = [
  ["imbl", "https://github.com/jneem/imbl"],
  ["imbl-sized-chunks", "https://github.com/jneem/imbl-sized-chunks"],
];

function MplNotice() {
  return (
    <p className="text-muted">
      Includes{" "}
      {MPL.map(([name, url], i) => (
        <span key={name}>
          {i > 0 && " and "}
          <a
            href={url}
            target="_blank"
            rel="noreferrer"
            className="text-body underline decoration-rule underline-offset-2 hover:decoration-muted"
          >
            {name}
          </a>
        </span>
      ))}
      , unmodified, under the Mozilla Public License 2.0.
    </p>
  );
}

function SecretKeySettings({
  username,
  secret,
  onChange,
}: {
  username: string;
  secret: string | null;
  onChange: (s: string | null) => void;
}) {
  const [mode, setMode] = useState<"idle" | "add" | "remove" | "show">("idle");
  const [password, setPassword] = useState("");
  const [fresh] = useState(() => generateSecretKey());
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState<{ ok: boolean; text: string } | null>(null);

  const change = async (e: FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setMsg(null);
    const next = mode === "add" ? fresh : undefined;
    try {
      ok(
        await biko().op((en, op) =>
          en.changePassword(op, password, secret ?? undefined, password, next),
        ),
      );
      if (next) {
        await rememberSecretKey(username, next);
        onChange(next);
        setMode("show");
        setMsg({ ok: true, text: "Secret Key added." });
      } else {
        await forgetSecretKey(username);
        onChange(null);
        setMode("idle");
        setMsg({ ok: true, text: "Secret Key removed." });
      }
      setPassword("");
    } catch (err) {
      setMsg({ ok: false, text: err instanceof Error ? err.message : String(err) });
    } finally {
      setBusy(false);
    }
  };

  const status = (
    <p className="text-[13px] text-muted">
      {secret ? "On." : "Off. Protects your password if the server is breached."}
    </p>
  );
  const message = msg && (
    <p className={`text-[13px] ${msg.ok ? "text-ink" : "text-danger"}`}>{msg.text}</p>
  );

  if (mode === "add" || mode === "remove") {
    return (
      <form onSubmit={change} className="space-y-2.5">
        {mode === "add" && <SecretKeyBox value={fresh} />}
        <Field
          label="Password"
          type="password"
          value={password}
          onChange={(e) => setPassword(e.target.value)}
          autoComplete="current-password"
          autoFocus
        />
        {message}
        <div className="flex items-center justify-between pt-1">
          <p className="text-[12px] text-muted">Your other devices will be signed out.</p>
          <div className="flex gap-2">
            <Button type="button" onClick={() => setMode("idle")}>
              Cancel
            </Button>
            <Button
              kind={mode === "add" ? "primary" : "danger"}
              type="submit"
              disabled={busy || !password}
            >
              {busy ? "Saving…" : mode === "add" ? "Add Secret Key" : "Remove Secret Key"}
            </Button>
          </div>
        </div>
      </form>
    );
  }
  return (
    <div className="space-y-2.5">
      {status}
      {mode === "show" && secret && <SecretKeyBox value={secret} />}
      {message}
      <div className="flex gap-2">
        {secret ? (
          <>
            {mode !== "show" && <Button onClick={() => setMode("show")}>Show Secret Key</Button>}
            <Button onClick={() => setMode("remove")}>Remove…</Button>
          </>
        ) : (
          <Button onClick={() => setMode("add")}>Add a Secret Key…</Button>
        )}
      </div>
    </div>
  );
}

function ChangePassword({ secret }: { secret: string | null }) {
  const [current, setCurrent] = useState("");
  const [next, setNext] = useState("");
  const [repeat, setRepeat] = useState("");
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState<{ ok: boolean; text: string } | null>(null);
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    if (next !== repeat) return setMsg({ ok: false, text: "The new passwords don't match." });
    setBusy(true);
    setMsg(null);
    try {
      // The Secret Key, if any, stays as it is.
      const key = secret ?? undefined;
      ok(await biko().op((en, op) => en.changePassword(op, current, key, next, key)));
      setMsg({ ok: true, text: "Password changed." });
      setCurrent("");
      setNext("");
      setRepeat("");
    } catch (err) {
      setMsg({ ok: false, text: err instanceof Error ? err.message : String(err) });
    } finally {
      setBusy(false);
    }
  };
  return (
    <form onSubmit={submit} className="space-y-2.5">
      <Field
        label="Current password"
        type="password"
        value={current}
        onChange={(e) => setCurrent(e.target.value)}
        autoComplete="current-password"
      />
      <Field
        label="New password"
        type="password"
        value={next}
        onChange={(e) => setNext(e.target.value)}
        autoComplete="new-password"
      />
      <Field
        label="New password again"
        type="password"
        value={repeat}
        onChange={(e) => setRepeat(e.target.value)}
        autoComplete="new-password"
      />
      {msg && <p className={`text-[13px] ${msg.ok ? "text-ink" : "text-danger"}`}>{msg.text}</p>}
      <div className="flex items-center justify-between pt-1">
        <p className="text-[12px] text-muted">Your other devices will be signed out.</p>
        <Button kind="primary" type="submit" disabled={busy || !current || !next || !repeat}>
          {busy ? "Changing…" : "Change password"}
        </Button>
      </div>
    </form>
  );
}
