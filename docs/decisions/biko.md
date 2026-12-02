# bikō: the rename and the Console interface

**Decision (2026-11-25): Memo becomes bikō, and the Folio interface is replaced by Console.** The design is the "Console" page of the design canvas *Markdown Notes — Design Explorations* (direction C on its Explorations page, worked out in 14 artboards). This record says what that means for every part of the repository, what the design needs that didn't exist, and in what order it's built.

This is a clean break. Nothing is deployed, so no format, label, key, database or bundle keeps its old name for compatibility, and no migration code is written.

## 1. The name

- **Shown to people:** bikō, always lower case, with the macron: window titles, the wordmark, menus, prompts, docs prose.
- **Identifiers**, wherever a macron can't or shouldn't go: `biko` (crates, binaries, paths, URLs, env vars, storage keys), `Biko` where a type or product name is capitalised (Swift targets, the bundle name).

| Was | Now |
| --- | --- |
| `memo-core`, `memo-server`, `memo-wasm`, `memo-swift` (crates and folders) | `biko-core`, `biko-server`, `biko-wasm`, `biko-swift` |
| `memo-server` binary, `memo-server:latest` image, `memo-server.tar` | `biko-server`, `biko:latest`, `biko.tar` |
| `memo/v1/…`, all 18 domain-separation labels | `biko/v1/…`; `spec/vectors/` regenerated |
| `Memo`, `MemoKit`, `MemoCore`, `MemoShare`, `MemoCore.xcframework`, `memo_swift` | `Biko`, `BikoKit`, `BikoCore`, `BikoShare`, `BikoCore.xcframework`, `biko_swift` |
| Bundle ID `app.memo.Memo`, URL scheme `memo:` | `app.biko.Biko`, `biko:` |
| Keychain services "Memo session", "Memo Secret Key" | "bikō session", "bikō Secret Key" |
| Signing certificate "Memo" | "Biko" (create it in the login keychain; until then builds are signed ad hoc) |
| IndexedDB `memo`, `localStorage` keys `memo.*` | `biko`, `biko.*` |
| `MEMO_*` environment variables | `BIKO_*` |
| npm package `memo-web`, Pages project `memo` | `biko-web`, `biko` |

Left for the owner, since they act outside this checkout: renaming the GitHub repository and the local folder, creating the "Biko" signing certificate, and the Cloudflare Pages project and its domains.

## 2. The interface: Console

Dense and keyboard-first, in the account's theme. One window: a tab strip on top, the note in the middle with its outline beside it, a status bar at the foot. There is no sidebar; the tree is reached through pins, Go to, the path in the status bar and folder tabs. Every colour is a token mixed from the theme's six colours ([spec/themes.md](../../spec/themes.md)), so no component names a colour.

### 2.1 Look

