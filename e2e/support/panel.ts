import { type ChildProcess, spawn } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { FAKE_JAVA_VERSION } from "./env";

const BOOT_TIMEOUT_MS = 120_000;
const STOP_TIMEOUT_MS = 30_000;

export interface Panel {
  baseUrl: string;
  stop: () => Promise<void>;
}

/** A developer's own OBSIDIAN_* settings, such as an admin bootstrap, would change what a fresh panel shows. */
function inheritedEnv(): NodeJS.ProcessEnv {
  return Object.fromEntries(Object.entries(process.env).filter(([name]) => !name.startsWith("OBSIDIAN_")));
}

function freePort(): Promise<number> {
  return new Promise((done, fail) => {
    const server = createServer();
    server.once("error", fail);
    server.listen(0, "127.0.0.1", () => {
      const address = server.address();
      server.close(() => (typeof address === "object" && address ? done(address.port) : fail(new Error("no port"))));
    });
  });
}

/**
 * Stands in for Java so a server starts in milliseconds without Minecraft: it answers the panel's version probe,
 * prints the line the runner treats as ready, and replies to the commands the tests and backups send.
 */
function writeFakeJava(home: string): void {
  const bin = join(home, "bin");
  mkdirSync(bin, { recursive: true });
  const script = `#!/bin/sh
for arg in "$@"; do
  if [ "$arg" = "-version" ]; then
    echo "Property settings:" >&2
    echo "    java.version = ${FAKE_JAVA_VERSION}" >&2
    echo 'openjdk version "${FAKE_JAVA_VERSION}"' >&2
    exit 0
  fi
done
say() { echo "[Server thread/INFO]: $1"; }
say "Starting the end-to-end test server"
say 'Done (0.1s)! For help, type "help"'
while IFS= read -r line; do
  case "$line" in
    stop) say "Stopping the server"; exit 0 ;;
    save-all*) say "Saved the game" ;;
    save-off) say "Automatic saving is now disabled" ;;
    save-on) say "Automatic saving is now enabled" ;;
    list) say "There are 0 of a max of 20 players online: " ;;
    *) say "Unknown or incomplete command: $line" ;;
  esac
done
`;
  const java = join(bin, "java");
  writeFileSync(java, script);
  chmodSync(java, 0o755);
}

function binaryPath(): string {
  const configured = process.env.OBSIDIAN_E2E_BINARY;
  if (configured) return resolve(configured);
  return resolve("target", "debug", process.platform === "win32" ? "obsidian.exe" : "obsidian");
}

async function waitForHealth(baseUrl: string, child: ChildProcess): Promise<void> {
  const deadline = Date.now() + BOOT_TIMEOUT_MS;
  while (Date.now() < deadline) {
    if (child.exitCode !== null) throw new Error(`the panel exited with code ${child.exitCode} before it answered`);
    const healthy = await fetch(`${baseUrl}/api/v1/health`).then((response) => response.ok).catch(() => false);
    if (healthy) return;
    await sleep(250);
  }
  throw new Error("the panel did not answer in time");
}

/** Runners outlive the panel by design, so any server a failed test left running is stopped here. */
function killRunners(dataDir: string): void {
  const runners = join(dataDir, "runners");
  if (!existsSync(runners)) return;
  for (const file of readdirSync(runners).filter((name) => name.endsWith(".pid"))) {
    const pid = Number(readFileSync(join(runners, file), "utf8").trim());
    if (!Number.isInteger(pid) || pid <= 0) continue;
    try {
      process.kill(pid, "SIGKILL");
    } catch {
      // Already gone.
    }
  }
}

export async function launchPanel(setupCode: string): Promise<Panel> {
  const binary = binaryPath();
  if (!existsSync(binary)) {
    throw new Error(`no panel binary at ${binary}; run cargo build --bin obsidian or set OBSIDIAN_E2E_BINARY`);
  }
  const root = mkdtempSync(join(tmpdir(), "obsidian-e2e-"));
  const dataDir = join(root, "data");
  const javaHome = join(root, "java");
  writeFakeJava(javaHome);
  const port = await freePort();
  const baseUrl = `http://127.0.0.1:${port}`;
  const child = spawn(binary, ["serve", "--headless"], {
    cwd: root,
    stdio: ["ignore", "inherit", "inherit"],
    env: {
      ...inheritedEnv(),
      OBSIDIAN_DATA_DIR: dataDir,
      OBSIDIAN_BIND: "127.0.0.1",
      OBSIDIAN_PORT: String(port),
      OBSIDIAN_SFTP_PORT: "0",
      OBSIDIAN_SETUP_CODE: setupCode,
      OBSIDIAN_EMBEDDED_UI: "1",
      JAVA_HOME: javaHome,
      OBSIDIAN_LOG: process.env.OBSIDIAN_LOG ?? "warn",
    },
  });
  const exited = new Promise<void>((done) => child.once("exit", () => done()));

  const stop = async () => {
    if (child.exitCode === null) {
      child.kill("SIGTERM");
      const timedOut = await Promise.race([exited.then(() => false), sleep(STOP_TIMEOUT_MS).then(() => true)]);
      if (timedOut) child.kill("SIGKILL");
    }
    killRunners(dataDir);
    rmSync(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
  };

  try {
    await waitForHealth(baseUrl, child);
  } catch (error) {
    await stop();
    throw error;
  }
  return { baseUrl, stop };
}
