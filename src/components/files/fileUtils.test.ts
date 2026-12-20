import { describe, expect, it } from "vitest";
import {
  baseName,
  crumbsFor,
  editorLanguage,
  formatBytes,
  isArchive,
  isSafeRelativeDir,
  isValidName,
  joinPath,
  normalizeDir,
  parentPath,
  withZipExtension,
} from "./fileUtils";

describe("paths", () => {
  it("normalises, joins and splits relative paths", () => {
    expect(normalizeDir("/world/region/")).toBe("world/region");
    expect(joinPath("", "server.properties")).toBe("server.properties");
    expect(joinPath("world", "level.dat")).toBe("world/level.dat");
    expect(parentPath("world/region/r.0.0.mca")).toBe("world/region");
    expect(parentPath("eula.txt")).toBe("");
    expect(baseName("world/region/r.0.0.mca")).toBe("r.0.0.mca");
  });

  it("builds breadcrumbs for every folder on the way", () => {
    expect(crumbsFor("")).toEqual([]);
    expect(crumbsFor("world/region")).toEqual([
      { label: "world", path: "world" },
      { label: "region", path: "world/region" },
    ]);
  });

  it("refuses names and folders that leave the instance", () => {
    expect(isValidName("notes.txt")).toBe(true);
    for (const name of ["", ".", "..", "a/b", "a\\b", "a\0b"]) expect(isValidName(name)).toBe(false);
    expect(isSafeRelativeDir("/config/mods/")).toBe(true);
    expect(isSafeRelativeDir("config/../../etc")).toBe(false);
  });
});

describe("file kinds", () => {
  it("recognises archives and adds a zip extension once", () => {
    expect(isArchive("Backup.ZIP")).toBe(true);
    expect(isArchive("world.tar.gz")).toBe(true);
    expect(isArchive("server.jar")).toBe(false);
    expect(withZipExtension("world")).toBe("world.zip");
    expect(withZipExtension("world.Zip")).toBe("world.Zip");
  });

  it("picks a Monaco language from the extension", () => {
    expect(editorLanguage("server.properties")).toBe("ini");
    expect(editorLanguage("config.YML")).toBe("yaml");
    expect(editorLanguage("README")).toBe("plaintext");
    expect(editorLanguage("latest.log")).toBe("log");
    expect(editorLanguage("crash-2026-12-19_21.07.13-server.txt")).toBe("log");
    expect(editorLanguage("hs_err_pid4242.log")).toBe("log");
    expect(editorLanguage("notes.txt")).toBe("plaintext");
  });

  it("formats sizes in binary units", () => {
    expect(formatBytes(0)).toBe("0 B");
    expect(formatBytes(512)).toBe("512 B");
    expect(formatBytes(1536)).toBe("1.5 KiB");
    expect(formatBytes(5 * 1024 ** 3)).toBe("5.0 GiB");
  });
});
