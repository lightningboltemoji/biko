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

Drive the Mac app in the Tart VM with the `macos-vm-testing` skill (`vmt`), never on the host, where synthetic input lands in the user's session.

- `tart list` and use the running VM. If none is running, ask; don't start one. Run `vmt setup <vm>` after each guest boot.
- `make app` (`CONFIG=release` when timing matters), quit the old copy, then `vmt push <vm> apple/build/bikō.app` and `vmt sh <vm> 'open -n /tmp/vmt/bikō.app'`.
- Address the app as `bikō`: `drive press bikō "Sign in"`, `vmt run <vm> drive quit bikō`.
- `biko://` links, which the share extension opens, reach only an app in the guest's `/Applications`, so copy it there to test them: `vmt sh <vm> 'ditto /tmp/vmt/bikō.app /Applications/bikō.app'`.
- Each new build makes the guest's keychain ask for its password, which is `admin`.

Where the notes live:

- **This Mac** at sign-in needs no server: quickest for Mac-only flows.
- **A server on the host**, for sync and for the Mac app against the web app: `make serve BIND=192.168.64.1:8080`. The host's browser uses localhost:5173 as usual, and the Mac app in the guest signs in to `http://192.168.64.1:8080`. That address is the host as the guest sees it, and exists only while a VM is running.
- **Safari in the guest** needs a secure context (the app uses `crypto.subtle`), so it must load from the guest's own localhost: `make server`, push `rust/target/release/biko-server`, `vmt start <vm> biko '/tmp/vmt/biko-server serve --data /tmp/vmt/data --bind 127.0.0.1:8080 --open-signup'`, then `vmt sh <vm> 'open -a Safari http://localhost:8080'`.

Editor layout bugs often reproduce faster offscreen: a throwaway XCTest in `apple/Tests/BikoKitTests/` that lays out the text view and writes a PNG. Delete it before committing.
