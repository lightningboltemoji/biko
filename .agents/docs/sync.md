# Sync, history, sharing

The engine follows the client rules in `spec/protocol.md`: per-log state, the outbox, catch-up, snapshots, rollback, cleanup. This page covers what the spec leaves to us.

## The device's copy

Each device keeps every log it can read, sealed under a key derived from the account key (`engine/store.rs`): in IndexedDB on the web, in SQLite through GRDB on the Mac.

## History

- Every entry is a point in history. The timeline groups entries into sessions: one author, no gap over five minutes. Naming a version ends its session.
- Preview checks the document out at that point, read-only, marked against the version before.
- Restore writes a new edit that makes the note match the old version. History is never rewritten, so a restore can itself be undone.
- The index has history too, which brings back deleted notes, renames and moves.
- Authorship per line comes from Loro's per-character peer IDs, mapped to the account that signed each entry. A line is credited to the newest entry that inserted any of its characters.

## Sharing

- The workspace is the unit of sharing. Members are owners, editors or viewers.
- Keys follow `spec/envelope.md`: each member is sealed every epoch's key, removing someone rotates to a new epoch, and clients use only keys the owner signed. People compare a safety code to check the server hasn't swapped keys, and a changed key warns.
- Presence (cursors, selections, names) is sealed with its own key, relayed at most ten times a second, and never stored.
