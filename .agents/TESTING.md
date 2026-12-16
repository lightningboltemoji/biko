# Testing

## Every platform, the same behaviour

A feature is done when it works on the web and on macOS and behaves the same on both, within reason (each keeps its platform's conventions for menus, shortcuts and the like). Try it on both. When sync is involved, try them against each other: an edit in the Mac app shows up in the browser, and the other way round.

## Automated

| Command | What it runs |
| --- | --- |
| `make test` | Rust, web unit (vitest) and Swift tests |
| `make e2e` | Playwright in Chromium and WebKit, against a release server and then a split deployment |
| `make check` | fmt, clippy, cargo-deny, tsc, biome, licences: what CI enforces |

Engine behaviour gets a Rust test (`biko-core/src/engine/tests.rs`, or `biko-server/tests/e2e.rs` when the server is involved). A change to a format in `spec/` moves its vectors or fixtures with it. A web flow gets a spec in `web/e2e/`. The Mac interface has no automation, so it's checked by hand in the VM.

A test waits for the state it needs, never for time, so a slow machine can't fail it: the engine takes time as an input its tests advance, and the e2e suite runs with motion off. Nor does it lean on Swift's `Dictionary` or `Set` order, which changes with every launch. A test that fails on CI but passes locally is one of these, not a slow runner.

## Web, by hand

`make serve`: Vite with hot reload at http://localhost:5173, against a debug server with open signup (data in `tmp/server`).

To click through as an agent, drive Playwright from the host (it's installed in `web/`). Keep one browser running and send it steps, rather than rerunning a script, so the page keeps its state between them. Check WebKit as well when the change touches layout or input.

## macOS, in the VM

Drive the Mac app in the Tart VM with the `tart-vm` skill, never on the host, where synthetic input lands in the user's session.

- `make app` (`CONFIG=release` when timing matters), `rsync` `apple/build/bikō.app` to the guest's `/Applications/`, and `drive launch /Applications/bikō.app`. That quits the old copy and answers the keychain and unlock prompts each new build brings, so never type the password yourself.
- `biko://` links, which the share extension opens, reach only an app in `/Applications`.

Where the notes live:

- **This Mac** at sign-in needs no server: quickest for Mac-only flows.
- **A server on the host**, for sync and for the Mac app against the web app: `make serve`. The host's browser uses localhost:5173 as usual. Open the guest's ssh with `-R 8080:localhost:8080` and leave it running, and the Mac app in the guest signs in to `http://localhost:8080`.
- **Safari in the guest** needs a secure context (the app uses `crypto.subtle`), so it must load from the guest's own localhost: `make server`, run `rust/target/release/biko-server serve --data tmp/vm-server --bind 127.0.0.1:8080 --open-signup` on the host, and open the guest's ssh with `-R 8080:localhost:8080`. Then `open -a Safari http://localhost:8080` in the guest.

Editor layout bugs often reproduce faster offscreen: a throwaway XCTest in `apple/Tests/BikoKitTests/` that lays out the text view and writes a PNG. Delete it before committing.