- **Themes:** ten presets named for places in Japan, dark and light, Tokyo the default, or a custom theme of six colours (background, text, secondary text, accent, success, danger) that copies and pastes as a 25-letter code. The choice syncs with the account's settings, so every device wears it ([spec/themes.md](../../spec/themes.md)). The colours named below are the original palette, now called Console, which the mixes were fitted to. In any theme each keeps its role, and "amber" in this document means the theme's accent.
- **Ground and lines:** page `#0F1012`; popover `#161719`; hover and fields `#18191C`; active tab and pressed `#1C1D20`; menu `#1E1F22`; selected row `#222428`; chrome hairlines `#1F2023`; rules `#26282C`; control borders `#2A2C30`; menu border `#2E3034`.
- **Ink:** headings `#F2F3F4`, primary `#ECEDEE`, body `#C5C8CE`, secondary `#B4B7BD`, muted `#8B9099` (labels, metadata), faint `#7D828B` (markdown markers, line numbers), separators `#4A4D53`. Every text colour passes 4.5:1 on the page and on popovers; separators are never text.
- **One accent**, amber `#F5B544`: the caret, focus rings, the active view, checked tasks, heading markers in raw view, the pin glyph, primary buttons (dark text on amber). Its tint `rgba(245,181,68,0.12)` marks the active segment.
- **State:** synced `#3DD68C`, danger `#FF7B72`.
- **People:** you are always the accent. Others take a colour from a fixed set of seven, chosen by account ID, so a person has the same colour for everyone in the same theme: blue `#7C9CFF`, pink `#FF7A9A`, teal `#4FD1B5`, purple `#C792EA`, orange `#F78C6C`, lime `#C3E88D`, sky `#89DDFF`, and the same hues darker on a light page. Each is at least 5.9:1 against every ground, and `#0F1012` lettering on it passes too. Faint ink (`#7D828B`) is only ever set on the page or a popover, never on a selected row, where it drops to 4.0:1.
- **Type:** Inter for the interface and the note; IBM Plex Mono for labels, metadata, the status bar, the raw view and code. Both ship with the apps (OFL-1.1). Labels are 11 px mono, upper case, +0.08 em.
- **The mark:** ※ (kome-jirushi, the mark Japanese text puts before a note; 備考 means remarks) on a vermilion seal `#D43D27`, the cross cream `#F4EEE3`, the dots amber. The arms span 48% of the disc, the lines 8%, the dots 12% across, set halfway out. It is the app icon (three Liquid Glass layers on washi, `#F4EEE3` to `#E4D9C6`, or on the page's black in Dark mode), the favicon, and the mark beside "bikō" at sign-in. In one colour the ※ is cut out of the disc: so, in control grey, it holds an empty Browse column. `apple/scripts/make-icon.py` draws the icon and favicon (`make icon`); `Mark.tsx` and `Mark.swift` draw it in the interface.
- **The note:** 680 px column, 48 px above, 40 px either side. Body 15/1.7 px. H1 30/1.2 at 600, −0.025 em; H2 18/1.35 at 600, −0.012 em; H3 15/1.45 at 600; H4–H6 15 px at 600 in secondary ink. List markers faint. A checked task's box is amber and its text muted and struck. Quotes have a 2 px rule. Table headers are mono labels. Code is mono 13 px.
- **Raw view:** mono 13/23 px with line numbers in a 40 px gutter; heading markers amber, other markers faint, bold text bright. With authors on (⌘⇧B), a 2 px strip in the last editor's colour sits left of each line number.
- **Reveal rule** (§12.3 of the plan): markers show while the caret touches them; a heading's `#`s show while the caret is anywhere on it, hanging left of the title in its own size and on its baseline, faint, so the title never moves.

### 2.2 The window

```
┌───────────────────────────────────────────────────────────────────────────────────────┐
│ ●●● [T Team▾] Weekly plan •  Offsites ① ▾  Reading list │ Lisbon offsite × Venue … + ··· (M)(J)(P) Share  Go to… ⌘K (Y) │
├───────────────────────────────────────────────────────────────────────────────────────┤
│ OUTLINE                         Lisbon offsite                                        │
│ 1   Goals            ●          Three days in March to agree on…                      │
│ 2   Agenda                      Goals                                                 │
│ 2.1 Day 1 · Arrive              • Agree on the top three bets for H1                  │
│ 2.2 Day 2 · Strategy ●          …                                                     │
├───────────────────────────────────────────────────────────────────────────────────────┤
│ ▤ │ Team / Offsites ▴ / Lisbon offsite      ◷ jonas · 2m ago  1,184 words  ● synced  RENDERED RAW SPLIT  ⛶ │
└───────────────────────────────────────────────────────────────────────────────────────┘
```

- **Tab strip (42 px).** From the left: the traffic lights (Mac), the workspace switcher, pins, a divider, tabs, + (new tab), then the people in this note, Share, Go to… ⌘K and your account.
- **Workspace switcher.** A workspace is what the code calls a space. Its initial in a small tile and its name; the menu lists workspaces (⌃1–⌃9), New workspace, Rename, Export, Delete.
- **Pins** are synced across devices, per workspace, and can't be closed. A pinned note opens like a tab; a dot says someone else changed it since you last looked. A pinned folder is a launcher: a popover with "New note in Offsites ⌘N", its notes by last change (who and when, unread dots, live dots, "open" for the open one), then Open folder in tab ⌘↵, Unpin, and "drop a tab here to move it". Its badge counts notes others changed since you looked. ⌘-click opens it as a folder tab.
- **Tabs** are this device's working set and act like browser tabs, each with its own back and forward (⌘[ ⌘]; on the web the browser's Back and Forward step the active tab too). A tab holds a note, a folder, a note's history, Trash, Settings or Home. The active tab is filled; a close × shows on hover; ⌘W closes, ⌘T opens Home, ⌃Tab and ⌃⇧Tab step. Closing the last tab leaves a fresh Home, as a browser leaves a new tab. A place already open in a tab is shown there rather than twice, except Home, which opens wherever it's asked for. Tabs and their history persist per device.
- **People in this note:** an avatar per collaborator with a cursor in it, initial on their colour. Click to follow (2.6).
- **Your account:** your initial on the accent. Its menu has Settings; the theme, as a "Theme" row naming the current one over the presets as swatches in two rows of five (pointing at a swatch shows that theme across the window and names it on the row, choosing keeps it, and leaving the grid or Esc goes back; the row itself opens the custom theme dialog); then Lock and Sign out. Theme changes ease over 0.3 s, except under Reduce Motion.
- **Outline (240–300 px).** The note's headings numbered 1, 2, 2.1…, mono 12 px; the section being read has an amber number; a dot in a person's colour marks the section their cursor is in. ⌘\ hides it. An empty note says "Headings appear here as you write".
- **Status bar (32 px, mono 11.5 px).** The outline toggle; the path, each folder a button (the last opens Browse, 2.4), the note's title last; then the last change ("jonas · 2m ago", which opens history, ⌘Y), the word count, the sync state, the view switch (RENDERED, RAW ⌘E; SPLIT ⌘⇧E) and Focus (⌘.). Everything that would be a toast or a banner is a status line here instead: Undo after a move or trash, offline, view-only, the server behind, quota, edits refused.
- **Narrow windows.** Under 1000 px the outline leaves (⌘\ lays it over the page). Under 720 px the tab strip keeps the switcher, the active tab, Go to and the account; pins and tabs move into Go to; the status bar keeps the path and the view switch.

