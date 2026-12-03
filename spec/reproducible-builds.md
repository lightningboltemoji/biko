# Reproducible web builds

The web app is code the server hands you, so it can only be as trustworthy as that server (threat-model.md). A reproducible build narrows the gap: anyone can build a release from source, get byte-identical files, and check that a server runs exactly that build.

## The hash

A web build's hash is the SHA-256 of its manifest: one line per file under `web/dist`, `<sha256 of the file>  <path>` (two spaces, `/` separators), sorted by path as bytes, each ending in a newline. It is what `sha256sum` prints, so it can be checked without any bikō code:

```sh
cd web/dist && find . -type f | sed 's|^\./||' | LC_ALL=C sort | xargs sha256sum | sha256sum
```

`bun run build` prints it last (`web build sha256: …`), and `node scripts/build-hash.mjs --manifest` prints the manifest too. `biko-server` computes the same over the files it embeds and reports it as `web_build` in `GET /v1/info`; Settings shows it under About. CI builds every commit three times (twice on Linux from separate checkouts, once on macOS), fails if the hashes differ, and publishes the hash and manifest with the run; a release quotes the hash of its tag's run.

The server rewrites one thing as it serves `index.html`: the per-page nonce for the content security policy. The hash covers the files as built, before that.

A separate deployment (.agents/docs/deploy.md) uploads the built files unchanged, so they have the same hash. `scripts/pages.mjs` prints it and writes it into `config.json`, and Settings shows it from there. Two files are added at deploy time and aren't covered: `_headers` (the CSP, naming the API's origin) and `config.json`. Both are short enough to read.

## What makes it reproducible

- **Pinned inputs.** `rust/Cargo.lock` and `web/bun.lock` fix every dependency. The toolchain is part of the input too: Rust 1.98.1 with the `wasm32-unknown-unknown` target, `wasm-bindgen-cli` 0.2.130 (it must match the `wasm-bindgen` crate), Node 26.13.1, Bun 1.4.4 (the `packageManager` in `web/package.json`). `wasm-opt` comes from the locked `binaryen` package.
- **No paths.** Rust embeds source paths in panic locations. `web/scripts/build-wasm.mjs` remaps this checkout to `/biko` and Cargo's registry to `/cargo`, so the wasm is the same wherever it's built, and never carries the builder's home folder. The Mac app's core library is built the same way.
- **No host.** Cargo mixes the `rustc -vV` output into every crate's `-C metadata`, and that names the machine it runs on (`host: aarch64-apple-darwin`). The metadata seeds symbol hashes, which decide how the wasm is split and laid out, so a Mac and a Linux box would build different bytes from the same source. `build-wasm.mjs` runs Cargo with `web/scripts/rustc-host.sh` as `RUSTC_WRAPPER`, which reports `x86_64-unknown-linux-gnu` (what CI runs on) to that one query and leaves every compile alone.
- **No time or randomness.** Vite names assets by content hash and writes no timestamps; `wasm-opt` runs with `--strip-debug --strip-producers`.

## Checking a server

```sh
git checkout v0.1.0
cd web && bun install --frozen-lockfile && bun run build  # prints web build sha256: <hash>
curl -s https://biko.example.com/v1/info                  # {"web_build":"<hash>", …}
```

The two should match, and match the hash published for the release. A server could still send something else to one particular person; what this rules out is a quietly modified build served to everyone.
