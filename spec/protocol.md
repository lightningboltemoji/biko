# Protocol (v1)

The contract between bikō clients and `biko-server`. Types live once, in `biko_core::protocol`. Byte-level formats are in [`envelope.md`](envelope.md).

## 1. Conventions

- Every path sits under `/v1`. REST bodies are JSON. Byte fields and identifiers are unpadded base64url. Blob bodies are raw `application/octet-stream`.
- Errors are `{"error": "<code>", "message": "<text>"}` with a matching status:

| Code                                                  | Status |
| ----------------------------------------------------- | ------ |
| `bad_request`, `invalid_username`                     | 400    |
| `unauthorized`, `login_failed`                        | 401    |
| `forbidden`, `invite_invalid`                         | 403    |
| `not_found`                                           | 404    |
| `username_taken`, `conflict`, `checkpoint_stale`      | 409    |
| `too_large`                                           | 413    |
| `hash_mismatch`                                       | 422    |
| `bad_signature`                                       | 422    |
| `rate_limited`                                        | 429    |
| `quota_exceeded`                                      | 507    |
| `internal`                                            | 500    |

- Every request except `info`, signup and login carries `Authorization: Bearer <token>`. A token is 32 random bytes, base64url; the server keeps only its SHA-256. A session expires after 30 days unused.
- Usernames are 3–32 characters of `[A-Za-z0-9_-]`, stored lowercase and compared case-insensitively.
- Non-members asking about a space get `404`, so a space ID's existence doesn't leak.

## 2. REST

### 2.1 Auth and devices

| Method | Path                     | Body → Response                                                                                                         |
| ------ | ------------------------ | ----------------------------------------------------------------------------------------------------------------------- |
| GET    | `/info`                  | → `{open_signup, server_version, protocol}`                                                                             |
| POST   | `/auth/signup/start`     | `{username, invite?, registration_request}` → `{registration_response}`. Checks the invite without consuming it.         |
| POST   | `/auth/signup/finish`    | `{username, invite?, account_id, registration_upload, key_bundle}` → `{account_id, session_token, session_id}`. Consumes the invite. |
| POST   | `/auth/login/start`      | `{username, credential_request}` → `{login_id, credential_response}`. Unknown usernames get a fake response.              |
| POST   | `/auth/login/finish`     | `{login_id, credential_finalization}` → `{session_token, session_id, account_id, key_bundle}`                            |
| POST   | `/auth/reauth`           | `{login_id, credential_finalization}` (from a fresh `login/start` for the same account) → `204`. Proves the password on this session for 10 minutes. |
| POST   | `/auth/password/start`   | `{registration_request}` → `{registration_response}`. `403` unless the session proved the password with `reauth` in the last 10 minutes. |
| POST   | `/auth/password/finish`  | `{registration_upload, wrapped_account_key}` → `204`. The same `reauth` rule. Swaps both at once, ends every other session and closes their sockets. |
| POST   | `/auth/logout`           | → `204`. Ends this session.                                                                                              |
| GET    | `/sessions`              | → `[{id, label_sealed?, created_at, last_seen_at, current}]`                                                             |
| PUT    | `/sessions/current`      | `{label_sealed}` → `204`. At most 1 KiB.                                                                                  |
| DELETE | `/sessions/{id}`         | → `204`. Signs a device out and closes its sockets.                                                                      |
| GET    | `/me`                    | → `{account_id, username, used_bytes, quota_bytes?, key_bundle}`. `quota_bytes` null means unlimited.                     |

The client chooses `account_id` and sends it in `signup/finish`, because the key bundle it uploads is sealed with associated data naming the account; a collision is `409`. Both login responses carry `session_id`, so a device can recognise itself in the device list.

A login's server state lives 60 seconds. `login/start` is limited to 10 a minute per username and 30 a minute per address; `signup/*` to 5 an hour per address. Behind a reverse proxy, run the server with `--trust-proxy` so the address comes from `X-Forwarded-For`.

### 2.2 Spaces and members

