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

export function loadConfig(): Promise<void> {
  loading ??= read();
  return loading;
}

export const apiUrl = (path: string) => api + path;
export const wsUrl = (path: string) => api.replace(/^http/, "ws") + path;
export const apiHost = () => new URL(api).host;
export const deployedBuild = () => build;
