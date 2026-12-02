import { Provider } from "jotai";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { loadConfig } from "./core/api";
import { authAtom, bind, store } from "./state/atoms";
import { startBiko } from "./state/biko";
import { forgetTabs, loadTabs } from "./state/tabs";
import { applyCachedTheme, loadTheme } from "./state/theme";
import "./styles.css";

/** bikō runs in one tab at a time, so two engines never write the same cache. */
function holdTabLock(steal: boolean): Promise<boolean> {
  if (!("locks" in navigator)) return Promise.resolve(true);
  return new Promise((resolve) => {
    void navigator.locks
      .request("biko-engine", steal ? { steal: true } : { ifAvailable: true }, (lock) => {
        if (!lock) {
          resolve(false);
          return undefined;
        }
        resolve(true);
        // Held until the tab closes; if another tab steals it, this one reloads.
        return new Promise<void>(() => {});
      })
      .catch(() => location.reload());
  });
}

async function boot(steal = false) {
  await loadConfig();
  const m = await startBiko();
  if (!(await holdTabLock(steal))) {
    store.set(authAtom, { phase: "elsewhere", username: null, accountId: null });
    return;
  }
  bind(m, { unlocked: loadTabs, signedOut: forgetTabs, settings: loadTheme });
  // With "Stay unlocked" material, stay on the splash until the engine answers.
  if (!(await m.resume()))
    store.set(authAtom, { phase: "signedOut", username: null, accountId: null });
}

applyCachedTheme();

const root = document.getElementById("root");
if (root) {
  createRoot(root).render(
    <StrictMode>
      <Provider store={store}>
        <App takeOver={() => void boot(true)} />
      </Provider>
    </StrictMode>,
  );
}
void boot();