| Method | Path                            | Body → Response                                                                                                 |
| ------ | ------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| GET    | `/spaces`                       | → `[{id, role, current_epoch, owner: {account_id, username, x25519_public, ed25519_public}, keyring: [{epoch, sealed, sig}]}]`, the caller's own keyring entries. Clients use only keys signed by the pinned owner (envelope.md §8.4). |
| POST   | `/spaces`                       | `{id, sealed_key, sig}` → `201`. Epoch 0, the caller as owner; `sig` is the caller's keyring signature. `409` if the ID exists. |
| DELETE | `/spaces/{s}`                   | → `204`. Owner only. Deletes every log, entry and blob.                                                          |
| GET    | `/users/{username}/keys`        | → `{account_id, username, x25519_public, ed25519_public}`                                                        |
| GET    | `/spaces/{s}/members`           | → `[{account_id, username, role, x25519_public, ed25519_public}]`                                                |
| POST   | `/spaces/{s}/members`           | `{account_id, role, keyring: [{epoch, sealed, sig}]}` → `201`. Owner only; the keyring must hold every epoch `0..=current`, each signed by the owner. |
| PUT    | `/spaces/{s}/members/{a}`       | `{role}` → `204`. Owner only; `editor` or `viewer`.                                                              |
| DELETE | `/spaces/{s}/members/{a}`       | → `204`. The owner removes a member, or a member leaves. The owner can't leave.                                  |
| POST   | `/spaces/{s}/keys`              | `{epoch, sealed: [{account_id, sealed, sig}]}` → `204`. Owner only; `epoch` is `current + 1`; sealed to exactly the current members, each signed by the owner. |

### 2.3 Logs

| Method | Path                                             | Body → Response                                                                                           |
| ------ | ------------------------------------------------ | --------------------------------------------------------------------------------------------------------- |
| GET    | `/spaces/{s}/changes?cursor=N`                   | → `{cursor, logs: [{id, head_seq, checkpoint: {seq, blob_id}?}]}` for logs changed after `N`. One read transaction. |
| GET    | `/spaces/{s}/logs/{l}/entries?after=N&limit=500` | → `{head_seq, entries: [{seq, sealed, author, sig}]}`: `author` is the account that appended it, `sig` its signature (empty for entries from before signing). `404` if the log doesn't exist. |
| POST   | `/spaces/{s}/logs/{l}/entries`                   | `{entries: [{client_id, sealed, sig}]}` (1–100) → `{seqs}`. Creates the log; a repeated `client_id` returns its original seq. Every `sig` must verify under the caller's key (envelope.md §8.6), or nothing is appended (`bad_signature`). |
| PUT    | `/spaces/{s}/logs/{l}/checkpoint`                | `{seq, blob_id}` → `204`. The blob must exist; `seq` within the log and not below the current checkpoint (`409 checkpoint_stale`). |
| DELETE | `/spaces/{s}/logs/{l}`                           | → `204`. Purges the log and its entries.                                                                  |

Every sealed entry must be exactly one of the padding buckets (256 B, 1, 4, 16 or 64 KiB), so a careless client can't leak an exact size. Each append bumps the space's `cursor` and sets the log's `changed_cursor`.

### 2.4 Blobs

| Method | Path                         | Body → Response                                                                                   |
| ------ | ---------------------------- | ------------------------------------------------------------------------------------------------- |
| POST   | `/spaces/{s}/blobs/missing`  | `{ids}` (≤ 1000) → `{missing}`                                                                     |
| PUT    | `/spaces/{s}/blobs/{id}`     | Raw bytes → `204`. `422` if BLAKE3 doesn't match `id`, `413` over 1 MiB + 64 KiB, `507` over quota. Idempotent. |
| GET    | `/spaces/{s}/blobs/{id}`     | → raw bytes, `Cache-Control: private, max-age=31536000, immutable`                                 |
| DELETE | `/spaces/{s}/blobs/{id}`     | → `204`. `409` while a checkpoint points to it.                                                    |

Blobs live at `data/blobs/<space hex>/<first two hex chars>/<blob hex>`.

### 2.5 Roles and quota

Viewers may read but not append, checkpoint, upload or delete. Only owners manage members, keys and deletion. Bytes are charged to the space owner: the sealed size of every entry and blob in spaces they own, against `--quota` (default 5 GiB, `0` unlimited).

## 3. WebSocket `/v1/ws`

