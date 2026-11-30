import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import {
  type Browser,
  type BrowserContext,
  test as base,
  expect,
  type Page,
} from "@playwright/test";

let n = 0;
const violations: string[] = [];

/** Playwright's test, failing any test during which a page broke its CSP. */
export const test = base.extend<{ cspClean: undefined }>({
  cspClean: [
    // biome-ignore lint/correctness/noEmptyPattern: Playwright fixtures take an object.
    async ({}, use) => {
      violations.length = 0;
      await use(undefined);
      expect(violations, "Content Security Policy violations").toEqual([]);
    },
    { auto: true },
  ],
});
export { expect };

/** A fresh browser profile (its own IndexedDB) with its own client address. */
export async function profile(browser: Browser): Promise<{ context: BrowserContext; page: Page }> {
  n += 1;
  const context = await browser.newContext();
  context.on("console", (m) => {
    if (m.text().includes("Content Security Policy")) violations.push(m.text());
  });
  // biko-server trusts X-Forwarded-For behind --trust-proxy, so signup limits
  // apply per test. It's added by routing, not extraHTTPHeaders: Chromium shows
  // those to CORS as if the page had set them, and in the split run the API is
  // cross-origin.
  const address = `10.${process.pid % 250}.${Date.now() % 250}.${n}`;
  await context.route("**/v1/**", (route) =>
    route.continue({ headers: { ...route.request().headers(), "x-forwarded-for": address } }),
  );
  return { context, page: await context.newPage() };
}

export function uniqueName(prefix: string): string {
  return `${prefix}${Date.now().toString(36)}${Math.floor(Math.random() * 1000)}`;
}

export async function signUp(page: Page, username: string, password: string) {
  await page.goto("/signup");
  await page.getByLabel("Username").fill(username);
  await page.getByLabel("Password", { exact: true }).fill(password);
  await page.getByLabel("Password again").fill(password);
  await page.getByText("I understand").click();
  await page.getByRole("button", { name: "Create account" }).click();
  await page.getByTestId("space-switcher").waitFor();
}

export async function signIn(page: Page, username: string, password: string, stay = false) {
  await page.goto("/signin");
  await page.getByLabel("Username").fill(username);
  await page.getByLabel("Password").fill(password);
  if (stay) await page.getByText("Stay unlocked on this device").click();
  await page.getByRole("button", { name: "Sign in" }).click();
  await page.getByTestId("space-switcher").waitFor();
}

/** A new note in the folder you're in (⌥⌘N), with the caret on its title line. */
export async function newNote(page: Page) {
  await page.keyboard.press("ControlOrMeta+Alt+KeyN");
  await page.locator(".cm-content").waitFor();
  await expect(page.locator(".cm-title-hint")).toBeVisible();
}

/** Goes to a note or folder by its title, through Go to (⌘K). */
export async function goTo(page: Page, title: string) {
  await page.keyboard.press("ControlOrMeta+KeyK");
  const dialog = page.getByRole("dialog", { name: "Go to" });
  await dialog.getByPlaceholder("Go to note, folder or heading").fill(title);
  await dialog
    .getByRole("option", { name: new RegExp(`^${title}\\b`) })
    .first()
    .click();
}

/** The account menu's Lock. */
export async function lock(page: Page) {
  await page.getByRole("button", { name: "Your account" }).click();
  await page.getByRole("menuitem", { name: "Lock" }).click();
}

/** The open note's text, read from the engine's editor. */
export function editorText(page: Page): Promise<string> {
  return page.getByTestId("editor").evaluate((el) => {
    const view = (el as unknown as { bikoView?: { state: { doc: { toString(): string } } } })
      .bikoView;
    if (!view) throw new Error("no editor view");
    return view.state.doc.toString();
  });
}

export function filesUnder(dir: string): string[] {
  const out: string[] = [];
  for (const name of readdirSync(dir)) {
    const p = join(dir, name);
    if (statSync(p).isDirectory()) out.push(...filesUnder(p));
    else out.push(p);
  }
  return out;
}

export function read(path: string): Buffer | null {
  try {
    return readFileSync(path);
  } catch {
    return null;
  }
}
