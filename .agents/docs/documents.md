# Documents

Everything a person writes lives in Loro CRDT documents, synced as logs of sealed updates (`spec/protocol.md`). Loro rather than Yrs: its updates stay small as a note's deletions pile up, its history checkout works on long notes, and one library covers text, the movable tree and lists.

"Space" in the code is "workspace" in the interface.

## Three kinds

- **A space's index:** its name, the folder tree (a movable tree, so concurrent moves can't form a loop), attachment manifests with their file keys, named versions, each folder's sort order and template, and the cleanup lists.
- **A note:** one text, the markdown, nothing else. Images and files are links to `attachment:<id>`, which export rewrites to relative paths.
- **The account's settings**, in a hidden space of its own: the order of spaces, preferences (the theme among them), the last open note per space, pins, what you've seen, and sharing's bookkeeping (pinned keys, members you added, pending rotations).

The server can't tell them apart. Every log ID is random except the index's and the settings space's, which are derived (`spec/envelope.md`).

## Derived, not stored

Whatever the device can compute, it does: a note's last change (its log's newest entry, already signed), word counts, previews, the outline, authorship per line. The index caches only a note's heading, so the tree loads without opening every note. Titles follow `spec/markdown.md`.

## Order, templates, trash

- A folder's sort order and template apply to the folders inside it unless one sets its own; the workspace's apply above them all. biko-core returns the tree already sorted, so every client agrees.
- Templates fill in placeholders on the device's clock (`template.rs`).
- Trash sets `trashed_at`. After 30 days any device purges the note (the cleanup in `spec/protocol.md`).

## Concurrent edits

| Situation | Result |
| --- | --- |
| Both type in one paragraph | Both edits land where they were typed |
| Both change the same word | Both versions survive side by side, with no conflict to resolve |
| Both move the same note | One move wins, and the tree can't form a loop |
| One retitles while another edits | Both apply: the title is the heading line, which merges as text |
| One trashes while another edits | The note goes to the trash with every edit in it |
| Both rename a note without a heading | The last write wins |
