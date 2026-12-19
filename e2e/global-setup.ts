import { randomBytes } from "node:crypto";
import { launchPanel } from "./support/panel";

export default async function globalSetup() {
  const setupCode = randomBytes(8).toString("hex");
  const panel = await launchPanel(setupCode);
  process.env.OBSIDIAN_E2E_BASE_URL = panel.baseUrl;
  process.env.OBSIDIAN_E2E_SETUP_CODE = setupCode;
  process.env.OBSIDIAN_E2E_PASSWORD = randomBytes(16).toString("hex");
  return panel.stop;
}
