import init, { runCompute } from "../wasm/pkg/biko_wasm";

self.onmessage = async (ev: MessageEvent) => {
  await init();
  const result = runCompute(ev.data);
  (self as unknown as Worker).postMessage(result);
};
