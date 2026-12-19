import {readdirSync, readFileSync, statSync} from "node:fs";
import {createRequire} from "node:module";
import {join} from "node:path";
import {fileURLToPath} from "node:url";
import {getIcons} from "@iconify/utils";
import type {IconifyJSON} from "@iconify/types";
import type {Plugin} from "vite";

const VIRTUAL_ID = "virtual:bundled-icons";
const RESOLVED_ID = `\0${VIRTUAL_ID}`;
const COLLECTIONS = ["lucide", "simple-icons"];
const ICON_NAME = new RegExp(`["'\`](${COLLECTIONS.join("|")}):([a-z0-9-]+)["'\`]`, "g");
const srcDir = fileURLToPath(new URL("./src/", import.meta.url));
const require = createRequire(import.meta.url);

function* sourceFiles(dir: string): Generator<string> {
    for (const entry of readdirSync(dir)) {
        const path = join(dir, entry);
        if (statSync(path).isDirectory()) {
            yield* sourceFiles(path);
        } else if (/\.tsx?$/.test(entry)) {
            yield path;
        }
    }
}

function usedIcons(): Map<string, Set<string>> {
    const used = new Map(COLLECTIONS.map((prefix) => [prefix, new Set<string>()]));
    for (const file of sourceFiles(srcDir)) {
        for (const match of readFileSync(file, "utf8").matchAll(ICON_NAME)) {
            used.get(match[1])!.add(match[2]);
        }
    }
    return used;
}

function bundledCollections(): IconifyJSON[] {
    const collections: IconifyJSON[] = [];
    for (const [prefix, names] of usedIcons()) {
        const data: IconifyJSON = JSON.parse(readFileSync(require.resolve(`@iconify-json/${prefix}/icons.json`), "utf8"));
        const subset = getIcons(data, [...names]);
        if (!subset) {
            continue;
        }
        const missing = [...names].filter((name) => !(name in subset.icons) && !(name in (subset.aliases ?? {})));
        if (missing.length > 0) {
            throw new Error(`Unknown ${prefix} icons: ${missing.join(", ")}`);
        }
        collections.push(subset);
    }
    return collections;
}

export function bundledIcons(): Plugin {
    return {
        name: "bundled-icons",
        resolveId: (id) => (id === VIRTUAL_ID ? RESOLVED_ID : null),
        load(id) {
            if (id !== RESOLVED_ID) {
                return null;
            }
            return [
                `import {addAPIProvider, addCollection} from "@iconify-icon/react";`,
                `addAPIProvider("", {resources: []});`,
                ...bundledCollections().map((collection) => `addCollection(${JSON.stringify(collection)});`),
            ].join("\n");
        },
        configureServer(server) {
            const refresh = (file: string) => {
                if (!file.startsWith(srcDir) || !/\.tsx?$/.test(file)) {
                    return;
                }
                const mod = server.moduleGraph.getModuleById(RESOLVED_ID);
                if (mod) {
                    server.moduleGraph.invalidateModule(mod);
                }
            };
            server.watcher.on("add", refresh);
            server.watcher.on("change", refresh);
        },
    };
}
