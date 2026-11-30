# Embedded server

**Decision (2026-11-29): the Mac app can run without a separate server by hosting biko-server in its own process and reaching it without a socket.** Planned, not built. This record says why that shape, how it fits the code as it stands, the order to build it in, and what's still to decide.

## 1. The shape

The engine is sans-IO (PLAN §15, 2026-11-21). It never touches the network: it emits `Http`, `WsOpen` and `WsSend` effects, and `BikoHost.perform` carries them out with URLSession. Embedded mode changes only who carries them out:

- **HTTP** becomes an `http::Request` handed straight to the server's axum `Router` as a tower service (`router.oneshot(req)`). Routing, auth, error codes and body limits are the server's own, and no port is opened.
- **The WebSocket** becomes a pair of in-memory channels into the same `Hub`. Frames stay postcard bytes, so the engine can't tell the difference.

biko-core, the protocol and `spec/` don't change.

```
 Biko.app process
 ┌──────────────────────────────────────────────────────────┐
 │ SwiftUI ─▶ BikoHost ─▶ BikoEngine (biko-core, unchanged)  │
 │              │ effects                                   │
 │     ┌────────┴──────────┐                                │
 │ NetworkTransport   EmbeddedTransport                     │
 │ (URLSession, today)  │ request() ─▶ Router::oneshot      │
 │                      │ connect() ─▶ ws conn loop ─▶ Hub  │
 │                      └─▶ LocalServer (tokio, sqlx) ──────┼─▶ ~/Library/Application Support/Biko/server/
 └──────────────────────────────────────────────────────────┘
```

### 1.1 Alternatives

| Approach | Who does it | Verdict |
| --- | --- | --- |
| Run the server on `127.0.0.1:<port>` and point URLSession at it | Many Electron apps, Syncthing | Least code, but every local process and user can reach the port, and ports need managing. At most a debug toggle. |
| **The server in-process, reached in memory** | Apps that embed their backend as a library | Reuses every line of the server and its behaviour, with nothing exposed to the network. Costs one adapter of about 200 lines. **Chosen.** |
| No server: a local backend inside the engine | Local-only apps (Obsidian, Bear) | Keeps one copy of the data instead of two, but rewrites sequence numbers, checkpoints, keyrings and OPAQUE a second time and changes the engine. Not worth it. |

### 1.2 The data folder is a server's

The embedded data folder (`biko.db`, `server-setup.key`, `blobs/`) is an ordinary biko-server data folder. Moving to a hosted server means copying it to a machine, running `biko-server serve --data` there, and pointing the app at it. The account, sessions, sequence numbers and the device's cache all stay valid, so nothing re-syncs and nobody signs up again. OPAQUE records only verify against the `server-setup.key` they were registered with, so copying the folder is the only migration that keeps logins working.

## 2. Build order

### Phase 0: spike (half a day)

Link biko-server into the xcframework and check:

- **Binary size.** tokio, axum, hyper and sqlx will add several MB.
- **Two SQLite copies.** `libsqlite3-sys` bundles SQLite 3.54 into the static library, and GRDB links the system `libsqlite3`. The bundled definitions will probably win for the whole image, so GRDB runs on the bundled copy without any warning. That's likely fine, arguably better, but confirm it with `nm -m` and run the Store tests.
- **Async across UniFFI.** A UniFFI `async fn` should be able to await a tokio `JoinHandle` from a runtime the object owns, so UniFFI's own tokio feature isn't needed.

### Phase 1: biko-server

1. **Router.** Split `router()` in `lib.rs` into an API-only router and the web fallback. Add a `web` cargo feature (on by default) so `build.rs` doesn't `include_bytes!` `web/dist` into the Mac app.
2. **WebSocket loop.** `ws::run` takes an axum `WebSocket`. Pull its loop out into a function over any incoming frame stream and outgoing `Out` sink, so the real socket and the in-memory channels share it. The Hello and token check, the timeouts and the presence limits stay identical.
3. **Session expiry.** `Config` gains an option to turn it off. Otherwise a Mac left unopened for 30 days loses its session (`session_for_token` and `spawn_cleanup`), and a Touch ID unlock falls back to a password prompt.
4. **An `embedded` module.**
   - `Embedded::open(dir)` takes an `flock` on `dir/server.lock`, so one process at a time uses a folder.
   - It builds the state with open signup, no quota, `Limits::relaxed()` and no session expiry, and owns a two-thread tokio runtime.
   - `request(method, path, token, body)` answers `(status, bytes)`; `connect()` answers a frame sender and receiver; `shutdown()` drains connections and closes the pool, which checkpoints the WAL.