### 2.3 Writing

- **New note (⌘N)** makes a note in the folder you're in and opens it in a tab: from the folder's template when it has one (2.4), otherwise empty and called Untitled. Above the title a location chip says where it lives ("in Team / Offsites ▾", ⌘⇧M to change) and who can see it (the workspace's members, or "only you"). The body offers "Start writing. Markdown works as you type", then START FROM: Meeting notes, Plan, Checklist, "or paste / drop .md files". The status bar says "empty · discarded if you close it" ("unchanged" for a template's note). A note closed as it was made is purged, not trashed, so there's no Untitled litter.
- **Templates** are fixed markdown, the same on every platform, held in biko-core.
- **Focus (⌘.)** takes away the tab strip, the outline and the status bar. A 2 px amber line at the top shows how far through the note you are; collaborators shrink to 3 px ticks at the right edge at their place in the note; an exit button sits top right; a quiet line at the foot says "FOCUS · 1,184 words · esc or move to an edge for the bars". Esc, or the pointer at an edge, brings the bars back.
- **Split (⌘⇧E):** raw on the left, rendered on the right, scrolling together line for line. Each pane has a mono label (MARKDOWN with "authors on · ⌘⇧B", RENDERED).

### 2.4 Finding and organising

- **Go to (⌘K)** finds or creates anything: notes by title, folders, headings in the open note and across notes, text matches, commands, workspaces. It always ends with "Create note “…”" in the current folder. ↵ opens in this tab, ⌘↵ in a new one.
- **Home (⌘T):** Go to as a page: the field, then RECENT as a quiet strip of cards (who changed it, when, live dots) with the pins beside the label, then BROWSE filling the rest: the columns below, with New note and New folder in the folder they're on, and Trash. New note and New folder there are only those buttons. Go to's commands include Home.
- **Browse:** a folder in the path opens the workspace two levels at a time, never more, so names have room: a folder on the left, the one picked in it on the right, at a fixed size (740 × 440 on the Mac). The path above goes back up, as does ←, to the workspace itself with nothing picked; a folder on the right goes one level down. ↑↓ move, ↵ open, ⌘↵ new tab, ⌘P pin, ⌘⌫ trash the row picked (not the page). The columns have no heads: the path ends with the folder they're on and, right-aligned beside it, that folder's count and its one Sort menu (which ends with its settings), and in Browse, New note and New folder in it. Dropping onto a folder moves into it; dropping between rows arranges a folder sorted by hand (folders among folders, notes among notes).
- **Folder settings** (a folder's ⋯, its Sort menu, a row's menu; the workspace's from the switcher): the sort order (as the folder above, manual, name A–Z or Z–A, newest or oldest first, recently changed), and what a new note starts as (as the folder above, a blank note, or a template: a title and a body with placeholders, `{YYYY}-{MM}-{DD}`, `{cursor}` and so on, previewed as typed). Both are shared with the workspace and inherited by the folders inside. Every row has one menu: Open, Open in new tab | Pin, Rename…, Duplicate ⌘D, Move to… ⌘⇧M | Share…, Copy link ⌘⇧C, History ⌘Y | Move to Trash ⌘⌫.
- **Folder tab:** the path, the folder's name with its pin, "6 notes · shared with …", New note ⌘N, New folder, Share, ⋯ (Rename, Pin or Unpin, Move, Folder settings, Delete folder). A filter (/) and Sort, which is the folder's own setting. A table of subfolders then notes: name with unread dot and a one-line preview, last change (colour dot, who · when), words, live dots. Checkboxes and ⇧-click select; a floating bar offers Move ⌘⇧M, Pin, Duplicate, Delete.
- **Move (⌘⇧M):** a palette of recent destinations, then every folder, then New folder. Dragging a tab onto a path segment or a pinned folder moves its note.
- **Trash** is a tab like a folder's: what's in it, who trashed it and when, Restore and Delete now; empty after 30 days, as before.

### 2.5 History (⌘Y)

History opens in the note's tab ("Lisbon offsite · history").

- The left column lists CHANGED IN 18:30: each heading whose section changed, ~ or +, and its line delta. Below: "Compare with 14:10" (changes marked against the version before) and "Show authors".
- The note shows that version, insertions marked and deletions struck.
- A timeline across the foot: one column per day with edits, empty stretches collapsed into a hatched "2 DAYS", hour marks, one bar per session in its author's colour and as tall as the change, the selected one ringed in amber, named versions flagged. Above it: the selected session ("Yesterday 18:30 · maya · +22 −3"), its name if it has one, ‹ ›, Rename version, Restore…, close.
- Restore asks in an amber bar: "Restore this version? The current version stays in history as Today 16:02.", with Restore ↵, Copy text and Cancel esc. Restore adds a version on top; nothing is lost.
- The status bar says VIEWING YESTERDAY 18:30 · esc to return to now.

### 2.6 People

- **Following:** clicking an avatar follows that person: a ring round their avatar, a 2 px frame in their colour round the page, the outline marking their section, and the status bar saying FOLLOWING JONAS · esc to stop, with STOP. Your view scrolls with their cursor; scrolling, clicking or Esc stops.
- **Share** opens a popover from the Share button: "Share" and the workspace's name; "Everyone in Team can see every note in it"; Add people (username, Can edit or Can view, Invite); PEOPLE WITH ACCESS with roles, the safety-code check and Remove; Copy link ⌘⇧C ("links open at the heading you're on · #day-2-strategy"; a link works only for people with access).

### 2.7 Screens the design doesn't draw

Built in the same language: sign in, sign up and the lock screen (the wordmark, one 360 px column of fields, the no-recovery warning); Settings as a tab (account, password, Secret Key, devices, storage, about); key verification inside Share; find in a note (⌘F) as a bar at the foot of the note; menus and confirmations as dark popovers.

### 2.8 Shortcuts

The Mac app takes these plainly; the web app adds ⌥ where a browser keeps the chord (plan §13.6), from one table in `web/src/ui/keys.ts`.

| Mac | Action |
| --- | --- |
| ⌘K | Go to |
| ⌘T, ⌘W, ⌃Tab, ⌘[ ⌘] | New tab (Home), close tab, next tab, back and forward |
| ⌘N, ⇧⌘N | New note, new folder, in the folder you're in |
| ⌘P | Pin or unpin |
| ⇧⌘M | Move |
| ⌘D | Duplicate |
| ⇧⌘C | Copy link |
| ⌘Y | History |
| ⌘E, ⇧⌘E | Rendered or raw, split |
| ⇧⌘B | Authors in raw view |
| ⌘\ | Outline |
| ⌘. | Focus |
| ⌘F | Find in the note |
| ⌘⌫ | Move to Trash |
| ⌃1–⌃9 | Workspace 1–9 |

## 3. What the design needs from biko-core

The server needs nothing new: every addition lives inside sealed documents or is derived on the device.

| Design | How |
| --- | --- |
| Pins, synced | Settings document: `pins`, a movable list of node IDs per space. |
| "Changed since you last looked" | Settings document: `seen`, per note log, the newest sequence number you've looked at. A note is unread when its log has a newer entry by someone else. Written when you open or leave a note, and only when it moved, so it costs one small entry per visit at most. |
| "jonas · 2m ago" on every row | Each note log's newest entry: its author and time, already signed and stored with the history points. Exposed on tree items; no index change. |
| Word counts, previews | Computed from the decrypted notes the engine already holds for search. |
| Named versions | Index document: `versions`, per note log, sequence number → name. Members who can write can name. |
| "+22 −3", CHANGED IN | Line counts and the changed sections between two versions, computed in core (shared by both platforms). |
| Authors per line | Loro records which peer inserted each character (`get_editor_at_unicode_pos`). The engine records which account each peer belongs to as it opens entries (an entry's author is signed), then attributes each line to its newest insertion's author. |
| Duplicate | A core operation: a new note after the original, same body, title + " copy". |
| Templates | Fixed markdown in core; a folder's own template in the index, filled in by core (`biko_core::template`). |
| Sort orders | Index document: `sort` on a folder's node, the workspace's in `meta`, inherited; core returns the tree in each folder's order. |
| Following, people, sections | Presence already carries each cursor; sections come from the outline. |
| Colours for people | A function of the account ID, in core, so web and Mac agree. |
| Tabs, recent destinations | Device-local state: `localStorage` on the web, `UserDefaults` on the Mac. |

## 4. Not in this pass

- **Sharing a single folder or note**, and the design's "This note / Offsites folder" switch and "Change in folder". A shared folder would become its own space, with its own key, shown inside the tree; that's a separate piece of work with its own plan. Until then the workspace is the unit of sharing, as the plan's §16 says.
- **"Anyone with the link can view".** It needs unauthenticated reads and a key in the link, which changes the threat model.
- **Email.** The design's "Name or email" is a username; the plan has no email of any kind.
- **iOS.** The phone artboards inform how the web app works at phone width; there's no iOS app.

## 5. Order of work

Each step leaves every test passing (`make check`, `make test`, `make e2e`) before the next.

1. **Rename** everything in §1, regenerate the vectors, and rewrite the docs' prose.
2. **Core:** §3, with unit tests, exposed through biko-wasm and biko-swift.
3. **Web:** tokens and fonts, the window (2.2), the editor's look, Go to and the Start page, Browse and folder tabs, new note and templates, Move, history, Share, following, focus and split, then the screens in 2.7 and narrow widths; Playwright updated as it goes.
4. **Mac:** the same, in SwiftUI and the TextKit 2 editor, checked in a VM.
5. **Docs:** the plan's §13 rewritten as Console, its decision log, the README.
