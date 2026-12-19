export const FAKE_JAVA_VERSION = "21.0.99";
export const AUTH_STATE = "test-results/.auth/admin.json";

export interface Account {
  username: string;
  password: string;
  setupCode: string;
}

function required(name: string): string {
  const value = process.env[name];
  if (!value) throw new Error(`${name} is unset; the tests run through playwright.config.ts, which sets it`);
  return value;
}

export function account(): Account {
  return {
    username: "e2e-admin",
    password: required("OBSIDIAN_E2E_PASSWORD"),
    setupCode: required("OBSIDIAN_E2E_SETUP_CODE"),
  };
}

/** Creating a server accepts the Minecraft EULA for it, which only the person running the tests may agree to. */
export const eulaAccepted = process.env.MINECRAFT_EULA === "true";
