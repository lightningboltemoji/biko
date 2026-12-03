# Deploying bikō

bikō runs in one of two shapes:

- **One box.** `biko-server` serves the web app and the API. It's the simplest setup, but the web app is code the server hands your browser, so whoever controls the running server controls that code, and with it your password.
- **Split (recommended).** The web app is a static deployment on Cloudflare Pages (say `biko.example.com`), and the server runs elsewhere (`biko-api.example.com`). The server can't change the code your browser runs, so taking over the server isn't enough to read your notes.

[spec/threat-model.md](../../spec/threat-model.md) ("Who serves the web app") has the reasoning and the limits. The rest of this page sets up the split.

## How it holds together

- The web app is built by a GitHub Actions job with **no secrets**. The build and its dependencies run there and nowhere else.
- A separate deploy job holds the Cloudflare token and never runs the build's code. From the repository it runs only `web/scripts/pages.mjs`. That script copies the files a build consists of (`index.html`, `favicon.svg`, `assets/*`) and refuses anything else, such as `_worker.js`, `functions/` or a `_headers` of its own, which Pages would run or obey. **Then** it writes `_headers` and `config.json`. A pinned wrangler uploads the result.
- `_headers` carries the Content Security Policy. It lets the page load code only from itself and connect only to itself and your API. Code that sneaks in through a dependency can't change that policy. To send anything elsewhere, it would need one of the channels a CSP doesn't cover (see the threat model).
- `config.json` tells the app where the API is, and carries the build's hash, which Settings → About shows.
- With `--web-origin`, the server allows that origin through CORS and **serves no web pages at all**. A sign-in page at the API's address is therefore never genuine.

## 1. The server

Run it behind a TLS reverse proxy at `biko-api.example.com`:

```sh
biko-server serve --data /var/lib/biko --bind 127.0.0.1:8080 --trust-proxy \
  --web-origin https://biko.example.com
biko-server invite --data /var/lib/biko      # your invite code
```

- **Keep signup invite-only.** With `--open-signup`, code in a bad dependency could create an account of its own and send your data there, through the one place the CSP allows.
- **The box must hold no credential that can change the web app's DNS or Pages project.** Otherwise taking over the box is enough to point `biko.example.com` somewhere else. Watch for two things in particular:
  - a Cloudflare API token with DNS edit rights, as Caddy or Traefik use for DNS-01 certificates (tokens cover whole zones);
  - a `cloudflared` `cert.pem` from `cloudflared tunnel login`, which can create DNS routes.

  Best is to put the web app and the API on different zones, or different accounts. Otherwise, use HTTP-01 certificates on the box, and a remotely managed tunnel with only its token.

## 2. The Pages project (once)

```sh
cd web/deploy && bun install --frozen-lockfile --ignore-scripts
bunx wrangler login
bunx wrangler pages project create biko --production-branch main
```

Or in the dashboard: Workers & Pages → Create → Pages → Upload assets. Then add the custom domain `biko.example.com` to the project.

Leave off everything that injects into pages: Web Analytics, Rocket Loader, Zaraz, Email Address Obfuscation. The CSP blocks them anyway, and they change what's served.

## 3. GitHub (once)

In the repository's Settings → Environments, create an environment named `pages`. You can require your own approval for each deployment, and limit it to tags.

- **Secret** `CLOUDFLARE_API_TOKEN`: a token with only Account → Cloudflare Pages → Edit.
- **Variables:**
  - `BIKO_API_ORIGIN`: `https://biko-api.example.com`
  - `CLOUDFLARE_ACCOUNT_ID`: your Cloudflare account ID
  - `PAGES_PROJECT`: the project's name, e.g. `biko`

## 4. Deploy

Run Actions → **Deploy web app** → Run workflow, or push a `v*` tag. The run's summary shows the build hash. It matches CI's reproducible build of the same commit, and what Settings → About shows in the deployed app.

Deploy the web app from the same release as the server; they update separately.

### Without GitHub

```sh
cd web && bun run build
node scripts/pages.mjs --api https://biko-api.example.com          # writes web/pages
cd deploy && bun install --frozen-lockfile --ignore-scripts
bunx wrangler pages deploy ../pages --project-name biko --branch main
```

This works, but the build's dependencies run on the same machine that holds your Cloudflare login. The workflow keeps them apart.

## Using it

- Bookmark `biko.example.com`, or install it as an app from the browser. Let your password manager save the password there. It won't offer it anywhere else, which makes a useful tripwire.
- The Mac app talks to the server directly: enter `biko-api.example.com`.

## Testing

`bun run e2e:split` (or `make e2e`, which runs both setups) runs the browser tests against this setup:
- the app assembled by `pages.mjs` and served the way Pages serves it, under its `_headers`;
- the server on another origin with `--web-origin`.

Any CSP violation fails a test, in either setup.
