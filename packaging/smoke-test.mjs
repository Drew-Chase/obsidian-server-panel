// Boots a packaged panel, finishes setup, then installs, starts and stops a real server.
// Usage: node smoke-test.mjs (--binary <path> | --image <name>) [--loader vanilla]... [--skip-server]
import { spawn, spawnSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { parseArgs } from "node:util";

const { values: options } = parseArgs({
  options: {
    binary: { type: "string" },
    image: { type: "string" },
    loader: { type: "string", multiple: true, default: ["vanilla"] },
    version: { type: "string", default: "1.21.4" },
    port: { type: "string", default: "14250" },
    "skip-server": { type: "boolean", default: false },
  },
});

const MINUTE = 60_000;
const INSTALL_TIMEOUT = 25 * MINUTE;
const START_TIMEOUT = 10 * MINUTE;
const CONTAINER = `obsidian-smoke-${process.pid}`;

const base = `http://127.0.0.1:${options.port}`;
const account = { username: "smoke", password: randomBytes(16).toString("hex") };
const setupCode = randomBytes(8).toString("hex");
let cookie = "";

async function request(method, path, body) {
  const response = await fetch(`${base}${path}`, {
    method,
    headers: { ...(body && { "content-type": "application/json" }), ...(cookie && { cookie }) },
    body: body && JSON.stringify(body),
  });
  const text = await response.text();
  if (!response.ok) throw new Error(`${method} ${path} answered ${response.status}: ${text}`);
  const cookies = response.headers.getSetCookie();
  if (cookies.length > 0) cookie = cookies.map((value) => value.split(";")[0]).join("; ");
  return response.headers.get("content-type")?.includes("json") ? JSON.parse(text) : text;
}

const api = (method, path, body) => request(method, `/api/v1${path}`, body);

async function until(what, timeout, probe) {
  const deadline = Date.now() + timeout;
  while (Date.now() < deadline) {
    const result = await probe();
    if (result) return result;
    await sleep(1_000);
  }
  throw new Error(`timed out while waiting for ${what}`);
}

function launch() {
  const settings = { OBSIDIAN_SETUP_CODE: setupCode };
  if (options.image) {
    const args = ["run", "--rm", "--name", CONTAINER, "-p", `127.0.0.1:${options.port}:1421`];
    for (const [name, value] of Object.entries(settings)) args.push("-e", `${name}=${value}`);
    const child = spawn("docker", [...args, options.image], { stdio: "inherit" });
    return { child, stop: () => spawnSync("docker", ["stop", "--time", "60", CONTAINER], { stdio: "inherit" }) };
  }
  const dataDir = mkdtempSync(join(tmpdir(), "obsidian-smoke-"));
  const child = spawn(resolve(options.binary), ["serve", "--headless"], {
    stdio: "inherit",
    env: { ...process.env, ...settings, OBSIDIAN_DATA_DIR: dataDir, OBSIDIAN_PORT: options.port, OBSIDIAN_SFTP_PORT: "0" },
  });
  return {
    child,
    stop: async () => {
      const exited = new Promise((done) => child.once("exit", done));
      if (child.exitCode === null && child.kill()) await exited;
      rmSync(dataDir, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
    },
  };
}

async function finishSetup(child) {
  const health = await until("the panel to answer", 2 * MINUTE, () => {
    if (child.exitCode !== null) throw new Error(`the panel exited with code ${child.exitCode}`);
    return api("GET", "/health").catch(() => null);
  });
  if (!health.setup_required) throw new Error("a new panel did not ask for setup");
  const page = await request("GET", "/");
  if (!page.includes("<div id=\"root\"")) throw new Error("the web UI is missing from this build");
  await api("POST", "/setup", { ...account, setup_code: setupCode });
  await api("POST", "/auth/login", account);
  if ((await api("GET", "/health")).setup_required) throw new Error("setup did not finish");
  console.log(`setup finished on version ${health.version}`);
}

async function createServer(loader) {
  const { id } = await api("POST", "/instances", {
    name: `Smoke ${loader}`,
    loader,
    mc_version: options.version,
    accept_eula: process.env.MINECRAFT_EULA === "true",
  });
  return id;
}

async function runServer(loader, id) {
  const state = async () => (await api("GET", `/instances/${id}`)).status.state;
  const console_ = async () => JSON.stringify(await api("GET", `/instances/${id}/console?lines=200`));
  const reach = (wanted, timeout) =>
    until(`${loader} to be ${wanted}`, timeout, async () => {
      const current = await state();
      if (current === "crashed") throw new Error(`${loader} crashed: ${await console_()}`);
      return current === wanted;
    });

  await until(`${loader} to install`, INSTALL_TIMEOUT, async () => {
    const tasks = await api("GET", "/tasks");
    const failed = tasks.find((task) => task.status === "failed");
    if (failed) throw new Error(`${failed.title} failed: ${failed.error}`);
    const { status } = await api("GET", `/instances/${id}`);
    return !status.installing && tasks.every((task) => task.status !== "running");
  });
  console.log(`${loader} installed`);
  await api("POST", `/instances/${id}/power`, { action: "start" });
  await reach("running", START_TIMEOUT);
  await api("POST", `/instances/${id}/command`, { line: "list" });
  await until("the server to answer a command", MINUTE, async () => (await console_()).includes("players online"));
  await api("POST", `/instances/${id}/power`, { action: "stop" });
  await reach("stopped", 2 * MINUTE);
  await api("DELETE", `/instances/${id}`);
  console.log(`${loader} started, answered a command and stopped`);
}

if (Boolean(options.binary) === Boolean(options.image)) throw new Error("pass either --binary or --image");
if (!options["skip-server"] && process.env.MINECRAFT_EULA !== "true") {
  throw new Error("set MINECRAFT_EULA=true to accept the Minecraft EULA (https://aka.ms/MinecraftEULA) for the test servers");
}

const panel = launch();
try {
  await finishSetup(panel.child);
  if (!options["skip-server"]) {
    for (const loader of options.loader) {
      const id = await createServer(loader);
      try {
        await runServer(loader, id);
      } catch (error) {
        // Servers outlive the panel, so a failed one has to be stopped here.
        await api("POST", `/instances/${id}/power`, { action: "kill" }).catch(() => {});
        throw error;
      }
    }
  }
  console.log("smoke test passed");
} finally {
  await panel.stop();
}
