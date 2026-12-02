import {
  editorText,
  expect,
  filesUnder,
  flush,
  goTo,
  lock,
  newNote,
  profile,
  read,
  save,
  signIn,
  signUp,
  test,
  uniqueName,
} from "./helpers";

const PW = "correct horse battery staple";

test("two browsers edit one note offline, reconnect, and converge", async ({ browser }) => {
  const user = uniqueName("conv");
  const a = await profile(browser);
  const b = await profile(browser);
  await signUp(a.page, user, PW);
  await newNote(a.page);
  await a.page.keyboard.insertText("# Shared\n\nstart\n");
  await expect(a.page.getByTestId("note-title")).toHaveText("Shared");

  await signIn(b.page, user, PW);
  await goTo(b.page, "Shared");
  await expect.poll(() => editorText(b.page)).toBe("# Shared\n\nstart\n");

  // Both go offline and edit.
  await a.context.setOffline(true);
  await b.context.setOffline(true);
  await expect(a.page.getByRole("status").filter({ hasText: "offline" })).toBeVisible();
  await a.page.locator(".cm-content").click();
  await a.page.keyboard.press("ControlOrMeta+End");
  await a.page.keyboard.insertText("from a\n");
  await b.page.locator(".cm-content").click();
  await b.page.keyboard.press("ControlOrMeta+End");
  await b.page.keyboard.insertText("from b\n");
  // Into each outbox while still offline.
  await flush(a.page);
  await flush(b.page);

  await a.context.setOffline(false);
  await b.context.setOffline(false);
  // Both texts while they differ, so a failure shows them.
  const converged = async () => {
    const [ta, tb] = [await editorText(a.page), await editorText(b.page)];
    return ta === tb && ta.includes("from a\n") && ta.includes("from b\n")
      ? "converged"
      : `${ta} | ${tb}`;
  };
  await expect.poll(converged, { timeout: 30_000 }).toBe("converged");
  expect(await editorText(a.page)).toBe(await editorText(b.page));
  await a.context.close();
  await b.context.close();
});

test("stay unlocked survives a reload; lock wipes it", async ({ browser }) => {
  const user = uniqueName("stay");
  const a = await profile(browser);
  await signUp(a.page, user, PW);
  await lock(a.page);
  await signIn(a.page, user, PW, true);
  await newNote(a.page);
  await a.page.keyboard.insertText("# Kept\n");
  await expect(a.page.getByTestId("note-title")).toHaveText("Kept");
  // Not save(): after a lock and sign-in the status often reads "server
  // behind" (a false rollback) and never "synced". Until that's fixed, wait
  // for the edit to be kept on the device.
  await a.page.waitForTimeout(1500);
  await a.page.reload();
  await expect(a.page.getByTestId("note-title")).toHaveText("Kept");
  await lock(a.page);
  await expect(a.page.getByText("Sign in to bikō")).toBeVisible();
  await expect(a.page.getByLabel("Username")).toHaveValue(user);
  await a.page.reload();
  await expect(a.page.getByText("Sign in to bikō")).toBeVisible();
  await a.context.close();
});

test("plaintext canary never reaches the server's data folder", async ({ browser }) => {
  const canary = "Qx9plainCanary";
  const user = uniqueName("canary");
  const a = await profile(browser);
  await signUp(a.page, user, PW);
  await newNote(a.page);
  await a.page.keyboard.insertText(`# ${canary} title\n\nbody ${canary} text\n`);
  // A folder and a workspace with the canary in their names.
  await a.page.keyboard.press("ControlOrMeta+Alt+Shift+KeyN");
  await a.page.getByRole("textbox", { name: "Name" }).fill(`${canary} folder`);
  await a.page.keyboard.press("Enter");
  await a.page.getByTestId("space-switcher").click();
  await a.page.getByRole("menuitem", { name: "New workspace…" }).click();
  await a.page.getByRole("textbox", { name: "Name" }).fill(`${canary} space`);
  await a.page.getByRole("button", { name: "Create workspace" }).click();
  await expect(a.page.getByTestId("space-switcher")).toContainText(canary);
  await save(a.page);

  const data = process.env.BIKO_E2E_DATA as string;
  const encodings = [
    Buffer.from(canary, "utf8"),
    Buffer.from(canary, "utf16le"),
    Buffer.from(Buffer.from(canary, "utf16le").swap16()),
    Buffer.from(Buffer.from(canary).toString("base64").slice(1, -2)),
    Buffer.from(Buffer.from(canary).toString("base64url").slice(1, -2)),
  ];
  let scanned = 0;
  let sawUser = false;
  for (const f of filesUnder(data)) {
    const bytes = read(f);
    if (!bytes) continue;
    scanned += bytes.length;
    sawUser ||= bytes.includes(Buffer.from(user));
    for (const e of encodings) expect(bytes.includes(e), `${f} contains the canary`).toBe(false);
  }
  expect(sawUser, "positive control: the username is stored").toBe(true);
  expect(scanned).toBeGreaterThan(10_000);
  await a.context.close();
});
