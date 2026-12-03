# CRDT choice

**Decision (stage 0, 2026-11-21): Loro.** Yrs is set aside.

The spike lived in `spike/crdt/`, a workspace of its own so Yrs never entered the product's dependency graph. It was removed once the choice was made; it's still in commit `191a3ca`. Both libraries sit behind one `NoteDoc` trait (apply a local edit at UTF-16 offsets, export an update, import an update, snapshot, load, read the text at an earlier version). The same seeded typing session drives both.

Reproduce, from that commit:

```sh
git worktree add ../biko-spike 191a3ca && cd ../biko-spike/spike/crdt
cargo test --release                       # randomized convergence, both CRDTs
cargo run --release --bin crdt-bench       # the table below
cargo run --release --bin crdt-bench -- --ascii
cargo build --profile wasm-size --target wasm32-unknown-unknown --lib --no-default-features --features loro   # or yrs
```

## Workload

A simulated typing session of 10,000 edits on one note: 85% inserts of short words at a wandering cursor (accents, an arrow and an emoji among them, so UTF-16 and UTF-8 offsets differ), 15% backspaces of one to three characters, and a 3% chance per edit of jumping elsewhere. Every 20 edits are flushed as one update, roughly 300 ms of typing, as the sync engine does. The final text is 52 KB.

Measured on an Apple M5 Pro, release build, native. Times are medians.

| Metric                                  | Loro 1.18 | Yrs 0.28   |
| --------------------------------------- | --------- | ---------- |
| Final text (UTF-8 bytes)                | 52,167    | 52,167     |
| Snapshot size                           | 69.1 KiB  | 84.6 KiB   |
| Cold load from snapshot                 | 0.12 ms   | 0.59 ms    |
| Update size, median (one per 20 edits)  | 237 B     | 2,328 B    |
| Update size, p95                        | 257 B     | 4,590 B    |
| All 500 updates summed                  | 116 KiB   | 1,162 KiB  |
| Rebuild from the 500 updates            | 2.4 ms    | 8.7 ms     |
| History checkout at edit 5,000          | 3.1 ms    | **failed** |
| WASM, raw (`opt-level = "s"`, LTO)      | 3,769 KB  | 519 KB     |
| WASM, gzip -9                           | 868 KB    | 130 KB     |
| WASM, brotli                            | 601 KB    | 106 KB     |

The WASM rows are a minimal `wasm-bindgen` binding of each library alone, before `wasm-opt`.

## Findings

- **History checkout.** Yrs's snapshot-based checkout (`skip_gc` plus `encode_state_from_snapshot`) produced an update it could not decode (`Malformed(Utf8)`) on sessions of 2,512 edits or more, with ASCII-only text as well. Small cases work. Loro's `fork_at(frontiers)` worked at every point tried. History preview is a stage 2 feature that depends on this.
- **Update size.** Every Yrs update carries the document's whole delete set, so updates grow as a note accumulates deletions: ten times Loro's here, and still growing. Every update is sealed, padded to a bucket and stored, so this lands directly on storage and on the 256 B padding bucket. Loro's updates stay in the smallest bucket.
- **Convergence.** Both converged in a randomized test (3 replicas, 60 rounds, random delivery order, duplicates, 40 seeds).
- **Bundle size** is Loro's real cost: about 870 KB gzipped against 130 KB. It's paid once and cached (`Cache-Control: immutable`), and the server compresses responses.
- **Scope.** Loro also gives bikō the movable tree for the index (concurrent moves can't form a loop) and a movable list for the space order, so the whole data model sits on one library.

## Consequences

- biko-core depends on `loro` 1.x with default features. The `wasm` feature stays off: it pins `wasm-bindgen` to an old version. So Loro reports text events in Unicode scalar values, and biko-core converts them to UTF-16, the unit both editors use.
- Each open document gets a fresh random 64-bit peer ID per device session, as Loro requires for concurrent writers.
