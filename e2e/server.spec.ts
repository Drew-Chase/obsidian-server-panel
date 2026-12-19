import type { Page } from "@playwright/test";
import { eulaAccepted, FAKE_JAVA_VERSION } from "./support/env";
import { expect, test } from "./support/test";

const SERVER_NAME = "E2E server";
const NOTE = { name: "e2e-note.txt", mimeType: "text/plain", buffer: Buffer.from("written before the backup\n") };

test.describe.configure({ mode: "serial" });
test.skip(
  !eulaAccepted,
  "creating a server accepts the Minecraft EULA (https://aka.ms/MinecraftEULA); set MINECRAFT_EULA=true to run these tests",
);
test.skip(process.platform === "win32", "the stand-in Java is a shell script");

let instanceUrl = "";

async function openTab(page: Page, tab: string) {
  await page.goto(`${instanceUrl}/${tab}`);
  await expect(page.getByRole("heading", { name: SERVER_NAME })).toBeVisible();
}

async function expectStatus(page: Page, status: RegExp) {
  await expect(page.getByText(status).first()).toBeVisible({ timeout: 30_000 });
}

async function openFiles(page: Page) {
  await openTab(page, "content?section=files");
  await expect(page.getByRole("button", { name: "Upload", exact: true })).toBeVisible();
}

test("creates a custom jar server", async ({ page }) => {
  await page.goto("/settings/java");
  await page.getByRole("button", { name: "Detect system Java" }).click();
  await expect(page.getByText(`Java ${FAKE_JAVA_VERSION}`).first()).toBeVisible();

  await page.goto("/instances/new");
  await page.getByRole("radio", { name: /Custom jar/ }).check({ force: true });
  await page.getByLabel("Minecraft version").fill("1.21.4");
  await page.locator('input[type="file"][accept*=".jar"]').setInputFiles({
    name: "server.jar",
    mimeType: "application/java-archive",
    buffer: Buffer.from("not a real server; the fake Java ignores it"),
  });
  const java = page.getByRole("combobox", { name: "Java runtime" });
  await java.click();
  await java.fill(FAKE_JAVA_VERSION);
  await page.getByRole("option", { name: new RegExp(`Java ${FAKE_JAVA_VERSION.replaceAll(".", "\\.")}`) }).click();
  await expect(page.locator("dd", { hasText: `Java ${FAKE_JAVA_VERSION}` })).toBeVisible();
  await page.getByLabel("Name").fill(SERVER_NAME);
  await page.getByRole("checkbox", { name: /Minecraft EULA/ }).check({ force: true });
  await page.getByRole("button", { name: "Create server" }).click();

  await expect(page).toHaveURL(/\/instances\/\d+(\/console)?$/, { timeout: 60_000 });
  instanceUrl = new URL(page.url()).pathname.replace(/\/console$/, "");
  await expect(page.getByRole("heading", { name: SERVER_NAME })).toBeVisible();
  await expectStatus(page, /^stopped$/i);
});

test("starts the server", async ({ page }) => {
  await openTab(page, "console");
  await page.getByRole("button", { name: "Start", exact: true }).click();
  await expectStatus(page, /^running$/i);
  await expect(page.getByRole("log", { name: "Server console" })).toContainText("Done (0.1s)!");
});

test("sends a console command and shows the reply", async ({ page }) => {
  await openTab(page, "console");
  const command = page.getByRole("textbox", { name: "Server command" });
  await expect(command).toBeEnabled();
  await command.fill("list");
  await command.press("Enter");
  await expect(page.getByRole("log", { name: "Server console" })).toContainText("There are 0 of a max of 20 players online");
});

test("uploads a file", async ({ page }) => {
  await openFiles(page);
  const chooser = page.waitForEvent("filechooser");
  await page.getByRole("button", { name: "Upload", exact: true }).click();
  await (await chooser).setFiles(NOTE);
  await expect(page.getByRole("row", { name: new RegExp(NOTE.name) })).toBeVisible();
});

test("backs up the running server", async ({ page }) => {
  await openTab(page, "backups");
  await expect(page.getByRole("heading", { name: "No backups yet" })).toBeVisible();
  await page.getByRole("button", { name: "Back up now" }).click();
  await expect(page.getByText("DONE", { exact: true })).toBeVisible({ timeout: 60_000 });
  await expect(page.getByRole("button", { name: "Restore", exact: true })).toHaveCount(1);

  await openTab(page, "console");
  await expect(page.getByRole("log", { name: "Server console" })).toContainText("Saved the game");
});

test("restores the backup after the file is deleted", async ({ page }) => {
  await openTab(page, "console");
  await page.getByRole("button", { name: "Stop", exact: true }).click();
  await expectStatus(page, /^stopped$/i);

  await openFiles(page);
  const row = page.getByRole("row", { name: new RegExp(NOTE.name) });
  await row.click();
  await page.getByRole("button", { name: "Delete", exact: true }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Delete", exact: true }).click();
  await expect(row).toHaveCount(0);

  await openTab(page, "backups");
  await page.getByRole("button", { name: "Restore", exact: true }).click();
  await page.getByRole("button", { name: "Confirm restore" }).click();
  await expect(page.getByText("DONE", { exact: true })).toBeVisible({ timeout: 60_000 });

  await openFiles(page);
  await expect(page.getByRole("row", { name: new RegExp(NOTE.name) })).toBeVisible();
});
