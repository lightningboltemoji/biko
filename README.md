<p align="center">
  <img width="190" height="190" alt="image" src="https://github.com/user-attachments/assets/980353e3-ea19-4aa1-99ce-05bc54cd09d0" />
</p>


# bikō

End-to-end encrypted markdown notes: a Rust server that stores only sealed data, a web app, and a native macOS app. Notes are CRDT edit logs (Loro), sealed on the device before they leave it; the server sees random IDs, padded sizes and timing, and nothing else. [docs/plan.md](docs/plan.md) is the design; [`spec/`](spec/) pins the formats. Both apps share one interface, Console: tabs and synced pins in a theme you pick or make, Go to on ⌘K, and a status bar for everything else ([§13](docs/plan.md#13-interface), [docs/decisions/biko.md](docs/decisions/biko.md)).

## Layout

| Path               | What                                                                                                          |
| ------------------ | ------------------------------------------------------------------------------------------------------------- |
| `rust/`            | The Cargo workspace, one crate per folder                                                                     |
| `rust/biko-core`   | Crypto, documents and the sans-IO sync engine, shared by every client                                         |
| `rust/biko-server` | The server: axum, SQLite, a blob folder, the web app embedded                                                 |
| `rust/biko-wasm`   | biko-core for the browser                                                                                     |
| `rust/biko-swift`  | biko-core for Swift (UniFFI)                                                                                  |
| `web/`             | The web app: React, CodeMirror 6                                                                              |
| `apple/`           | The Mac app: SwiftUI, a TextKit 2 editor, a share extension, and biko-server inside for notes kept on the Mac |
| `spec/`            | Envelope, protocol, markdown, threat model, test vectors                                                      |
| `docs/`            | The plan, and decision records with the measurements behind them                                              |

## Building

You need Rust 1.98 with the `wasm32-unknown-unknown` target, `wasm-bindgen-cli` 0.2.130 (`cargo install wasm-bindgen-cli --version 0.2.130 --locked`), Node 26 and Bun 1.4. The Mac app runs on macOS 26 or later and needs Xcode 26 or later to build.

```sh
make web       # the web app, into web/dist (prints its hash)
make server    # the web app, then rust/target/release/biko-server with web/dist embedded
make serve     # for development: Vite with hot reload on :5173, against a local server
make app       # apple/build/Biko.app
make install   # a release build of it into /Applications, replacing a running one
make icon      # the app icon and the web favicon, from apple/scripts/make-icon.py
```

The root `Makefile` only strings the parts together: Cargo commands run in `rust/`, Bun commands in `web/`, and `apple/` has its own `Makefile`. Bun installs packages and runs the scripts in `web/package.json`, always as `bun run <script>`: `bun build` and `bun test` are Bun's own bundler and test runner, not the project's scripts. Vite, Vitest and Playwright run on Node.

## Running a server

The Mac app doesn't need one: choose _This Mac_ at sign-in, and it runs biko-server in its own process, reached without a socket ([docs/decisions/embedded.md](docs/decisions/embedded.md)). Its data folder, `~/Library/Application Support/Biko/server`, is an ordinary server folder: Settings → Storage → _Back up…_ makes a copy that `biko-server serve --data` can serve.

```sh
biko-server serve --data /var/lib/biko --bind 127.0.0.1:8080
biko-server invite --data /var/lib/biko     # an invite code for each new account
```

To host the web app separately, so the server can't change the code your browser runs, deploy it to Cloudflare Pages and pass `--web-origin`: see [docs/deploy.md](docs/deploy.md). It's the recommended setup.

Put it behind a TLS reverse proxy and pass `--trust-proxy` so rate limits see real client addresses. `--open-signup` drops the invite requirement. `biko-server backup` copies the database, blobs and `server-setup.key` (protect backups like the server). The data folder holds nothing readable without a member's password.

Accounts can't be recovered: there's no email and no reset. An optional Secret Key, offered at signup and in Settings, makes a stolen server database useless for guessing even weak passwords.

## Testing

```sh
make test      # Rust (core, vectors, end-to-end against a real server), Vitest, Swift
make check     # rustfmt, clippy, cargo deny; TypeScript, Biome, the JS licence check
make e2e       # Playwright in Chromium and WebKit: the server serving the web app, then a split deployment
```

## Signing the Mac app

`make -C apple app` signs with a self-signed certificate named "Biko" when one is in your login keychain, so permissions survive rebuilds, and ad hoc otherwise. Bump `BUILD=<n>` (the bundle version) for each build you hand out. Releases take a Developer ID: `make -C apple app CONFIG=release CODESIGN_IDENTITY=<certificate hash>`, then `make -C apple notarize NOTARY_PROFILE=<profile>`. Without a Team ID the Keychain asks once per build before it hands over the kept session.

## Verifying a web build

The web app is code the server serves, so releases are reproducible: build a tag yourself and compare `bun run build`'s hash with the `web_build` a server reports at `/v1/info`. See [spec/reproducible-builds.md](spec/reproducible-builds.md).

## Licence

[AGPL-3.0-only](LICENSE).
