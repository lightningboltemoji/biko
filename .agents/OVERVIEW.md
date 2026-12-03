# Overview

bikō is encrypted markdown notes for the web and macOS. Notes are encrypted on the device; the server stores and relays ciphertext it can't read. The Mac app can also skip the network and run the server inside itself ("This Mac").

## Shape

One crate, `biko-core`, holds everything that must behave the same everywhere: crypto, the documents (Loro CRDTs) and the sync engine. The engine is sans-IO: it asks for effects (requests, a socket, storage) and each host performs them and feeds the results back.

```
                 biko-core   crypto, CRDT documents, sync engine; no I/O
        ┌────────────┼─────────────┐
   biko-server    biko-wasm     biko-swift
   axum, SQLite   → web/        → apple/, carrying biko-server for "This Mac"
```

## Map

Where each area's code is, and what to read before changing it. This is the only place code and docs are linked. `spec/` is the contract between implementations; `.agents/docs/` describes how ours work.

| Area | Code | Read |
| --- | --- | --- |
| Crypto: keys, envelopes, signatures | `rust/biko-core/src/`: `crypto/`, `payload.rs`, `ids.rs` | `spec/envelope.md`, `spec/threat-model.md` |
| Accounts: sign-up, login, unlock, Secret Key | `rust/biko-core/src/`: `opaque.rs`, `engine/auth.rs`; `web/src/core/`: `keep.ts`, `secretKeys.ts`; `apple/Sources/BikoKit/Keychain.swift` | `spec/envelope.md`, `.agents/docs/plan.md` |
| Documents: index, notes, titles, templates, export | `rust/biko-core/src/`: `doc/`, `template.rs`, `outline.rs`, `export.rs` | `.agents/docs/plan.md` |
| Sync, history, sharing | `rust/biko-core/src/`: `engine/`, `protocol.rs` | `spec/protocol.md`, `.agents/docs/plan.md` |
| Engine hosts | `rust/biko-wasm/`, `web/src/core/`; `rust/biko-swift/`, `apple/Sources/BikoKit/` | |
| Server: API, socket hub, SQLite, blobs, admin CLI | `rust/biko-server/` | `spec/protocol.md`, `.agents/docs/deploy.md` |
| This Mac | `rust/biko-server/src/embedded.rs`, `rust/biko-swift/src/local.rs`, `apple/Sources/BikoKit/Transport.swift` | `.agents/docs/decisions/embedded.md` |
| Markdown and the editors | `rust/biko-core/src/`: `markdown.rs`, `doc/md.rs`; `web/src/editor/`; `apple/Sources/BikoKit/Editor/` | `spec/markdown.md`, `.agents/docs/plan.md` |
| Interface | `web/src/ui/`, `web/src/state/`; `apple/Sources/Biko/`, `apple/Sources/BikoShare/` | `.agents/docs/decisions/biko.md` |
| Themes | `web/src/`: `ui/theme.ts`, `state/theme.ts`; `apple/Sources/`: `BikoKit/Theme.swift`, `Biko/Theme*.swift` | `spec/themes.md` |
| Builds, CI, release | `Makefile`, `apple/Makefile`, `scripts/`, `web/scripts/`, `.github/workflows/`, `Dockerfile` | `spec/reproducible-builds.md`, `.agents/docs/deploy.md` |

## Parity

The web and Mac apps are one product, and their interface code mirrors on purpose: `web/src/ui/Shell.tsx` is `apple/Sources/Biko/Window.swift`, and `Settings`, `Columns`, `Overlays`, `NotePage` and others share names. A change on one side usually has a twin on the other. Logic both need belongs in `biko-core`, not in both apps.