Binary frames, each one postcard-encoded `ClientMsg` or `ServerMsg`. The first client frame must be `Hello` within 10 seconds; a bad token closes the socket with code 4001. A connection silent for 90 seconds is dropped.

| Direction | Message         | Fields                                                    | Notes                                                              |
| --------- | --------------- | --------------------------------------------------------- | ------------------------------------------------------------------ |
| C → S     | `Hello`         | `token, client_version`                                   |                                                                    |
| S → C     | `Welcome`       | `account_id, server_version`                              |                                                                    |
| C → S     | `Subscribe`     | `[(space_id, cursor)]`                                    | Additive. For each space whose cursor differs, the server answers `Changed`. |
| C → S     | `Append`        | `space_id, log_id, client_id, sealed, sig`                | The same rules as the REST append.                                 |
| S → C     | `Ack`           | `client_id, seq`                                          |                                                                    |
| S → C     | `Nack`          | `client_id, error`                                        | `error` is an error code.                                          |
| S → C     | `Entry`         | `space_id, log_id, seq, sealed, author, sig`              | To every subscriber except the author's connection, in seq order.  |
| S → C     | `Changed`       | `space_id, cursor`                                        | Catch up over REST.                                                |
| C → S     | `Presence`      | `space_id, log_id, sealed`                                | At most 10 a second per connection, ≤ 4 KiB, never stored.         |
| S → C     | `Presence`      | `space_id, log_id, account_id, sealed`                    |                                                                    |
| S → C     | `SpacesChanged` |                                                           | Addition: membership, roles or keys changed; fetch `/spaces`.      |
| both      | `Ping` / `Pong` |                                                           | Clients ping every 30 s.                                           |

Close code 4001 also ends sockets whose session was revoked, signed out, or ended by a password change.

## 4. Client rules

biko-core's engine implements these; any other client must too.

- **State per log:** `last_seq`, the highest contiguous seq applied; the CRDT document; the outbox. Entries past a gap wait in a buffer until the gap is fetched.
- **Flushing:** local edits are batched into one update 300 ms after the last keystroke, and at least every 2 s while typing continues. Each batch becomes an entry sealed under the newest epoch, goes into the persisted outbox, then out over the socket. An update over 65,487 bytes is uploaded as a chunk set first and the entry carries the `ChunkRef`.
- **Acks:** an `Ack` for `last_seq + 1` advances; a later one waits in the buffer and triggers a fetch of the gap. On reconnect the whole outbox is sent again; idempotency makes that safe.
- **Catch-up:** on `Changed`, fetch `changes?cursor=<ours>`, then `entries` for every log whose head moved. A log new to this device with a checkpoint starts from the snapshot. The cursor advances only once every log has caught up.
- **Snapshots:** past 500 entries or 256 KiB since the checkpoint, a device with the log open seals a snapshot at exactly the version of `1..=last_seq`, uploads it, and moves the checkpoint. The old snapshot blob is added to the index's cleanup list.
- **Rollback:** if the space cursor goes backwards, a log's head falls below `last_seq`, or a full listing (`cursor=0`, done once per space in every session) omits a log the index still references, the device keeps its state, stops sending to that space and warns. Each answer is checked against what the device had when it asked: its own entries acknowledged in the meantime can make a correct answer look behind. For the same reason, a `Changed` behind the device's cursor only starts a catch-up. It re-checks every minute; when a full listing passes, the warning clears and the outbox goes out. The same listing fetches any log whose head is past what the device has, so a cache that lost records heals itself; a space with an unreadable log record also starts again from cursor 0.
- **Space listings** can arrive out of order. A listing requested before a space was created or deleted on this device doesn't undo it.
- **Cleanup:** every few hours, on a space that is fully caught up, a device purges notes trashed over 30 days ago (deleting their logs), marks attachments no note mentions, drops their manifests a week later, and deletes blobs that have been unreferenced for 7 days.

## 5. Versioning

`protocol` in `/info` is `"1"`. Envelope version `0x01`, `EntryPayload.v = 1`, `SnapshotPayload.v = 1`, `KeyBundle.v = 1`. A client that meets a higher version it doesn't know stops writing rather than guessing.
