import {readdirSync, readFileSync, statSync} from "node:fs";
import {createRequire} from "node:module";
import {join} from "node:path";
import {fileURLToPath} from "node:url";
import {getIcons} from "@iconify/utils";
import type {IconifyJSON} from "@iconify/types";
import {type Plugin, normalizePath} from "vite";

const VIRTUAL_ID = "virtual:bundled-icons";
const RESOLVED_ID = `\0${VIRTUAL_ID}`;
const COLLECTIONS = ["lucide", "simple-icons"];
const ICON_NAME = new RegExp(`["'\`](${COLLECTIONS.join("|")}):([a-z0-9-]+)["'\`]`, "g");
const SOURCE_FILE = /\.tsx?$/;
const srcDir = fileURLToPath(new URL("./src/", import.meta.url));
const normalizedSrcDir = normalizePath(srcDir);
const require = createRequire(import.meta.url);

function* sourceFiles(dir: string): Generator<string> {
    for (const entry of readdirSync(dir)) {
        const path = join(dir, entry);
        if (statSync(path).isDirectory()) {
            yield* sourceFiles(path);
        } else if (SOURCE_FILE.test(entry)) {
            yield path;
        }
    }
}

function usedIcons(): Map<string, string[]> {
    const used = new Map(COLLECTIONS.map((prefix) => [prefix, new Set<string>()]));
    for (const file of sourceFiles(srcDir)) {
        for (const match of readFileSync(file, "utf8").matchAll(ICON_NAME)) {
            used.get(match[1])!.add(match[2]);
        }
    }
    return new Map([...used].map(([prefix, names]) => [prefix, [...names].sort()]));
}

function iconSetKey(used: Map<string, string[]>): string {
    return JSON.stringify([...used]);
}

function bundledCollections(used: Map<string, string[]>): IconifyJSON[] {
    const collections: IconifyJSON[] = [];
    for (const [prefix, names] of used) {
        if (names.length === 0) {
            continue;
        }
        const data: IconifyJSON = JSON.parse(readFileSync(require.resolve(`@iconify-json/${prefix}/icons.json`), "utf8"));
        const subset = getIcons(data, names);
        const missing = names.filter((name) => !subset || (!(name in subset.icons) && !(name in (subset.aliases ?? {}))));
        if (missing.length > 0) {
            throw new Error(`Unknown ${prefix} icons: ${missing.join(", ")}`);
        }
        collections.push(subset!);
    }
    return collections;
}

export function bundledIcons(): Plugin {
    let loadedKey = "";
    return {
        name: "bundled-icons",
        resolveId: (id) => (id === VIRTUAL_ID ? RESOLVED_ID : null),
        load(id) {
            if (id !== RESOLVED_ID) {
                return null;
            }
            const used = usedIcons();
            loadedKey = iconSetKey(used);
            // Without an API module, iconify-icon marks any icon missing from the bundle as absent instead of fetching it.
            return [
                `import {_api, addCollection} from "@iconify-icon/react";`,
                `_api.setAPIModule("", undefined);`,
                ...bundledCollections(used).map((collection) => `addCollection(${JSON.stringify(collection)});`),
            ].join("\n");
        },
        configureServer(server) {
            const onSourceChange = (file: string) => {
                const source = normalizePath(file);
                if (!source.startsWith(normalizedSrcDir) || !SOURCE_FILE.test(source)) {
                    return;
                }
                const mod = server.moduleGraph.getModuleById(RESOLVED_ID);
                if (!mod) {
                    return;
                }
                let key: string;
                try {
                    key = iconSetKey(usedIcons());
                } catch {
                    return;
                }
                if (key === loadedKey) {
                    return;
                }
                server.moduleGraph.invalidateModule(mod);
                server.ws.send({type: "full-reload"});
            };
            server.watcher.on("add", onSourceChange);
            server.watcher.on("change", onSourceChange);
            server.watcher.on("unlink", onSourceChange);
        },
    };
}
