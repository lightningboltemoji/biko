// Where the API is. biko-server serves the web app itself, with the API on the
// same origin, unless the app is deployed on its own (.agents/docs/deploy.md).
// Then a config.json beside it, written at deploy time, names the API's origin
// and the build's hash, and the page's CSP lets it connect nowhere else.

let api = location.origin;
let build: string | null = null;
let loading: Promise<void> | null = null;

async function read(): Promise<void> {
  let config: { api?: unknown; build?: unknown };
  try {
    const res = await fetch("/config.json", { cache: "no-store" });
    // A static host may answer a missing file with index.html.
    if (!res.ok || !res.headers.get("content-type")?.includes("json")) return;
    config = await res.json();
  } catch {
    return;
  }
  if (typeof config.api === "string") api = new URL(config.api).origin;
  if (typeof config.build === "string") build = config.build;
}

/** Reads config.json, once. Everything that talks to the API waits for it. */
export function loadConfig(): Promise<void> {
  loading ??= read();
  return loading;
}

export const apiUrl = (path: string) => api + path;
export const wsUrl = (path: string) => api.replace(/^http/, "ws") + path;
export const apiHost = () => new URL(api).host;
/** This deployment's build hash, when the web app is deployed on its own. */
export const deployedBuild = () => build;
