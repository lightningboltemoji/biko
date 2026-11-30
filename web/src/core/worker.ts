// Runs one CPU-heavy job (Argon2 during login) off the UI thread. The page
// creates a worker per job and terminates it after, so its 128 MiB of WASM
// memory goes back to the system.
import init, { runCompute } from "../wasm/pkg/biko_wasm";

self.onmessage = async (ev: MessageEvent) => {
  await init();
  const result = runCompute(ev.data);
  (self as unknown as Worker).postMessage(result);
};
