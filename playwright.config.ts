import { defineConfig, devices } from "@playwright/test";
import { AUTH_STATE } from "./e2e/support/env";

const chrome = process.env.OBSIDIAN_E2E_CHROME;

export default defineConfig({
  testDir: "e2e",
  globalSetup: "./e2e/global-setup.ts",
  fullyParallel: false,
  workers: 1,
  forbidOnly: Boolean(process.env.CI),
  retries: 0,
  timeout: 60_000,
  expect: { timeout: 15_000 },
  reporter: process.env.CI ? [["list"], ["html", { open: "never" }]] : "list",
  use: {
    ...devices["Desktop Chrome"],
    viewport: { width: 1440, height: 900 },
    launchOptions: chrome ? { executablePath: chrome } : {},
    trace: "retain-on-failure",
    screenshot: "only-on-failure",
  },
  projects: [
    { name: "setup", testMatch: "setup.spec.ts" },
    {
      name: "server",
      testMatch: "server.spec.ts",
      dependencies: ["setup"],
      use: { storageState: AUTH_STATE },
    },
  ],
});
