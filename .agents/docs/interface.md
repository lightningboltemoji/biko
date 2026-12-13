# Interface

The interface is called Console: dense and keyboard-first. Both apps build the same one, so what this page describes is what both do.

- **No component names a colour.** Every colour is a token mixed from the theme's six (`spec/themes.md`).
- **No toasts or banners.** Undo, offline, view-only, quota, a server behind, refused edits: each is a status line in the status bar.
- **The name** is bikō, lower case with the macron, wherever people read it, the app in Finder and the Dock included. Where only ASCII will do (paths, executables, identifiers) it's `biko`, capitalised only where a language's convention asks (`BikoKit`).

## The window

A tab strip on top, the note in the middle with its outline beside it, a status bar at the foot. There's no sidebar: the tree is reached through pins, Go to, the path in the status bar and folder tabs.

- **Tab strip:** the workspace switcher, pins, this device's tabs, the people in the note, Share, Go to and the account. When room runs short, tabs other than the active one narrow, longest title first, to no less than 120 px; past that, the tabs scroll sideways (a vertical wheel or swipe too), each end fades while there's more that way, and the active tab is kept in view.
- **Pins** sync per workspace and never close. A pinned note opens like a tab, with a dot when someone else changed it since you looked; a pinned folder opens a launcher. Pins take at most half the room they share with the tabs; past that they fold into one Pins menu.
- **Tabs** are this device's working set, per workspace. Each has its own back and forward (on the web, the browser's). A tab holds a note, a folder, a note's history, Trash, Settings or Home. A place already open is shown in its tab rather than twice, except Home, which opens wherever it's asked for. Closing the last tab leaves Home.
- **Status bar:** the outline toggle, the path where the note lives (any part of it opens Browse there), the last change (opens history), words, sync, the view switch and Focus.
- **Outline:** the note's headings, numbered by biko-core, the section being read in the accent, a dot for each collaborator's cursor.
- **Narrow windows:** under 1000 px the outline lays itself over the page on demand; under 720 px the tab strip and status bar keep only the essentials.

## Finding and organising

- **Go to** finds notes, folders, headings, text, commands and workspaces, and always ends with creating a note. **Home** is Go to as a page, with recent notes and the workspace below it.
- **The top of the tree is Home**, drawn as the Home tab's house. It starts every path, followed by a slash like any folder; in the status bar and Browse it opens the top and takes drops. Where the top is named on its own it's the house and the word; a list's rows leave it out of nested items' paths. The workspace's own name shows only where you act on the workspace: the switcher, Share, Delete or Leave, Export.
- **Browse** and Home show the workspace two columns at a time, never more. Dropping onto a folder moves into it; dropping between rows arranges a folder sorted by hand.
- **Folder tabs** list subfolders, then notes, with previews, last changes and word counts; they filter, sort and select several at once.
- **Template** and **Sort** (beside the columns, and on a folder's tab) set a folder's template for new notes and its order. Both are inherited down the tree.
- **New note** goes in the folder you're in, from its template if it has one. A new note closed as it was made is discarded, not trashed.
- **Move** is a palette of recent destinations and every folder; dropping onto a pin or a path segment moves too.
- **Trash** is a tab. Below it, the workspace's own history brings back what was deleted for good.

## Other places

- **History** opens in the note's tab: what the picked version changed, that version with insertions and deletions marked, and a timeline by day. Restore asks in place and adds a version on top.
- **Share** is a popover: people and roles, safety codes, and Copy link at the heading you're on.
- **Settings** is a tab: account, password, Secret Key, devices, storage, import, about.
- **Sign-in screens** are the wordmark and one column of fields. Sign-up's no-recovery warning has to be acknowledged.
- **Focus** hides the bars; Esc or the pointer at an edge brings them back. **Following** someone (click their avatar) scrolls with their cursor until you scroll, click or press Esc.

## Look and motion

- Inter for the interface and the note; IBM Plex Mono for labels, metadata, the status bar, the raw view and code. Both are vendored with their licences.
- The accent marks the caret, focus, the active view, checked tasks, heading markers in the raw view, pins and primary buttons.
- People take one of seven colours by account ID (`person_color` in biko-core), so everyone sees the same one; you are always the accent.
- Only a note's opening and moving carets animate, and nothing does under Reduce Motion. A note opens as a soft edge sweeping down the screen while its text rises into place, timed the same on both.
- The mark is ※ (kome-jirushi, the mark Japanese text puts before a note; 備考 means remarks), drawn by `apple/scripts/make-icon.py`.

## Shortcuts

A browser keeps some chords for itself, so the web app adds ⌥ where the Mac app takes a chord plainly: New note is ⌘N in the Mac app and ⌥⌘N on the web. The web's chords are one table in `web/src/ui/keys.ts`; the Mac app's are its menus in `apple/Sources/Biko/BikoApp.swift`. A new shortcut goes in both.
