# bikō plan

bikō is an end-to-end encrypted markdown notebook for the web and macOS. The server stores sealed blobs and relays edits between devices. It never learns a title, a folder name, or a word of what anyone wrote.

This is a living document. When a decision changes, change it here and add a line to the [decision log](#15-decision-log).

- **Status:** agreed v1, 2026-11-20

## Contents

1. [Tenets](#1-tenets)
2. [Scope](#2-scope)
3. [Stages](#3-stages)
4. [Architecture](#4-architecture)
5. [Stack](#5-stack)
6. [Security model](#6-security-model)
7. [Data model](#7-data-model)
8. [Sync](#8-sync)
9. [History and concurrent editing](#9-history-and-concurrent-editing)
10. [Server](#10-server)
11. [API](#11-api)
12. [Editor](#12-editor)
13. [Interface](#13-interface)
14. [Licenses](#14-licenses)
15. [Decision log](#15-decision-log)
16. [Open questions](#16-open-questions)

---

## 1. Tenets

When two goals collide, these decide.

1. **Zero knowledge.** Everything a user writes is encrypted on their device before it leaves. The server sees random IDs, padded sizes and timestamps.
2. **One document, two lenses.** A note is markdown text. The rendered view and the markdown view both edit that same text, so switching views can never change or drop anything.
3. **Local-first.** Each device keeps the full decrypted state, works offline and syncs when it can. The server is a mailbox and a warehouse.
4. **Merge, don't lock.** Notes are CRDTs. Two people or two devices can edit at once and the edits combine. Every change is kept as history.
5. **One core.** Crypto, formats, sync and the document model live in one Rust crate used by the server, the web app (WASM) and the Mac app (Swift bindings). The crypto is written once.
6. **Quiet interface.** The note in the middle and nothing in its way: tabs above, a status bar below, everything else one keystroke off (Go to, ⌘K). Focus (⌘.) takes even those away.

## 2. Scope

**In scope:** a Rust server, a web app, and later a macOS app, together giving encrypted notes with spaces, a folder tree, two-way markdown editing, attachments, version history and live multi-device sync, then sharing between accounts.

**Set aside for now (not dropped):**

- iOS app. biko-core will target Apple platforms anyway, so the door stays open.
- Recovery keys and passkeys. The account key can gain more ways to unwrap later without re-encrypting anything.

**Not doing:**

- Email of any kind: no verification, no password reset, no notifications.
- Password reset. A forgotten password means lost notes, and signup says so.
- Server-side search, previews or anything else that needs plaintext on the server.
- Rendering raw HTML found in markdown.

## 3. Stages

Each stage ends with something usable. Stages 3 and 4 can swap if sharing becomes more urgent than the Mac app.

**Status (2026-11-21):** every item below but two is built and covered by automated tests (biko-core unit and vector tests, the server's end-to-end suite running real engines, Vitest on the shared markdown fixtures, Playwright in Chromium and WebKit, XCTest), and the web app and Mac app were checked by hand in a macOS VM. Two items are open because they need people or accounts outside this repository: Developer ID notarization (there is no Developer ID certificate to sign with) and the external crypto review (an internal review was done meanwhile; its fixes and the issues it left open are in [spec/threat-model.md](../../spec/threat-model.md)). The "done when" sign-offs that ask for your judgement (how typing feels, a week of daily use) are yours to give.

### Stage 0: Groundwork

Goal: make the risky calls before writing product code.

- [x] Repo skeleton: Cargo workspace (`biko-core`, `biko-server`, `biko-wasm`), `web/` (React, Vite, TypeScript, Tailwind, Jotai, Wouter), `spec/`. `biko-swift` and `apple/` wait until stage 3.
- [x] Tooling: rustfmt and clippy; Biome for TypeScript lint and format; Bun as the package manager.
- [x] CI: `cargo fmt --check`, `clippy -D warnings`, `cargo test`, `cargo deny check` (licenses and advisories), web typecheck, lint, test and build, and the JS license check (§14).
- [x] **Editor spike** in `web/`: CodeMirror 6 with Lezer markdown and GFM. Decorations for headings, emphasis, inline code, links, lists, task checkboxes, quotes, code fences, rules and an image placeholder widget. The reveal rule (§12.3), atomic ranges over hidden markers, the view switch through a compartment, list continuation, ⌘B and ⌘I.
- [x] **CRDT spike** in `spike/crdt/` (since removed; see [decisions/crdt.md](decisions/crdt.md)): wrap Loro and Yrs behind one `NoteDoc` trait (apply local edit, export update, import update, snapshot, check out a version) and bind each to the editor through `biko-wasm`. Measure on a 50 KB note built from 10,000 edits: snapshot size, cold load time, update size per batch, WASM bundle size and history checkout time. Add a randomized concurrent-edit convergence test.
- [x] **Login cost:** benchmark OPAQUE with Argon2id in WASM and pick parameters that take at most about 1 s on a 2020 laptop.
- [x] **Spec:** `spec/envelope.md`, `spec/protocol.md`, `spec/markdown.md`, `spec/threat-model.md`, and test vectors in `spec/vectors/`.

**Done when** typing in the rendered view feels right (your sign-off), the CRDT is chosen with the numbers recorded in `.agents/docs/decisions/`, the envelope spec and vectors are reviewed, and CI is green, license checks included.

### Stage 1: Encrypted notes on the web

Goal: something to use every day in a browser.

Server:

- [x] `biko-server serve` with its config (§10.4); SQLite migrations through sqlx, WAL mode.
- [x] Admin CLI: `invite`, `users list`, `users delete`, `backup`.
- [x] OPAQUE signup and login, invite codes, login rate limits, fake login responses for unknown usernames.
- [x] Sessions, and a device list with sealed labels.
- [x] Spaces, logs, entries, checkpoints and blobs (blobs are needed for snapshots already).
- [x] WebSocket relay.
- [x] Embedded web build served with strict CSP headers.

Core:

- [x] Envelope format, padding, key hierarchy and HPKE keyrings (§6).
- [x] Index, note and settings documents (§7).
- [x] Sync engine: outbox, catch-up, idempotent appends, snapshots, rollback detection (§8).
- [x] The `biko-wasm` API (§4.3).

Web:

- [x] Sign up with an invite code, sign in, lock, sign out, change password, device list.
- [x] Spaces: create, rename, delete, reorder and switch.
- [x] Tree: new note, new folder, rename (heading-aware, §7.5), drag to move and reorder, trash and restore, purge after 30 days.
- [x] Editor from the spike, wired to biko-core, with the title rule.
- [x] Local cache: sealed entries and snapshots in IndexedDB; offline editing.
- [x] Search with an in-memory index built after unlock.
- [x] Keyboard shortcuts (§13.6).

**Done when** you've used it daily for a week without losing anything, and these automated checks pass:

- Two browsers edit the same note offline, reconnect, and converge.
- Killing the server mid-edit loses nothing once it's back.
- **Plaintext canary:** an end-to-end test writes notes, titles, folder and space names containing a canary string and asserts that nothing in the data folder (SQLite file, WAL, blobs) contains it as UTF-8, UTF-16, or base64.

### Stage 2: Files, images and history

- [x] Attachments: chunked, encrypted with a per-file key, resumable uploads. Paste or drop an image to embed it; other files appear as file cards.
- [x] A per-note history drawer: sessions, preview, diff highlighting, restore (§9.1).
- [x] History in the index too, so deleted notes, renames and moves can be restored.
- [x] Export a space as a folder of `.md` files plus `attachments/`, decrypted and zipped in the browser. Import a folder of markdown (Obsidian and Bear exports).
- [x] Client-driven blob cleanup (§8.6).

### Stage 3: macOS

- [x] Choose Swift bindings (UniFFI or swift-bridge, §14) and build `biko-swift` into `BikoCore.xcframework`.
- [x] A SwiftUI app shell with the same layout as the web.
- [x] A TextKit 2 editor following the same rules (§12), checked against the shared markdown fixtures.
- [x] Keychain storage of the account key behind Touch ID after the first password sign-in.
- [x] Background sync; a share extension for saving into bikō.
- [ ] Signed and notarized builds. *Signed: `make -C apple app` signs with the project's self-signed "Biko" certificate (in the login keychain since 2026-11-21), so the designated requirement stays the same across rebuilds, and the release build meets notarization's requirements (hardened runtime, no debug entitlements, strict signature). Not notarized: that needs a Developer ID certificate and a notarytool profile, then `make -C apple app CONFIG=release CODESIGN_IDENTITY=<hash> && make -C apple notarize NOTARY_PROFILE=<profile>`.*

### Stage 4: Sharing and multiplayer

Multi-device live editing already works from stage 1. This stage adds other accounts.

- [x] Shared spaces: invite by username; owner, editor and viewer roles.
- [x] Key verification: a short safety code both people compare (trust on first use, with a warning if a key changes).
- [x] Key rotation when a member leaves (§6.4).
- [x] Live cursors with names (§8.7), and authorship in history.

### Stage 5: Hardening

- [x] Optional Secret Key mixed into key derivation, so a stolen database can't be brute-forced even against weak passwords.
- [x] Signed edits (Ed25519), so members of a shared space can't forge each other's history.
- [ ] External crypto review. *Needs outside reviewers; the specs in `spec/` and the vectors are what they would review.*
- [x] Reproducible web builds with a published hash per release.

---

## 4. Architecture

```
 YOUR DEVICES (plaintext + keys)        ┆        BIKO SERVER (ciphertext only)
                                        ┆
 ┌─────────── Web app ───────────┐      ┆       ┌──────────── biko-server ────────────┐
 │ React UI · CodeMirror 6       │      ┆       │ REST API · WebSocket relay          │
 │ biko-core (WASM)              │◀────────────▶│ sessions · roles · seq numbers      │
 └───────────────────────────────┘ sealed edits │ embedded web build                  │
 ┌─────────── Mac app ───────────┐ sealed blobs └───────┬─────────────────┬───────────┘
 │ SwiftUI · TextKit 2           │      ┆               │ rows            │ bytes
 │ biko-core (Swift bindings)    │◀─────┆─────▶  ┌──────▼──────┐   ┌──────▼──────┐
 └───────────────────────────────┘      ┆        │   SQLite    │   │ blob folder │
                                        ┆        └─────────────┘   └─────────────┘
                              encryption boundary
```

### 4.1 Repository layout

```
biko/
  rust/            # the Cargo workspace
    biko-core/     # crypto, envelope formats, CRDT documents, sync engine, protocol types. No I/O.
    biko-server/   # axum HTTP + WebSocket, SQLite, blob folder, admin CLI, embedded web build
    biko-wasm/     # wasm-bindgen wrapper around biko-core for the web app
    biko-swift/    # Swift bindings → BikoCore.xcframework (stage 3)
  web/             # React, Vite, TypeScript, Tailwind, Jotai, Wouter, CodeMirror 6
  apple/           # SwiftUI app, macOS first (stage 3)
  spec/            # envelope + protocol + markdown spec, threat model, test vectors, fixtures
  .agents/         # working notes; docs/ holds this plan and the decision records behind it
```

### 4.2 biko-core

biko-core owns everything that must behave identically on every platform:

- Key hierarchy, sealing and opening, padding (§6).
- The OPAQUE client (opaque-ke) for login and password changes.
- CRDT documents: index, note, settings (§7).
- The sync engine: per-log state, outbox, catch-up, snapshots, rollback detection (§8).
- Protocol types for REST bodies and WebSocket frames, defined once with serde.
- Title derivation and markdown helpers shared by both editors (heading detection, list continuation).

biko-core does no I/O. The host supplies two small interfaces:

- `Storage`: get, put, delete and scan over namespaced keys. IndexedDB on the web, SQLite (GRDB) on the Mac.
- `Transport`: HTTP requests and a WebSocket. `fetch` and `WebSocket` on the web, URLSession on the Mac.

Expensive work (Argon2 during login, bulk decryption on first sync) runs off the UI thread: in a Web Worker on the web, a background task on the Mac.

### 4.3 biko-wasm API (sketch)

```ts
const biko = await Biko.init({ storage, transport });

await biko.signUp({ username, password, invite });
await biko.signIn({ username, password, stayUnlocked });
biko.lock();

biko.spaces.list(): SpaceSummary[];               // id, name, order
biko.spaces.create(name): SpaceId;
biko.tree(spaceId): TreeNode[];                    // id, parent, kind, title, position
biko.tree.on(spaceId, cb);                         // fires on local or remote change

const note = biko.openNote(spaceId, noteId);
note.text(): string;
note.applyLocal(changes: { from: number; to: number; insert: string }[]);
note.onRemote(cb: (changes) => void);             // feeds CodeMirror transactions
note.close();
```

The exact surface is settled during stage 0. React talks to it through Jotai atoms, never directly from components.

## 5. Stack

| Layer   | Choice                                                                                     | Notes                                                                                                                                                                               |
| ------- | ------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Web UI  | React, Vite, TypeScript, Tailwind                                                          | React never re-renders the editor: one component mounts a CodeMirror view in a ref and talks to it through transactions. The editor theme reads the same CSS variables as Tailwind. |
| State   | Jotai                                                                                      | UI state: current space, open note, view mode, sidebar. Atoms subscribe to biko-core events, so a remote change to the tree updates one atom.                                       |
| Routing | Wouter                                                                                     | `/signin`, `/signup`, `/:space/:note?`. URLs carry random IDs only, never titles, because a reload sends the path to the server.                                                    |
| Editor  | CodeMirror 6, Lezer markdown                                                               | §12                                                                                                                                                                                 |
| Core    | Rust → WASM via wasm-bindgen                                                               | §4.2                                                                                                                                                                                |
| Server  | axum, tokio, tower-http, sqlx (SQLite), governor, tracing, rust-embed                      | §10                                                                                                                                                                                 |
| Crypto  | opaque-ke, argon2, chacha20poly1305, hkdf, sha2, blake3, x25519-dalek, ed25519-dalek, hpke | §6                                                                                                                                                                                  |
| CRDT    | Loro (lean) or Yrs                                                                         | Chosen in stage 0                                                                                                                                                                   |
| Wire    | serde_json for REST, postcard for socket frames                                            | §11                                                                                                                                                                                 |
| Mac     | SwiftUI, TextKit 2, GRDB, UniFFI or swift-bridge                                           | Stage 3                                                                                                                                                                             |
| Tooling | Bun, Biome, Vitest, Playwright, cargo-deny                                                 |                                                                                                                                                                                     |

## 6. Security model

### 6.1 Threats

**We defend against:**

- A compromised or curious server operator reading content or structure.
- A stolen copy of the database or data folder.
- Network attackers (TLS everywhere; content is sealed anyway).
- The server swapping, reordering or replaying ciphertext between notes, spaces or epochs.
- The server rolling a log back to an older state (detected and warned, §8.5).

**Out of scope:**

- A device that's compromised while unlocked.
- A malicious server shipping malicious JavaScript to the web app. Narrowed with a strict CSP, no third-party scripts and published build hashes; the signed Mac app is the stronger option.
- Availability: the server can refuse service or withhold recent edits.
- Traffic analysis beyond the padding below.

### 6.2 What the server can and can't see

| Server sees                                                                           | Server never sees                                |
| ------------------------------------------------------------------------------------- | ------------------------------------------------ |
| Usernames and account IDs                                                             | Passwords, or anything that can unwrap a key     |
| OPAQUE records (attackable only by guessing passwords one at a time through Argon2id) | Space names, folder names, the shape of the tree |
| The account key, wrapped by the password                                              | Note titles, text, tags, links                   |
| Space IDs, members, roles, key epochs                                                 | Which log is a note, an index or the settings    |
| Counts of spaces, logs, blobs                                                         | Attachment names, types, image dimensions        |
| Sizes rounded up to padding buckets                                                   | Search queries                                   |
| Timing of edits, the session and IP behind them                                       | What any edit changed                            |
| Public keys                                                                           | Device labels (sealed)                           |

### 6.3 Key hierarchy

```
password ──OPAQUE login──▶ export_key ──HKDF──▶ password_wrap_key
                                                  │ unwraps
                                                  ▼
                                          account_key  (random 256-bit, server stores it wrapped)
                                                  │ decrypts
                                                  ▼
                                  identity keys: X25519 (HPKE) + Ed25519
                                                  │ open (HPKE)
                                                  ▼
                                  space_key[epoch]  (random 256-bit, one per space per epoch)
                                                  │ HKDF
                         ┌────────────────────────┼─────────────────────────┐
                         ▼                        ▼                         ▼
                   content_key              presence_key            (attachment file keys are
           (index, notes, snapshots)     (live cursors, §8.7)        random, stored in manifests)
```

- **Account key.** Generated at signup. Sealed under `password_wrap_key` with associated data `"biko/v1/account-key" ‖ account_id`. A password change re-wraps this one key; nothing else is re-encrypted.
- **Identity keys.** Generated at signup. Private halves sealed under the account key. Space keys are sealed to your own X25519 key from day one, so sharing in stage 4 is the same operation aimed at someone else.
- **Space keys.** Random per space per epoch. The keyring holds one HPKE-sealed copy per member per epoch, with `info = "biko/v1/space-key" ‖ space_id ‖ epoch`.
- **Derived keys.** `content_key = HKDF(space_key, "biko/v1/content")` and `presence_key = HKDF(space_key, "biko/v1/presence")`.
- **Attachment file keys.** Random per attachment, stored in the attachment manifest inside the index. This allows sharing a single file later.
- **Settings space ID.** `HKDF(account_key, "biko/v1/settings-space")`, truncated to 16 bytes. The client recomputes it, and the server sees an ordinary space ID.

### 6.4 Rotation

When a member is removed or leaves (stage 4), the owner's client creates epoch `n+1`, seals it to the remaining members it added (with the keys it pinned for them), signs each sealed key, and posts it; if that fails it stays pending and is retried. New writes use the newest epoch; old entries stay readable under their own epochs. A removed member keeps whatever they already synced. Clients use only keys their space's owner signed ([spec/envelope.md](../../spec/envelope.md) §8.4).

### 6.5 Primitives

| Job         | Choice                                                                   | Why                                                                                                                       |
| ----------- | ------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------- |
| Login       | OPAQUE (opaque-ke 3.x): Ristretto255 OPRF and key exchange, Argon2id KSF | The server never receives the password or a hash of it, and login gives the client an export key the server never learns. |
| Sealing     | XChaCha20-Poly1305                                                       | Random 192-bit nonces are safe across devices without coordinated counters.                                               |
| Key sealing | HPKE (RFC 9180): DHKEM(X25519), HKDF-SHA256, ChaCha20-Poly1305           | The standard way to seal a key to a public key.                                                                           |
| Signatures  | Ed25519                                                                  | Identity now, signed edits in stage 5.                                                                                    |
| Derivation  | HKDF-SHA256                                                              | One labelled sub-key per purpose.                                                                                         |
| Blob IDs    | BLAKE3 of the ciphertext                                                 | The server can verify uploads; clients verify downloads against the ID they followed.                                     |
| Argon2id    | Parameters fixed in stage 0 (starting point m = 64 MiB, t = 3, p = 1)    | About 1 s client-side at most.                                                                                            |

### 6.6 Envelope format (v1)

Every sealed object has the same layout:

| Offset | Size | Field                              |
| ------ | ---- | ---------------------------------- |
| 0      | 1    | `version` = `0x01`                 |
| 1      | 4    | `epoch`, u32 big-endian            |
| 5      | 24   | `nonce`                            |
| 29     | n    | ciphertext of the padded plaintext |
| 29 + n | 16   | Poly1305 tag                       |

The padded plaintext is `u32 length ‖ payload ‖ zero bytes`. The object's kind isn't in the header, so the server can't tell kinds apart. It goes into the associated data instead:

| Kind             | Associated data                                                                              |
| ---------------- | -------------------------------------------------------------------------------------------- |
| Log entry        | `"biko/v1/entry" ‖ space_id ‖ log_id ‖ epoch ‖ version`                                      |
| Snapshot         | `"biko/v1/snapshot" ‖ space_id ‖ log_id ‖ covered_seq ‖ epoch ‖ version`                     |
| Attachment chunk | `"biko/v1/chunk" ‖ space_id ‖ attachment_id ‖ chunk_index ‖ version` (file key, so no epoch) |
| Presence         | `"biko/v1/presence" ‖ space_id ‖ log_id ‖ epoch ‖ version`                                   |

Associated data stops the server moving a sealed object to another note, space, position or epoch. Blobs are also content-addressed, so a substituted blob fails its hash check before decryption.

### 6.7 Padding

- **Log entries:** padded to the next of 256 B, 1 KiB, 4 KiB, 16 KiB, 64 KiB. Anything bigger becomes a blob, and the entry references it.
- **Blobs** (snapshots, attachments): split into 1 MiB chunks; the last chunk is padded with Padmé (at most about 12% overhead).

### 6.8 Sessions and device unlock

- Session tokens: 32 random bytes, base64url, sent as `Authorization: Bearer`, stored server-side as SHA-256. One per device. They expire after 30 days unused and can be revoked from the device list.
- Device labels (such as "Safari on this Mac") are sealed under the account key, so only the account owner can read the device list.
- **Web:** keys live in memory. "Stay unlocked on this device" (off by default) keeps the session token and the account key in IndexedDB, wrapped by a non-extractable WebCrypto key, so a reload doesn't ask for the password. Lock and sign out wipe both.
- **Mac:** after the first password sign-in, the account key goes into the Keychain behind Touch ID.
- Changing the password revokes every other session.

## 7. Data model

### 7.1 Server objects

The server knows three kinds of thing. Everything meaningful lives inside them, encrypted.

| Object | What the server stores                                                         | What's inside, encrypted                                    |
| ------ | ------------------------------------------------------------------------------ | ----------------------------------------------------------- |
| Space  | Random 16-byte ID, members, roles, key epochs, sealed keyrings                 | The space key, sealed to each member                        |
| Log    | Random 16-byte ID, ordered entries with sequence numbers, a checkpoint pointer | CRDT updates for one document: a space's index, or one note |
| Blob   | BLAKE3 ID, padded size                                                         | A snapshot, a large update, or one attachment chunk         |

A space's index log ID is `HKDF(space_key[0], "biko/v1/index-log")`, truncated to 16 bytes, so the server can't single it out. Every other log ID is random.

### 7.2 Spaces

A space is a separate collection of notes with its own key, index and tree. Switching spaces swaps the whole sidebar. A space's name lives in its index, so it travels with the space when shared. Deleting a space deletes every log and blob in it.

Every account also has a hidden settings space (§6.3) holding:

- `spaces`: the order of the account's spaces (a movable list of space IDs).
- `prefs`: view mode default, sidebar width and similar.
- `last_open`: the last open note per space.
- `pins`: per space, the pinned notes and folders in order (a mergeable movable list of node IDs), so pins follow the account to every device.
- `seen`: per note log, the newest sequence number this account has looked at. A note is unread when its log's newest entry is someone else's and past this mark. Opening and closing a note move it, and only forward.

### 7.3 Index document (one per space)

```
meta: Map
  name: String                         # the space's name
  sort: String?                        # the top level's sort order (below)
  template_title, template_body: String?  # new notes' template (below)

tree: MovableTree                      # concurrent moves can't form a loop
  node data: Map
    kind: "folder" | "note"
    name: String                       # fallback title / folder name
    heading: String?                   # cached leading "# heading" of the note, if any
    note_log: LogId                    # notes only
    created_at, updated_at: i64        # ms since epoch
    trashed_at: i64?                   # set when moved to trash
    sort: String?                      # folders: manual, name_asc, name_desc,
                                       #   created_desc, created_asc, changed_desc
    template_title, template_body: String?  # folders: what a new note starts as

attachments: Map<AttachmentId, Manifest>
  Manifest:
    name: String, mime: String, size: u64
    chunks: [BlobId]                   # in order
    file_key: [u8; 32]
    image: { width, height }?

versions: Map<LogId, Map<seq, String>>  # named versions of each note; a name ends its session
```

A folder's `sort` and template apply to the folders inside it too, unless one sets its own; `meta` holds the workspace's, which applies above every folder (manual order and a blank note when nothing is set). A blank template set nearer stops one further up. Folders always list before notes, and biko-core returns the tree already in each folder's order, so every client agrees. Templates fill in placeholders when a note is made, on the device's clock: `{date}`, `{time}`, `{weekday}`, `{folder}`, `{workspace}`, `{cursor}` (where the caret starts), and Moment's date tokens alone or together (`{YYYY}-{MM}-{DD}`, `{dddd, MMMM Do}`, `{date:[Week] W}`); anything else in braces stays as written (`biko_core::template`).

A note's last change (who and when) isn't stored in the index: it's the author and time of its log's newest entry, which are already signed. Word counts and previews are computed from the decrypted notes on the device.

### 7.4 Note document (one per note)

```
body: Text                             # the markdown, nothing else
```

Images and files are ordinary markdown links to `attachment:<id>`, such as `![Sketch](attachment:01JD8Q3VZ5)`. Export rewrites them to relative paths such as `attachments/sketch.png`.

### 7.5 Titles

- **Rule:** if the first non-blank line of the body is a level-1 heading (`# Groceries`), its text (inline markdown stripped) is the title. Otherwise the node's `name` is. If both are empty, the title is "Untitled".
- **Cache:** whenever a client edits a note and its derived heading changes, it updates `heading` in the index, so the sidebar loads without opening every note. Any client that opens a note fixes a stale cache.
- **Rename:** renaming from the sidebar edits the heading line in the body when there is one, and sets `name` when there isn't. The title has one source of truth.
- **Heading removed:** when a note loses its leading heading, the client copies the last heading into `name`, so the title doesn't jump back to something old. Emptying the heading (leaving `# `) clears `name` instead: the note is Untitled again.
- **New notes** start with an empty title line and the name "Untitled", or as their folder's template fills them in.
- **Export** uses the title as the filename (sanitized, de-duplicated within a folder).

### 7.6 Trash

Moving to trash sets `trashed_at`; the node vanishes from the tree and appears in the trash. Restoring clears it. After 30 days, any client purges the note: it removes the node, deletes the log, and cleans up blobs nothing references any more.

## 8. Sync

### 8.1 How an edit travels

1. The user types. CodeMirror produces a change, biko-core applies it to the note's CRDT, and the screen updates immediately.
2. biko-core batches changes: it flushes 300 ms after the last keystroke, and at least every 2 s during continuous typing. It encodes one CRDT update, pads it and seals it with the space's content key under the newest epoch.
3. The entry goes into the outbox (persisted), then out over the WebSocket with a client entry ID.
4. The server checks the session and role, assigns the log's next sequence number, stores it, acknowledges, and forwards it to every other connected device subscribed to that space.
5. Receiving devices open it, import it into their copy, and the editor applies the remote changes around the local cursor.

### 8.2 Per-log client state

For every log, biko-core keeps `last_seq` (highest sequence seen), the decrypted CRDT document, and the outbox of unacknowledged entries. All of it is persisted through `Storage`; the cache holds sealed bytes plus CRDT state sealed under the account key.

### 8.3 Catch-up and offline

- On connect, the client subscribes to each space with its last cursor. If the server is ahead, it answers `changed`, and the client fetches over REST: `changes`, then `entries?after=last_seq` for each log that moved.
- The outbox flushes on reconnect. Appends are idempotent by client entry ID, so retries never duplicate.
- Order doesn't matter to the CRDT; offline edits merge on arrival.

### 8.4 Snapshots and checkpoints

- When a log has more than 500 entries or 256 KiB of entries past its checkpoint, any client that has it open writes a snapshot: it seals the CRDT state as a blob and sets the checkpoint to `(seq, blob_id)`.
- The server only accepts a checkpoint whose sequence number is at least the current one, so racing clients are harmless.
- New devices load the snapshot and the entries after it. Old entries are kept for history. Trimming history is a later, explicit action.

### 8.5 Rollback detection

If the server ever reports a log head below the client's `last_seq`, or omits a log the client knows, the client keeps its local state, stops writing to that space, and warns the user. A server can withhold data, but it can't silently roll it back. Each space is checked against a full listing once per session, which also refetches anything the device's cache has lost.

### 8.6 Blob cleanup

The server can't know which blobs are still referenced, so clients clean up. A client deletes a blob once nothing references it (no manifest and no checkpoint) and at least 7 days have passed since it was dereferenced. The grace period protects other devices that are mid-sync.

### 8.7 Presence (stage 4)

Cursor position, selection and display name, sealed with the presence key, are sent at most 10 times a second and relayed to other subscribers of the same space. Presence is never stored.

## 9. History and concurrent editing

### 9.1 History

- Every log entry is a point in history.
- The timeline groups entries into sessions: one author, no gap longer than 5 minutes.
- Preview checks out the CRDT at that point, read-only, with additions and deletions highlighted against the version before.
- Restore writes a new edit that makes the note match the old version. History is never rewritten, so a restore can be undone.
- The index has history too, which brings back deleted notes, renames and moves.

### 9.2 Concurrent editing

| Situation                                 | Result                                                                                |
| ----------------------------------------- | ------------------------------------------------------------------------------------- |
| Both type in one paragraph                | Both edits land where typed; each person's run of characters stays together           |
| Both change the same word                 | Both versions survive side by side; no conflict dialog; history shows each            |
| A device returns after a week offline     | Its edits merge like any others                                                       |
| Both move the same note                   | One move wins; the tree can't form a loop                                             |
| One retitles while another edits the body | Both apply; the title is the heading line, which merges as text                       |
| One deletes while another edits           | The note goes to trash with every edit intact; the editor shows a banner with Restore |
| Both rename a note without a heading      | The `name` register keeps one value (last writer wins)                                |

## 10. Server

### 10.1 Process

One binary, `biko-server`. It serves the REST API, the WebSocket and the embedded web build (rust-embed) on one port, and keeps all state in one data folder. TLS terminates at a reverse proxy such as Caddy; the server speaks plain HTTP on localhost. Live fan-out happens in memory.

Response headers on the web build: a strict `Content-Security-Policy` (`default-src 'self'`, no inline scripts, `wasm-unsafe-eval` for the WASM module, `connect-src 'self'`), plus `X-Content-Type-Options: nosniff`, `Referrer-Policy: no-referrer` and `Cross-Origin-Opener-Policy: same-origin`.

### 10.2 Data folder

```
data/
  biko.db                    # SQLite (WAL); biko.db-wal and biko.db-shm beside it
  server-setup.key           # OPAQUE server setup (OPRF seed + server keypair). Losing it breaks every login.
  blobs/<space_id>/<first two hex chars>/<blob_id>
```

### 10.3 SQLite schema (sketch)

```sql
create table accounts (
  id            blob primary key,           -- 16 random bytes
  username      text not null unique collate nocase,
  opaque_record blob not null,
  key_bundle    blob not null,              -- wrapped account key, identity public keys, wrapped private keys
  quota_bytes   integer,                    -- null = server default
  used_bytes    integer not null default 0, -- padded sizes
  created_at    integer not null
);

create table sessions (
  id           blob primary key,
  account_id   blob not null references accounts(id) on delete cascade,
  token_hash   blob not null unique,        -- sha256(token)
  label_sealed blob,                        -- device label sealed under the account key
  created_at   integer not null,
  last_seen_at integer not null
);

create table invites (
  code_hash  blob primary key,
  uses_left  integer not null,
  expires_at integer,
  created_at integer not null
);

create table spaces (
  id            blob primary key,
  current_epoch integer not null default 0,
  cursor        integer not null default 0, -- bumps on every append in the space
  created_at    integer not null
);

create table members (
  space_id   blob not null references spaces(id) on delete cascade,
  account_id blob not null references accounts(id) on delete cascade,
  role       text not null check (role in ('owner', 'editor', 'viewer')),
  added_at   integer not null,
  primary key (space_id, account_id)
);

create table keyring (
  space_id   blob not null,
  account_id blob not null,
  epoch      integer not null,
  sealed     blob not null,                 -- HPKE-sealed space key
  primary key (space_id, account_id, epoch),
  foreign key (space_id, account_id) references members(space_id, account_id) on delete cascade
);

create table logs (
  space_id        blob not null references spaces(id) on delete cascade,
  id              blob not null,
  head_seq        integer not null default 0,
  changed_cursor  integer not null,         -- spaces.cursor at the last append
  checkpoint_seq  integer,
  checkpoint_blob blob,
  primary key (space_id, id)
);

create table entries (
  space_id   blob not null,
  log_id     blob not null,
  seq        integer not null,
  client_id  blob not null,                 -- idempotency key from the client
  account_id blob not null,
  sealed     blob not null,
  created_at integer not null,
  primary key (space_id, log_id, seq),
  unique (space_id, log_id, client_id),
  foreign key (space_id, log_id) references logs(space_id, id) on delete cascade
);

create table blobs (
  space_id   blob not null references spaces(id) on delete cascade,
  id         blob not null,                 -- blake3(ciphertext)
  size       integer not null,
  created_at integer not null,
  primary key (space_id, id)
);
```

### 10.4 Configuration and CLI

```
biko-server serve   --data <dir> --bind 127.0.0.1:8080 [--open-signup] [--quota 5GiB]
biko-server invite  --data <dir> [--uses 1] [--expires 7d]    # prints a one-time code
biko-server users list   --data <dir>
biko-server users delete --data <dir> <username>
biko-server backup  --data <dir> <dest>                       # VACUUM INTO + copy blobs and server-setup.key
```

Signup requires an invite code unless the server runs with `--open-signup`. Invite codes are stored hashed.

### 10.5 Limits

| Limit                      | Default                                              |
| -------------------------- | ---------------------------------------------------- |
| Sealed entry               | 64 KiB (larger updates go to a blob)                 |
| Blob chunk                 | 1 MiB of plaintext before sealing                    |
| Quota per account          | 5 GiB of padded bytes; configurable, `0` = unlimited |
| `login/start`              | 10 per minute per username, 30 per minute per IP     |
| `signup/*`                 | 5 per hour per IP                                    |
| Presence                   | 10 messages per second per connection                |
| Pending OPAQUE login state | 60 s                                                 |
| Username                   | 3–32 chars, `[a-z0-9_-]`, case-insensitive, unique   |

## 11. API

All paths sit under `/v1`. REST bodies are JSON with byte fields as unpadded base64url; blob bodies are raw `application/octet-stream`. Errors are `{"error": "<code>", "message": "<text>"}` with a matching HTTP status. Every request except signup and login carries `Authorization: Bearer <token>`.

### 11.1 Endpoints

| Method                 | Path                                             | Purpose                                                                                                                                                    | Stage |
| ---------------------- | ------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------- | ----- |
| **Auth**               |                                                  |                                                                                                                                                            |       |
| POST                   | `/auth/signup/start`                             | `{username, invite, registration_request}` → `{registration_response}`. Checks the invite without consuming it. `409 username_taken`, `403 invite_invalid` | 1     |
| POST                   | `/auth/signup/finish`                            | `{username, invite, registration_upload, key_bundle}` → `{account_id, session_token}`. Consumes the invite                                                 | 1     |
| POST                   | `/auth/login/start`                              | `{username, credential_request}` → `{login_id, credential_response}`. Unknown usernames get an indistinguishable fake response                             | 1     |
| POST                   | `/auth/login/finish`                             | `{login_id, credential_finalization}` → `{session_token, account_id, key_bundle}`                                                                          | 1     |
| POST                   | `/auth/password/start`                           | `{registration_request}` → `{registration_response}`                                                                                                       | 1     |
| POST                   | `/auth/password/finish`                          | `{registration_upload, wrapped_account_key}` → `204`. Swaps both atomically and revokes other sessions                                                     | 1     |
| POST                   | `/auth/logout`                                   | End this session                                                                                                                                           | 1     |
| GET                    | `/sessions`                                      | `[{id, label_sealed, created_at, last_seen_at, current}]`                                                                                                  | 1     |
| PUT                    | `/sessions/current`                              | `{label_sealed}`                                                                                                                                           | 1     |
| DELETE                 | `/sessions/{id}`                                 | Sign a device out                                                                                                                                          | 1     |
| **Account and spaces** |                                                  |                                                                                                                                                            |       |
| GET                    | `/me`                                            | `{account_id, username, used_bytes, quota_bytes, key_bundle}`                                                                                              | 1     |
| GET                    | `/spaces`                                        | `[{id, role, current_epoch, keyring: [{epoch, sealed}]}]`                                                                                                  | 1     |
| POST                   | `/spaces`                                        | `{id, sealed_key}` creates a space at epoch 0 with you as owner                                                                                            | 1     |
| DELETE                 | `/spaces/{s}`                                    | Owner only. Deletes every log and blob in it                                                                                                               | 1     |
| GET                    | `/users/{username}/keys`                         | `{account_id, x25519_public, ed25519_public}`                                                                                                              | 4     |
| POST                   | `/spaces/{s}/members`                            | `{account_id, role, keyring: [{epoch, sealed}]}`                                                                                                           | 4     |
| DELETE                 | `/spaces/{s}/members/{account}`                  | Remove a member; the client then posts a new epoch                                                                                                         | 4     |
| POST                   | `/spaces/{s}/keys`                               | `{epoch, sealed: [{account_id, sealed}]}`                                                                                                                  | 4     |
| **Logs**               |                                                  |                                                                                                                                                            |       |
| GET                    | `/spaces/{s}/changes?cursor=N`                   | `{cursor, logs: [{id, head_seq, checkpoint: {seq, blob_id} \| null}]}` for logs changed after N                                                            | 1     |
| GET                    | `/spaces/{s}/logs/{l}/entries?after=N&limit=500` | `{head_seq, entries: [{seq, sealed}]}`                                                                                                                     | 1     |
| POST                   | `/spaces/{s}/logs/{l}/entries`                   | `{entries: [{client_id, sealed}]}` → `{seqs}`. Creates the log on first append; repeats return the original seq                                            | 1     |
| PUT                    | `/spaces/{s}/logs/{l}/checkpoint`                | `{seq, blob_id}`. Rejected if `seq` is below the current checkpoint                                                                                        | 1     |
| DELETE                 | `/spaces/{s}/logs/{l}`                           | Purge a log                                                                                                                                                | 1     |
| **Blobs**              |                                                  |                                                                                                                                                            |       |
| POST                   | `/spaces/{s}/blobs/missing`                      | `{ids}` → `{missing}`                                                                                                                                      | 1     |
| PUT                    | `/spaces/{s}/blobs/{id}`                         | Raw bytes. `422` if the BLAKE3 hash doesn't match, `413` if too large, `507` if over quota                                                                 | 1     |
| GET                    | `/spaces/{s}/blobs/{id}`                         | Raw bytes, `Cache-Control: immutable`                                                                                                                      | 1     |
| DELETE                 | `/spaces/{s}/blobs/{id}`                         | Client-driven cleanup                                                                                                                                      | 2     |

Viewers (stage 4) may read but not append, checkpoint, upload or delete. Only owners manage members, keys and space deletion.

### 11.2 WebSocket `/v1/ws`

Binary frames, postcard-encoded `ClientMsg` and `ServerMsg` enums from biko-core. The web app never parses frames itself.

| Direction | Message         | Fields                                                                                        |
| --------- | --------------- | --------------------------------------------------------------------------------------------- |
| C → S     | `Hello`         | `token`, `client_version`                                                                     |
| S → C     | `Welcome`       | `account_id`, `server_version` (or close with code 4001 if the token is bad)                  |
| C → S     | `Subscribe`     | `[(space_id, cursor)]`                                                                        |
| C → S     | `Append`        | `space_id`, `log_id`, `client_id`, `sealed`                                                   |
| S → C     | `Ack`           | `client_id`, `seq`                                                                            |
| S → C     | `Nack`          | `client_id`, `error`                                                                          |
| S → C     | `Entry`         | `space_id`, `log_id`, `seq`, `sealed` (to everyone subscribed except the author's connection) |
| S → C     | `Changed`       | `space_id`, `cursor` (catch up over REST)                                                     |
| C → S     | `Presence`      | `space_id`, `log_id`, `sealed` (stage 4)                                                      |
| S → C     | `Presence`      | `space_id`, `log_id`, `account_id`, `sealed` (stage 4)                                        |
| both      | `Ping` / `Pong` | every 30 s                                                                                    |

## 12. Editor

### 12.1 Model

A note is a string of markdown, and both views edit that string through one CodeMirror editor state. Rendered and markdown are two extension sets swapped through a compartment. Switching changes neither the document, the cursor nor the undo history.

- **Raw view:** the same text in mono, one size on a fixed line, every marker shown (faint, heading markers in the accent), numbered lines, and no widgets. With authors on (⌘⇧B), a strip in the last writer's colour beside each line. Split view (⇧⌘E) shows raw and rendered side by side, scrolling line for line.
- **Rendered view:** the same text with decorations. Markers are hidden, headings are sized, tasks are checkboxes, images and files are embeds, links are clickable, code is highlighted.

### 12.2 Why CodeMirror

- **Its document is plain text.** Tree-based editors (ProseMirror, Tiptap, Lexical, Slate) treat markdown as an import and export format, and every round trip re-serializes it. CodeMirror edits the markdown itself.
- **Decorations give live preview without touching the text:** mark decorations for styling, replace decorations for hiding markers and inserting widgets, and atomic ranges so the cursor steps over hidden markers. Obsidian's live preview is built this way.
- **Lezer** is incremental, supports GFM, and gives exact source ranges, which the reveal rule needs.
- **Transactions are inserts and deletes at offsets,** which map directly onto CRDT text operations.
- **Solved groundwork:** IME composition, mobile input, bidirectional text, accessibility, viewport rendering for long notes, search, keymaps.
- **MIT, mature and maintained.**
- **Cost:** it's a decorated text editor, not a block editor. Tables need a custom grid widget that writes back to pipe syntax, and drag-to-reorder blocks would be custom work.

### 12.3 Reveal rule

A construct's markers (`**`, `` ` ``, `- [ ] `, `[`/`](url)`, and so on) are shown while the selection touches the marker range, edges included, and the editor has focus; otherwise they're hidden, so a note just opened, or read while working in the margins, shows none. A heading's `#`s show while the selection is anywhere on the heading. Hidden markers are atomic ranges. Typing `**` therefore shows faint markers while the cursor sits against them, and hides them once the cursor moves on. Backspace right after a revealed marker deletes it like any text.

Revealing never moves the text it belongs to. A heading's `#`s hang in the left gutter, out of the line's flow, in the heading's own face and size, faint and on its baseline, and fade in (0.15 s) rather than being inserted. A quote's `>` hangs left of its text the same way. List items hang: the marker (bullet, number or checkbox) sits in a 22 px column of its own, the text starts after it and wrapped lines line up with the text, and each level of nesting steps in by one column, whatever the source's indentation, which is hidden along with the spaces after the marker. Shown, a bullet's `-` sits where its dot was, and a task's `- [ ]` and a long number end at the column's edge and hang left of it. Inline markers (`**`, `` ` ``, link brackets) do push their line's text aside.

### 12.4 Markdown dialect

Pinned in `spec/markdown.md`, with shared fixtures that both editors must pass:

- CommonMark 0.31.
- GFM: tables, task lists, strikethrough, extended autolinks.
- `attachment:<id>` URLs in links and images.
- Raw HTML renders as literal text, never as HTML.
- Links open only for `http:`, `https:`, `mailto:` and `attachment:`. Nothing else is clickable.

### 12.5 Input behaviour

| Input                              | Effect                                               |
| ---------------------------------- | ---------------------------------------------------- |
| `#`…`######` + space at line start | Heading (plain text; the decoration does the rest)   |
| `- `, `* `, `+ `, `1. `            | List item; `- [ ] ` is a task                        |
| Enter in a list, task or quote     | Continues it; Enter on an empty item ends it         |
| Tab / Shift-Tab in a list          | Indent / outdent                                     |
| Click a checkbox                   | Toggles `[ ]` ↔ `[x]` in the text                    |
| `#` typed on an empty title line   | Replaces New note's `# `, so `# Plan` and `## Plan` type as written |
| ⌘B / ⌘I                            | Wrap the selection in `**` / `*` (or unwrap)         |
| ⇧⌘K                                | Wrap the selection as a link                         |
| Paste or drop an image or file     | Uploads an attachment and inserts its link (stage 2) |

### 12.6 Platforms

- **Web:** CodeMirror 6 with `@codemirror/lang-markdown` and Lezer's GFM extensions, plus our own decoration and widget extensions. A thin binding forwards transactions to `note.applyLocal` and applies `note.onRemote` changes as transactions annotated as remote, so they don't enter the local undo history.
- **Mac (stage 3):** TextKit 2, attributes driven by a markdown parse with source ranges, and the same reveal rule. It passes the same fixtures.
- **Undo** only undoes the local user's own changes, even when someone else is typing.

## 13. Interface

The interface is called **Console**: dense and keyboard-first, in the account's theme. One window: a tab strip on top, the note in the middle with its outline beside it, a status bar at the foot. There is no sidebar; the tree is reached through pins, Go to, the path in the status bar and folder tabs. [decisions/biko.md](decisions/biko.md) §2 is the full specification, with the tokens; this section is its summary.

### 13.1 Look

- **Ink:** a theme of six colours (page, ink, muted ink, accent, success, danger) from which every other colour is mixed, the same in both apps ([spec/themes.md](../../spec/themes.md)): ten presets named for places in Japan, Tokyo the default, or a custom theme copied and pasted as a 25-letter code, synced with the account's settings. The accent marks the caret, focus, the active view, checked tasks, heading markers in the raw view, pins and primary buttons. People wear one of seven colours chosen by account ID in biko-core, darker on a light page; you are always the accent. The original palette, a near-black page (#0F1012) with grey ink and an amber accent (#F5B544), is what the mixes were fitted to.
- **Type:** Inter for the interface and the note (15/25.5 px; H1 30 px, H2 18 px, H3 15 px, all 600), IBM Plex Mono for labels, metadata, the status bar, the raw view and code. Both ship with the apps (§14).
- **Measure:** a 680 px column (600 px of text), the outline 240–300 px beside it.

### 13.2 The window

- **Tab strip:** the workspace switcher (a workspace is what the code calls a space), pins, this device's tabs, the people in the note, Share, Go to (⌘K) and the account. Pins are synced across devices, per workspace, and don't close: a pinned note opens like a tab, with a dot when someone else changed it since you looked; a pinned folder is a launcher with its notes by last change and New note. Tabs are this device's working set, each with its own back and forward (on the web, the browser's Back and Forward); one holds a note, a folder, a note's history, Trash, Settings or Home, and closing the last leaves a fresh Home.
- **Status bar:** the outline toggle; the path, each folder a button that opens Browse (Miller columns from the workspace down); the last change ("jonas · 2m ago", which opens history); words; sync; RENDERED, RAW, SPLIT; Focus. Undo, offline, view-only, the server behind, quota and refused edits are status lines here, never toasts or banners.
- **Outline:** the note's headings, numbered by biko-core (1, 2, 2.1…), the section being read in the accent, a dot for each collaborator's cursor.
- **Focus (⌘.):** the bars go; a 2 px progress line and collaborators as ticks at the right edge stay. Esc or the pointer at an edge brings the bars back.
- **Following:** clicking a person's avatar follows their cursor, framed in their colour, until you scroll, click or press Esc.
- **Narrow windows:** under 1000 px the outline lays itself over the page on demand; under 720 px the strip keeps the switcher, the active tab, Go to and the account, and the status bar the path and the view switch.

### 13.3 Finding and organising

- **Go to (⌘K)** finds notes, folders, the open note's headings, text, commands and workspaces, and always ends with "Create note “…”". **Home** (⌘T) is Go to as a page, then a quiet strip of recent notes and pins, and the workspace to work in: two levels at a time, as Browse shows it, with New note and New folder above.
- **Browse** (a folder in the path) and Home show the workspace in two columns, never more: a folder and the one picked in it, at a fixed size, with ← and the path going back up, to the workspace itself. The path ends with the folder they're on, and beside it that folder's count and sort, and in Browse New note and New folder; drops onto a folder move into it, drops between rows arrange a folder sorted by hand.
- **Folder settings** (and the workspace's): the sort order, and what a new note starts as, inherited down the tree (§7.3).
- **Folder tabs** list subfolders and notes with previews, last changes, word counts and who's there; filter, sort, select several, move, pin, duplicate, delete. **Move** (⇧⌘M) is a palette of recent destinations and every folder; dragging onto a pin or a path segment moves too.
- **New note** (⌘N) makes a note in the folder you're in, from its folder's template or on an empty title line, says where it lives and who can see it, offers templates when blank, and is discarded if it's closed as it was made.
- **Trash** is a tab; the workspace's own history, under it, brings back what was deleted for good.

### 13.4 Screens

- **Sign in, sign up, lock:** the wordmark and one column of fields; sign-up's no-recovery warning sits in an amber box with "I understand".
- **History (⌘Y):** in the note's tab. The sections the picked version changed; the version with insertions marked and deletions struck; a timeline by day with named versions; restore asked in place, adding a version on top.
- **Share:** the workspace is shared: usernames, roles, safety codes, Copy link at the heading you're on.
- **Settings:** a tab: account, password, Secret Key, devices, storage, import, about.

### 13.5 Motion

Opening a note settles its first lines in; carets and flags move with their text; nothing else moves. Everything is instant under Reduce Motion.

### 13.6 Keyboard shortcuts

A browser keeps some chords for itself and never lets a page see them (⌘N, ⌘T, ⌘W, ⌘[ ⌘], ⌘Y, ⌘D, ⇧⌘C, ⇧⌘M, ⇧⌘B on a Mac; the same with Ctrl elsewhere). So the web app adds ⌥ (Alt) to the chords the Mac app takes plainly, from one table in `web/src/ui/keys.ts`. Elsewhere ⌘ reads Ctrl and ⌥ reads Alt, and a chord typed with AltGr is never taken as a shortcut.

| Mac app      | Web, Mac     | Action                                   |
| ------------ | ------------ | ---------------------------------------- |
| ⌘K           | ⌘K           | Go to                                    |
| ⌘N, ⇧⌘N      | ⌥⌘N, ⌥⇧⌘N    | New note, new folder, where you are      |
| ⌘T, ⌘W       | ⌥⌘T, ⌥⌘W     | New tab (Home), close tab                |
| ⌘[ ⌘]        | ⌥⌘[ ⌥⌘]      | Back, forward in the tab                 |
| ⌃Tab, ⌃⇧Tab  | ⌥⇧⌘] ⌥⇧⌘[    | Next, previous tab                       |
| ⌘P           | ⌘P           | Pin or unpin                             |
| ⇧⌘M          | ⌥⇧⌘M         | Move                                     |
| ⌘D           | ⌥⌘D          | Duplicate                                |
| ⇧⌘C          | ⌥⇧⌘C         | Copy link                                |
| ⌘Y           | ⌥⌘Y          | History                                  |
| ⌘E, ⇧⌘E      | ⌘E, ⇧⌘E      | Rendered or raw, split                   |
| ⇧⌘B          | ⌥⇧⌘B         | Authors in the raw view                  |
| ⌘\           | ⌘\           | Outline                                  |
| ⌘.           | ⌘.           | Focus                                    |
| ⌘F           | ⌘F           | Find in the note                         |
| ⌘⌫           | ⌘⌫           | Move to Trash (outside the text)         |
| ⌃1 – ⌃9      | ⌃1 – ⌃9      | Workspace 1–9                            |
| ⌘S           | ⌘S           | Send now (saving is continuous)          |
| ⌘B, ⌘I, ⇧⌘K  | the same     | Bold, italic, link                       |

## 14. Licenses

**bikō** is AGPL-3.0-only ([LICENSE](../../LICENSE)). Anyone who runs a modified copy for others, including a server or web app reached over the network, must offer those users its source.

**Dependency policy:** every licence must be compatible with AGPL-3.0, and none may constrain how bikō's own code is licensed. That means permissive licences plus MPL-2.0. MPL's copyleft applies file by file: changes to an MPL-licensed file would be shared under MPL, and bikō's code keeps its own licence. MPL-2.0 code may be combined with AGPL-3.0 code (MPL §3.3) unless a file carries MPL's "Incompatible With Secondary Licenses" notice. None of the current MPL dependencies do, and `cargo deny` can't detect the notice, so check each new MPL dependency by hand. CI fails on anything outside this allowlist unless it's listed below as an exception:

> MIT, ISC, BSD-2-Clause, BSD-3-Clause, Apache-2.0, Zlib, Unicode-3.0, CC0-1.0, Unlicense, 0BSD, BSL-1.0, BlueOak-1.0.0, MPL-2.0

Shipping MPL code in a binary (the Mac app, the WASM bundle) means saying where its source is; the app's acknowledgements do that. The Mac app also carries bikō's own licence text, as the AGPL requires of every copy.

- Rust: `cargo deny check licenses` with the allowlist in `deny.toml`. bikō's own crates are exceptions there, since they're AGPL-3.0-only.
- JS: a CI script (`web/scripts/licenses.mjs`) reads the licence of every installed package and fails on anything outside the allowlist.
- Crates offered as "MIT OR Apache-2.0" count as MIT.

**Worth knowing:**

| Dependency                                            | License               | Note                                                                                                                                                                                                                                        |
| ----------------------------------------------------- | --------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| UniFFI (stage 3)                                      | MPL-2.0               | File-level copyleft: only changes to UniFFI's own files would be published; our code keeps its licence. Chosen over swift-bridge.                                                                                                     |
| imbl, imbl-sized-chunks (via Loro)                    | MPL-2.0               | As above. Found by `cargo deny` in stage 0.                                                                                                                                                                                                 |
| xxhash-rust (via Loro)                                | BSL-1.0               | The Boost licence; permissive.                                                                                                                                                                                                              |
| lightningcss (Vite and Tailwind, build only)          | MPL-2.0               | Build tool; nothing of it ships.                                                                                                                                                                                                            |
| graceful-fs, lru-cache (build only)                   | BlueOak-1.0.0         | Permissive.                                                                                                                                                                                                                                 |
| curve25519-dalek, x25519-dalek, ed25519-dalek, subtle | BSD-3-Clause          | Permissive. `subtle` underlies nearly every Rust crypto crate.                                                                                                                                                                              |
| blake3                                                | CC0-1.0 or Apache-2.0 | Public-domain dedication                                                                                                                                                                                                                    |
| SQLite                                                | Public domain         | Bundled via libsqlite3-sys (MIT)                                                                                                                                                                                                            |
| wouter                                                | Unlicense             | Public-domain dedication                                                                                                                                                                                                                    |
| TypeScript, Playwright                                | Apache-2.0            | Build and test tools only                                                                                                                                                                                                                   |
| Inter, IBM Plex Mono (fonts)                          | OFL-1.1               | An exception for fonts only. The OFL governs the font files, never the software that uses them, and the fonts ship beside bikō's code as separate files, not combined with it, so the AGPL doesn't reach them. Vendored with their licences in `web/src/fonts` and `apple/Resources/Fonts`, not installed from npm. |

Everything else named in this plan is MIT, or dual MIT/Apache-2.0. TLS lives in the reverse proxy, so it adds no dependency.

## 15. Decision log

| Date       | Decision                                                                                      |
| ---------- | --------------------------------------------------------------------------------------------- |
| 2026-11-20 | Build the web app and Rust server first; macOS next; iOS set aside.                           |
| 2026-11-20 | Zero-knowledge server: sealed logs and blobs, padded sizes, no plaintext metadata.            |
| 2026-11-20 | Notes are CRDT edit logs rather than fixed 8 KB chunk chains; size hiding comes from padding. |
| 2026-11-20 | Markdown text is the only document; both views edit it. CodeMirror 6 on the web.              |
| 2026-11-20 | Server storage is SQLite plus a blob folder: one binary, one data folder.                     |
| 2026-11-20 | Login is username and password only (OPAQUE). No recovery keys, passkeys or email.            |
| 2026-11-20 | A leading `# heading` is a note's title; the name field is the fallback.                      |
| 2026-11-20 | Sidebar rename edits the heading when there is one.                                           |
| 2026-11-20 | Markers in the rendered view show while the cursor touches them.                              |
| 2026-11-20 | Spaces: separate trees with their own keys, switched from the foot of the sidebar (moved to the top of the left margin by Folio). |
| 2026-11-20 | Web stack: React, Vite, TypeScript, Tailwind, Jotai, Wouter.                                  |
| 2026-11-20 | Dependencies must be permissively licensed.                                                   |
| 2026-11-20 | Signup requires a server-issued invite code unless `--open-signup` is set.                    |
| 2026-11-21 | Loro, not Yrs: smaller updates, working history checkout, one library for text, tree and lists ([decisions/crdt.md](decisions/crdt.md)). |
| 2026-11-21 | Argon2id m = 128 MiB, t = 3, p = 1 for login: about 0.85 s at a 4× CPU slowdown ([decisions/login-cost.md](decisions/login-cost.md)). |
| 2026-11-21 | opaque-ke 4.0 (its current release) instead of 3.x. The other crypto crates are pinned to the generation opaque-ke and Loro use, so WASM carries one copy of each. |
| 2026-11-21 | biko-core's sync engine is sans-IO: it returns effects (HTTP, socket frames, storage writes, off-thread jobs, UI events) and the host performs them. No async bridging in WASM or Swift. |
| 2026-11-21 | The envelope's AEAD also authenticates its 5 header bytes, for every kind ([spec/envelope.md](../../spec/envelope.md) §3). |
| 2026-11-21 | Clients generate their account ID at signup, because the key bundle's associated data names it. |
| 2026-11-21 | During a detected rollback, editing continues on the device but nothing is sent; when a full listing shows the server caught up, the warning clears and the outbox flushes. |
| 2026-11-21 | Licence policy widened to permit MPL-2.0 (file-level copyleft never touches bikō's own licence), BSL-1.0 and BlueOak-1.0.0. |
| 2026-11-21 | UniFFI for the Swift bindings (the open question in §16), now that MPL-2.0 is allowed.          |
| 2026-11-21 | Split deployment: the web app can be deployed on its own (Cloudflare Pages), with biko-server at `--web-origin` serving only the API, so a compromised server can't change the code browsers run. The deploy job never runs the build's code and writes the CSP after the build ([deploy.md](deploy.md)). |
| 2026-11-21 | Bun replaces pnpm for installing packages and running scripts. Node stays the runtime for Vite, Vitest and Playwright, and is pinned for reproducible builds. |
| 2026-11-21 | The server embeds the web build with a generated `include_bytes!` table instead of rust-embed, whose folder interpolation pulled in extra dependencies. |
| 2026-11-21 | sqlx 0.9 with a plain `PRAGMA user_version` migrator, so the bundled SQLite is 3.54 (CVE-2026-119375). |
| 2026-11-21 | The web CSP allows inline style attributes (`style-src-attr 'unsafe-inline'`) and `blob:` images; style elements need a per-page nonce. |
| 2026-11-21 | Optional Secret Key: 128 random bits mixed into OPAQUE's password input with HKDF, written `M1-` plus 27 Crockford base32 characters with a check character, kept on each signed-in device. Adding or removing one is a password change ([spec/envelope.md](../../spec/envelope.md) §4.1). |
| 2026-11-21 | Signed edits: every entry carries the uploader's Ed25519 signature over its space, log, author and BLAKE3 hash. The server refuses bad signatures; clients check against pinned keys and show other edits as "Unverified author" in sessions of their own, still applied ([spec/envelope.md](../../spec/envelope.md) §8.6). |
| 2026-11-21 | A web build's hash is SHA-256 of its `sha256sum` manifest; the server reports it at `/v1/info` and CI builds twice to prove it reproducible. Build paths are remapped so no home folder ends up in the wasm or the Mac app ([spec/reproducible-builds.md](../../spec/reproducible-builds.md)). |
| 2026-11-21 | Mac signing: a self-signed certificate named "Biko" when it's in the login keychain (TCC grants survive rebuilds), ad hoc otherwise, a Developer ID for releases. Without a Team ID the Keychain asks once per build. |
| 2026-11-21 | Raw HTML in a note is plain text in both editors, with no tag colouring. Enter on an empty list item leaves a blank line, so what follows is a new paragraph. |
| 2026-11-21 | After an internal crypto review: every sealed space key carries its owner's signature and clients use only keys signed by the owner they pinned; sharing and rotation seal only to pinned keys (rotation only to members the owner added, retried until it goes through); changing the password needs a fresh password proof on the session; the settings space is never recreated ([spec/envelope.md](../../spec/envelope.md) §8.4, [spec/threat-model.md](../../spec/threat-model.md)). |
| 2026-11-21 | Each space checks itself against a full listing once per session, so a device's cache can't silently miss a log. |
| 2026-11-21 | Folio interface (§13): one white sheet with the tree and the note's controls in its margins, a contents page in place of quick open and search, no accent colour, Newsreader and Bodoni Moda bundled on both platforms (OFL-1.1, allowed for fonts). The markdown view keeps the note's fonts and shows its markers. |
| 2026-11-21 | Folio made to work the way it's used (§13.2, §13.7): web shortcuts that browsers let through (⌥ added where the browser keeps the chord); Hide margins the same at every width; folder carets and folders that stay open; drag with a level-true drop line, spring-loaded folders, a drop on Trash and Undo for moves; a new note opens on its title line and is discarded if left empty; revealed markers never move their text (§12.3); find in a note set as a ruled line; ⌘S sends now. |
| 2026-11-21 | Folio's tree made usable without knowing where to right-click: one menu per item, opened from a faint ⋯ on the pointed-at row as well as a right click and the menu key; a + on folders and a "New note" line in empty ones; folders named in place; Move to…; trash moves to the next note with Undo; Hide margins (⌘\) hides both margins until one is pointed at (§13.2). |
| 2026-11-25 | The product is called bikō, `biko` in identifiers ([decisions/biko.md](decisions/biko.md) §1). |
| 2026-11-25 | Console replaces Folio (§13, [decisions/biko.md](decisions/biko.md)): dark, Inter and IBM Plex Mono, one amber accent; tabs (per device) and synced pins in place of the tree; Go to and the Start page in place of the contents page; a status bar for the path, sync and every confirmation; folder tabs, Browse, the Move palette; raw view in mono and split view; Focus; following; history with named versions and a timeline. biko-core gained what it needed (§7.2–7.3), and the server nothing. |
| 2026-11-25 | The workspace stays the unit of sharing for now. Sharing a single folder or note (its own key, shown inside the tree) and view links are planned separately ([decisions/biko.md](decisions/biko.md) §4). |
| 2026-11-25 | Link is ⇧⌘K on both platforms, since ⌘K is Go to. |
| 2026-11-26 | Console cleanup: a heading's `#`s show anywhere on the heading, at its size; Browse and the Start page show two levels at a time; each folder (and the workspace) sets its sort order and a new-note template with date placeholders, kept in the index and inherited down the tree (§7.3, [decisions/biko.md](decisions/biko.md) §2.4). |
| 2026-11-29 | Planned: an embedded server for the Mac app, so it runs without a separate server. biko-server runs in the app's process, reached without a socket: HTTP effects go straight to its router, the WebSocket becomes in-memory channels into its hub. The engine and protocol don't change, and the data folder stays a normal server folder, so moving to a hosted server is a copy ([decisions/embedded.md](decisions/embedded.md)). |
| 2026-11-29 | Built: the Mac app keeps notes on *This Mac* or on *A server*, chosen at sign-in. biko-server gained an `embedded` module and a `web` feature, and its WebSocket loop runs over any frame stream. Sessions on the app's server never expire. Moving to a server (Phase 5) is still to come ([decisions/embedded.md](decisions/embedded.md) §5). |
| 2026-11-30 | bikō is AGPL-3.0-only, so modified servers and web apps offered to others stay open (§14). |
| 2026-11-30 | Getting back, so every control does something: the Start page is called Home, and Go to has it; on the web the browser's Back and Forward step the active tab (a step within a tab adds a browser entry, numbered, so popstate knows which way it went); closing the last tab leaves a fresh Home instead of reopening the note just closed; the workspace in Browse's path goes to the top, and ← and Up a level reach it. Home dropped its folder-settings button, and the columns their heads, which repeated the path and the controls beside them: the path now ends with the folder the columns are on, with its count and its one Sort menu beside it, and in Browse New note and New folder (§13.3). |
| 2026-12-01 | Themes ([spec/themes.md](../../spec/themes.md), [decisions/biko.md](decisions/biko.md) §2.1): six colours, every other mixed from them as fitted to the original palette; ten presets named for places in Japan, Tokyo the default; a custom theme, copied and pasted as a 25-letter code with a check; synced in the settings document (`theme`, `theme.custom`), shared by both apps through `spec/fixtures/themes.json`. Picked from the account menu, which the Mac gained, with a preview on hover and a 0.3 s ease. |
| 2026-12-02 | Editing pass: list items hang in a fixed marker column and nest a whole column per level, so revealing a marker or starting an item never moves text (§12.3); bare URLs and email addresses are links in both editors (GFM extended autolinks, found in biko-core as Lezer finds them); links are underlined in the accent. |
| 2026-12-02 | The wasm build reports one host (`x86_64-unknown-linux-gnu`) to Cargo, whose `-C metadata` otherwise carries the host triple into the wasm, so a Mac reproduces CI's web build hash. CI adds a macOS build to prove it ([spec/reproducible-builds.md](../../spec/reproducible-builds.md)). |

**Defaults chosen without discussion** (change freely): Bun and Biome; no Secret Key unless chosen at signup or in Settings; "Stay unlocked" off by default; sessions expire after 30 days unused; trash kept 30 days; blob cleanup after a 7-day grace period; snapshot after 500 entries or 256 KiB; 5 GiB default quota; username rules in §10.5; changing the password signs out other devices.

## 16. Open questions

| Question                                            | Lean                                                              | Settled by       |
| --------------------------------------------------- | ----------------------------------------------------------------- | ---------------- |
| Loro or Yrs?                                        | **Settled:** Loro ([decisions/crdt.md](decisions/crdt.md))                  | Stage 0 spike    |
| UniFFI or swift-bridge for the Mac bindings?        | **Settled:** UniFFI (MPL-2.0 is within the licence policy)        | Start of stage 3 |
| Unit of sharing: whole spaces, or single notes too? | Spaces first; single notes later via per-note keys                | Start of stage 4 |
