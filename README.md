<p align="center">
  <img width="190" height="190" alt="bikō" src="https://github.com/user-attachments/assets/980353e3-ea19-4aa1-99ce-05bc54cd09d0" />
</p>

# bikō

Encrypted markdown notes for the web and macOS.

Notes are encrypted on your device before they sync. The server stores and relays them without being able to read a word, a title or a folder name. Run the server yourself, or skip it and keep everything on your Mac.

![A note open in bikō, with a collaborator's cursor in it](.github/readme/editor.png)

## Features

- **Markdown that renders as you type.** Formatting marks stay hidden until your cursor reaches them. ⌘E switches to plain markdown, and ⇧⌘E shows both side by side. Every view edits the same text, so nothing gets converted or lost.
- **Works offline.** Each device keeps a full copy and syncs when it's back online. Edits made in two places at once merge on their own.
- **Shared workspaces.** Invite people by username to edit or view. Their cursors show up live, and clicking someone's avatar follows them through the note.
- **History.** Every change is kept. A timeline shows each editing session and who made it. Compare versions, name them, or restore an old one.
- **Quick to get around.** Tabs, pins that sync between devices, and Go to (⌘K) for notes, folders, headings, text and commands. Focus mode (⌘.) hides everything but the note.
- **Themes.** Ten built in, named for places in Japan, dark and light. Make your own from six colours and share it as a short code.
- **Attachments.** Paste or drop in images and files. They're encrypted like everything else.
- **Folder templates.** New notes in a folder can start from a template, with dates filled in.
- **Portable.** Export a workspace as a folder of `.md` files. Import from Obsidian, Bear or any folder of markdown.
- **A native Mac app**, with Touch ID unlock and a share extension. Choose _This Mac_ at sign-in and the app runs its own server, so your notes never leave the machine.

![Markdown and rendered views side by side, in the light Matsuyama theme](.github/readme/split.png)

## Install

**Mac app** (Apple silicon, macOS 26 or later):

```sh
brew install --cask lightningboltemoji/tap/biko
```

Or download it from [Releases](https://github.com/lightningboltemoji/biko/releases).

**Server**, as a Docker image:

```sh
docker run -d --name biko -p 8080:8080 -v biko-data:/data ghcr.io/lightningboltemoji/biko
docker exec biko /biko-server invite    # an invite code for each new account
```

It serves the web app too. Put it behind an HTTPS reverse proxy. For the safest setup, host the web app separately so the server can't change the code your browser runs: see [the deployment guide](.agents/docs/deploy.md).

## Security

Everything you write is sealed on your device: note text, titles, folder and workspace names, the shape of the folder tree, attachments and history. The server sees usernames, random IDs, sizes rounded up to fixed buckets, and when you're active.

- **OPAQUE login.** The server never sees your password, and each guess against a stolen database costs a full Argon2id run.
- **Optional Secret Key.** 128 random bits mixed into your login and kept on your devices, so a stolen database is no help in guessing your password, however weak.
- **Signed edits.** Members of a shared workspace can't pass off changes as someone else's. Compare a short safety code with someone to check the server hasn't swapped their keys.
- **Reproducible web builds.** Build a release yourself and check its hash against the one a server reports.

There's no email and no password reset. Forget your password and your notes are gone, and signup says so.

The [threat model](spec/threat-model.md) covers the details, including what bikō doesn't protect against.

## How it's built

One Rust crate, `biko-core`, holds the crypto, the documents ([Loro](https://loro.dev) CRDTs) and the sync engine. The server, the web app (through WASM) and the Mac app (through Swift bindings) all use it, so the crypto is written once.

- `rust/`: `biko-core`, `biko-server` (axum and SQLite), and the WASM and Swift bindings
- `web/`: the web app, in React with CodeMirror 6
- `apple/`: the Mac app, in SwiftUI with a TextKit 2 editor
- `spec/`: formats, protocol, threat model and test vectors
- `.agents/`: how the code is put together and how we work on it, starting from [OVERVIEW.md](.agents/OVERVIEW.md)

To build it you'll need Rust, Bun and Node, plus Xcode for the Mac app.

```sh
make server   # the server, with the web app built in
make serve    # the web app with hot reload, against a local server
make app      # the Mac app
make test     # Rust, web and Swift tests
```

## Licence

[AGPL-3.0-only](LICENSE).
