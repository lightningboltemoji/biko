import { expect, lock, profile, test, uniqueName } from "./helpers";

test("a Secret Key is needed once per new device, then remembered", async ({ browser }) => {
  const user = uniqueName("sk");
  const a = await profile(browser);
  await a.page.goto("/signup");
  await a.page.getByLabel("Username").fill(user);
  await a.page.getByLabel("Password", { exact: true }).fill("weak");
  await a.page.getByLabel("Password again").fill("weak");
  await a.page.getByText("Add a Secret Key").click();
  const key = (await a.page.getByTestId("secret-key").textContent()) ?? "";
  expect(key).toMatch(/^M1(-[0-9A-Z]{5,6}){5}$/);
  const create = a.page.getByRole("button", { name: "Create account" });
  await a.page.getByText("I understand").click();
  await expect(create).toBeDisabled(); // until the key is saved
  await a.page.getByText("I've saved my Secret Key").click();
  await create.click();
  await a.page.getByTestId("space-switcher").waitFor();

  // A new device: the password alone fails; with the key it works.
  const b = await profile(browser);
  await b.page.goto("/signin");
  await b.page.getByLabel("Username").fill(user);
  await b.page.getByLabel("Password").fill("weak");
  await b.page.getByRole("button", { name: "Sign in" }).click();
  await expect(b.page.getByRole("alert")).toContainText("Wrong username or password");
  await b.page.getByText("I use a Secret Key").click();
  await b.page.getByLabel("Secret Key").fill(key.toLowerCase().replaceAll("-", " "));
  await b.page.getByRole("button", { name: "Sign in" }).click();
  await b.page.getByTestId("space-switcher").waitFor();

  // Locked and back: this device remembers the key.
  await lock(b.page);
  await b.page.getByLabel("Password").fill("weak");
  await expect(b.page.getByText("This device has your Secret Key.")).toBeVisible();
  await b.page.getByRole("button", { name: "Sign in" }).click();
  await b.page.getByTestId("space-switcher").waitFor();
  await a.context.close();
  await b.context.close();
});
