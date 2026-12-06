import { expect, newNote, profile, signUp, test, uniqueName } from "./helpers";

const PW = "correct horse battery staple";

test("a link: one click peeks, a second on it or the bubble opens", async ({ browser }) => {
  const { page } = await profile(browser);
  await signUp(page, uniqueName("links"), PW);
  await page.evaluate(() => {
    const w = window as unknown as { opened: string[] };
    w.opened = [];
    window.open = (url?: string | URL) => {
      w.opened.push(String(url));
      return null;
    };
  });
  const opened = () => page.evaluate(() => (window as unknown as { opened: string[] }).opened);
  await newNote(page);
  await page.keyboard.type("Links\n\nRead [the docs](https://example.com/docs/) first.");
  const link = page.locator(".cm-md-link", { hasText: "the docs" });
  // Not one still fading out.
  const bubble = page.locator(".cm-md-peek-bubble:not(.is-leaving)");
  // Playwright won't point at the bubble while it pops in, and its retries
  // back off past the second the bubble stays unhovered.
  const popped = () =>
    bubble.evaluate((b) => Promise.all(b.getAnimations().map((a) => a.finished)).then(() => {}));

  // One click places the caret and peeks; unhovered, it's gone after a second.
  await link.click();
  await expect(bubble).toBeVisible();
  await expect(bubble).toContainText("example.com/docs");
  await expect(bubble).not.toContainText("https://");
  await page.waitForTimeout(1300);
  await expect(bubble).toHaveCount(0);
  expect(await opened()).toEqual([]);

  // A second click on the link opens it.
  await link.click();
  await expect(bubble).toBeVisible();
  await link.click();
  expect(await opened()).toEqual(["https://example.com/docs/"]);
  await expect(bubble).toHaveCount(0);

  // The bubble stays while the pointer's on it, goes as soon as it leaves
  // once the second is up, and opens the link on a click.
  await link.click();
  await popped();
  await bubble.hover();
  await page.waitForTimeout(1500);
  await expect(bubble).toBeVisible();
  await page.mouse.move(5, 5);
  await expect(bubble).toHaveCount(0, { timeout: 400 });
  await link.click();
  await popped();
  await bubble.click();
  expect(await opened()).toEqual(["https://example.com/docs/", "https://example.com/docs/"]);

  // A double-click opens it once.
  await link.dblclick();
  expect(await opened()).toHaveLength(3);

  // Typing in the link edits it, and the peek goes.
  await link.click();
  await expect(bubble).toBeVisible();
  await page.keyboard.type("x");
  await expect(bubble).toHaveCount(0, { timeout: 400 });
  expect(await opened()).toHaveLength(3);
});
