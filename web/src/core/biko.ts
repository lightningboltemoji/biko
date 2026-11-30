// The page's host for biko-core's sans-IO engine: it performs every effect the
// engine asks for (fetch, WebSocket, IndexedDB, a Worker for Argon2, timers)
// and feeds the results back. React never calls the engine directly; it goes
// through the atoms in state/, which go through this.

import init, { BikoEngine } from "../wasm/pkg/biko_wasm";
import { apiUrl, wsUrl } from "./api";
import { forget, keep, kept } from "./keep";
import * as storage from "./storage";
import type { Effect, EngineEvent, OpResult } from "./types";

type Listener = (e: EngineEvent) => void;

export function deviceLabel(): string {
  const ua = navigator.userAgent;
  const browser = /Edg\//.test(ua)
    ? "Edge"
    : /Firefox\//.test(ua)
      ? "Firefox"
      : /Chrome\//.test(ua)
        ? "Chrome"
        : /Safari\//.test(ua)
          ? "Safari"
          : "A browser";
  const os = /iPhone|iPad/.test(ua)
    ? "iOS"
    : /Mac OS X/.test(ua)
      ? "macOS"
      : /Windows/.test(ua)
        ? "Windows"
        : /Android/.test(ua)
          ? "Android"
          : /Linux/.test(ua)
            ? "Linux"
            : "an unknown system";
  return `${browser} on ${os}`;
}

export class Biko {
  readonly engine: BikoEngine;
  private ws: WebSocket | null = null;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private nextOp = 1;
  private ops = new Map<number, (r: OpResult) => void>();
  private listeners = new Set<Listener>();
  private writes: Promise<void> = Promise.resolve();
  private pumping = false;

  private constructor(engine: BikoEngine) {
    this.engine = engine;
  }

  static async create(): Promise<Biko> {
    await init();
    const m = new Biko(new BikoEngine(deviceLabel()));
    const flush = () => m.call((e) => e.flushNow());
    document.addEventListener("visibilitychange", () => {
      if (document.visibilityState === "hidden") flush();
    });
    window.addEventListener("pagehide", flush);
    // The browser knows about the network before the socket does.
    window.addEventListener("online", () => m.call((e) => e.reconnect()));
    window.addEventListener("offline", () => m.dropSocket());
    return m;
  }

  /** Closes the socket now (the browser went offline). */
  dropSocket() {
    const ws = this.ws;
    if (!ws) return;
    this.ws = null;
    ws.close();
    this.call((e) => e.wsClosed(undefined));
  }

  /** Unlocks from "Stay unlocked" material, if this device has some. */
  async resume(): Promise<boolean> {
    const k = await kept();
    if (!k) return false;
    this.call((e) => e.resume(k.accountId, k.username, k.token, k.accountKey));
    return true;
  }

  on(fn: Listener): () => void {
    this.listeners.add(fn);
    return () => this.listeners.delete(fn);
  }

  /** Calls into the engine, then performs whatever it asked for. */
  call<T>(f: (e: BikoEngine) => T): T {
    const r = f(this.engine);
    this.pump();
    return r;
  }

  /** Starts an operation that answers with `OpDone`. */
  op(f: (e: BikoEngine, op: number) => void): Promise<OpResult> {
    const id = this.nextOp++;
    const p = new Promise<OpResult>((resolve) => this.ops.set(id, resolve));
    this.call((e) => f(e, id));
    return p;
  }

  private pump() {
    if (this.pumping) return;
    this.pumping = true;
    try {
      for (;;) {
        const fx = this.engine.takeEffects() as Effect[];
        if (!fx.length) break;
        this.performAll(fx);
      }
    } finally {
      this.pumping = false;
    }
    this.schedule();
  }

  private schedule() {
    clearTimeout(this.timer);
    const t = this.engine.nextWakeup();
    if (t == null) return;
    this.timer = setTimeout(() => this.call((e) => e.tick()), Math.max(0, t - Date.now()));
  }

  private enqueue(job: () => Promise<void>) {
    this.writes = this.writes.then(job).catch((err) => console.error("storage", err));
  }

