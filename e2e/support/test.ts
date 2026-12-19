import { test as base } from "@playwright/test";

export { expect } from "@playwright/test";

export const test = base.extend({
  baseURL: async ({}, use) => {
    const url = process.env.OBSIDIAN_E2E_BASE_URL;
    if (!url) throw new Error("OBSIDIAN_E2E_BASE_URL is unset; the global setup starts the panel and sets it");
    await use(url);
  },
});