5. **Tests.** Give the e2e harness's `Device` (`tests/common/mod.rs`) an in-process transport and run the main scenarios over both:
   - sign up;
   - two devices converge;
   - killing the server mid-edit loses nothing (drop and reopen the folder);
   - the plaintext canary, over the folder;
   - opening a folder that's already locked fails cleanly.

### Phase 2: biko-swift

Behind an `embedded` feature:

- `LocalServer`: `open(dataDir)`, `async request(...)`, `connect(listener) -> LocalSocket`, `shutdown()`.
- `LocalSocket`: `send(frame)`, `close()`.
- `SocketListener`, a callback interface: `frame(bytes)`, `closed(code)`.

`apple/Makefile`'s `core` target builds with the feature on.

### Phase 3: BikoHost

1. **A `Transport` protocol**, pulled out of `perform`, `openSocket` and `receive` in `Host.swift`. Today's URLSession code becomes `NetworkTransport`; `EmbeddedTransport` wraps `LocalServer`.
2. **The backend is remembered**: a server URL, or this Mac. The kept session's `server` and the Secret Key's Keychain account use a marker such as `this-mac`, so `unlockWithKeychain` knows to open the local server before `resume`.
3. **Frames stay in order.** Rust's callbacks hop onto one FIFO: an `AsyncStream` drained by a single MainActor task, or `DispatchQueue.main.async`. A `Task {}` per frame doesn't guarantee order. HTTP answers may arrive in any order; the engine already handles that, and the e2e harness jitters them on purpose.
4. **Start and quit.** The server opens off the main thread before the engine's first effect. `applicationWillTerminate` flushes, then shuts it down. An edit lost in between is still in the persisted outbox and goes out again on the next launch, idempotently, so a clean shutdown is tidiness rather than durability.

### Phase 4: interface

- **Sign in and sign up** ask where the notes live: *This Mac* or *A server*. This Mac hides the server and invite fields and skips the sign-up form's `/v1/info` check, which calls URLSession directly rather than going through the host.
- **Settings.**
  - Account says "On this Mac" in place of the server address.
  - Devices is hidden: there's only this one.
  - Share explains that sharing needs a server.
  - Storage gains *Show in Finder* and *Back up…*, which reuses `admin::backup` and makes a folder any biko-server can serve.
- **The status bar** says "saved", not "synced". Offline can't happen. Rollback detection stays: restoring the server folder from a Time Machine backup older than the cache is exactly what it catches.
- **Sign out** deletes the device's copy today (`Engine::sign_out`). In embedded mode the notes stay in the server folder and come back on the next sign-in, and the confirmation says so. Deleting them for good is a separate, explicit action.

### Phase 5: later

- **Move to a server…**: back up, deploy, switch the app to the new address keeping its session, then rename the local folder to `server.moved-<date>`. The rename stops the two servers forking (the same log IDs with diverging sequence numbers).
- **One copy of attachments.** In embedded mode the device's blob cache stores every attachment a second time; an engine `Config` flag can skip it, since fetching from the embedded server costs nothing.
- **Serving other devices.** The same state behind a real listener would let the Mac serve the web app or another Mac, over Tailscale for instance. This design keeps the door open; it needs a TLS story first, because the web app needs a secure context.

## 3. Settled (2026-11-29)

1. **Embedded mode keeps the password.** It needs no engine change, the notes stay encrypted on disk, and moving to a server keeps working. Touch ID unlocks after the first sign-in. A random password kept in the Keychain was set aside: losing the Keychain would lose the notes.
2. **The username is prefilled and editable.** It starts as the Mac's short user name. It matters once the notes move to a server, where usernames are unique and sharing goes by them, so it isn't hidden.
3. **Moving to a server is a goal.** Phase 3 is built for it from the start: the `this-mac` marker on the kept session, and the step that retires the local folder after a move. The move itself is still Phase 5.

## 4. Risks

- **A stolen disk** now holds what a stolen server database holds: the OPAQUE record and the wrapped account key, open to offline guessing through Argon2id. FileVault and the Secret Key are the answers; `spec/threat-model.md` gains a line when this is built.
- **Two copies on disk**: the device's cache and the server's database. Fine for text; attachments get the Phase 5 fix.
- **Binary size and the second SQLite**, both measured in Phase 0.

## Consequences

- biko-swift gains an `embedded` feature that depends on biko-server, and biko-server a `web` feature, so the Mac app carries the server without the web app.
- The engine, the protocol, the envelope and the web app are untouched.
- The share extension is unaffected: it hands its text to the app through `biko://new` and never talks to a server.