  private performAll(fx: Effect[]) {
    let batch: storage.Write[] = [];
    const flushBatch = () => {
      if (!batch.length) return;
      const b = batch;
      batch = [];
      this.enqueue(() => storage.writeBatch(b));
    };
    for (const e of fx) {
      if (typeof e === "object" && "Store" in e) {
        batch.push({ put: e.Store.key, value: e.Store.value });
        continue;
      }
      if (typeof e === "object" && "Remove" in e) {
        batch.push({ remove: e.Remove.key });
        continue;
      }
      if (typeof e === "object" && "RemovePrefix" in e) {
        batch.push({ removePrefix: e.RemovePrefix.prefix });
        continue;
      }
      flushBatch();
      this.perform(e);
    }
    flushBatch();
  }

  private perform(e: Effect) {
    if (e === "WsOpen") return this.openSocket();
    if (e === "WsClose") {
      const ws = this.ws;
      this.ws = null;
      ws?.close();
      return;
    }
    if ("Http" in e) return void this.http(e.Http);
    if ("WsSend" in e) {
      if (this.ws?.readyState === WebSocket.OPEN) this.ws.send(e.WsSend as Uint8Array<ArrayBuffer>);
      return;
    }
    if ("Compute" in e) {
      const { id, job } = e.Compute;
      const w = new Worker(new URL("./worker.ts", import.meta.url), { type: "module" });
      w.onmessage = (ev) => {
        w.terminate();
        this.call((en) => en.computed(id, ev.data));
      };
      w.onerror = () => {
        w.terminate();
        const failed =
          "LoginFinish" in job
            ? { Login: { ok: false, finalization: new Uint8Array(), export_key: new Uint8Array() } }
            : {
                Registration: { ok: false, upload: new Uint8Array(), export_key: new Uint8Array() },
              };
        this.call((en) => en.computed(id, failed));
      };
      w.postMessage(job);
      return;
    }
    if ("LoadAll" in e) {
      const prefix = e.LoadAll.prefix;
      this.enqueue(async () => {
        const recs = await storage.getAll(prefix);
        this.call((en) => en.recordsLoaded(recs));
      });
      return;
    }
    if ("Load" in e) {
      const { id, key } = e.Load;
      this.enqueue(async () => {
        const v = await storage.get(key);
        this.call((en) => en.loaded(id, v));
      });
      return;
    }
    if ("Event" in e) return this.event(e.Event);
  }

  private async http(r: {
    id: number;
    method: string;
    path: string;
    token: string | null;
    body: unknown;
  }) {
    const headers: Record<string, string> = {};
    if (r.token) headers.Authorization = `Bearer ${r.token}`;
    let body: BodyInit | undefined;
    const b = r.body as "Empty" | { Json: string } | { Bytes: Uint8Array };
    if (b !== "Empty") {
      if ("Json" in b) {
        headers["Content-Type"] = "application/json";
        body = b.Json;
      } else {
        headers["Content-Type"] = "application/octet-stream";
        body = b.Bytes as BodyInit;
      }
    }
    try {
      const res = await fetch(apiUrl(r.path), { method: r.method.toUpperCase(), headers, body });
      const bytes = new Uint8Array(await res.arrayBuffer());
      this.call((en) => en.httpResponse(r.id, res.status, bytes));
    } catch {
      this.call((en) => en.httpFailed(r.id));
    }
  }

  private openSocket() {
    this.ws?.close();
    const ws = new WebSocket(wsUrl("/v1/ws"));
    ws.binaryType = "arraybuffer";
    this.ws = ws;
    ws.onopen = () => this.ws === ws && this.call((en) => en.wsOpened());
    ws.onmessage = (ev) =>
      this.ws === ws && this.call((en) => en.wsMessage(new Uint8Array(ev.data as ArrayBuffer)));
    ws.onclose = (ev) => {
      if (this.ws !== ws) return;
      this.ws = null;
      this.call((en) => en.wsClosed(ev.code));
    };
  }

  private event(ev: EngineEvent) {
    if (typeof ev === "object") {
      if ("OpDone" in ev) {
        const resolve = this.ops.get(ev.OpDone.op);
        this.ops.delete(ev.OpDone.op);
        resolve?.(ev.OpDone.result);
      } else if ("PersistSession" in ev) {
        const p = ev.PersistSession;
        void keep({
          accountId: p.account_id,
          username: p.username,
          token: p.token,
          accountKey: p.account_key,
        });
      }
    } else if (ev === "ForgetSession") {
      void forget();
    }
    for (const l of this.listeners) l(ev);
  }
}
