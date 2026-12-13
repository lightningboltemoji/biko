import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { defineConfig, devices } from "@playwright/test";

// One throwaway data folder per run; the tests read it for the canary check.
const data = process.env.BIKO_E2E_DATA ?? mkdtempSync(join(tmpdir(), "biko-e2e-"));
process.env.BIKO_E2E_DATA = data;

// BIKO_E2E_SPLIT=1 (`bun run e2e:split`) runs the same tests against a split
// deployment: the web app assembled by scripts/pages.mjs and served like
// Cloudflare Pages, under its _headers CSP, on one origin, and the server on
// another with --web-origin.
const split = Boolean(process.env.BIKO_E2E_SPLIT);
const api = "http://127.0.0.1:8099";
const web = split ? "http://127.0.0.1:8098" : api;
const pages = join(data, "pages");

export default defineConfig({
  testDir: "e2e",
  timeout: 60_000,
  fullyParallel: false,
  // Tests don't share state (each signs up its own account, from its own
  // client address), so two files at a time.
  workers: 2,
  // With motion off, which the app honours everywhere, nothing moves while a
  // test measures it or points at it. A test of the motion itself opts back in.
  use: { baseURL: web, reducedMotion: "reduce" },
  projects: [
    { name: "chromium", use: { ...devices["Desktop Chrome"] } },
    { name: "webkit", use: { ...devices["Desktop Safari"] } },
  ],
  webServer: [
    {
      // The release server with the built web app embedded (run `bun run build` and
      // `cargo build -p biko-server --release` in rust/ first). Behind --trust-proxy each
      // test context sends its own X-Forwarded-For, so signup limits apply per test.
      command: `../rust/target/release/biko-server serve --data ${data} --bind 127.0.0.1:8099 --open-signup --trust-proxy${split ? ` --web-origin ${web}` : ""}`,
      url: `${api}/v1/info`,
      reuseExistingServer: false,
    },
    ...(split
      ? [
          {
            command: `node scripts/pages.mjs --api ${api} --out ${pages} && node e2e/pages-server.mjs ${pages} 8098`,
            url: `${web}/config.json`,
            reuseExistingServer: false,
          },
        ]
      : []),
  ],
});
