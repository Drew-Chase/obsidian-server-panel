import type { languages } from "monaco-editor/editor/editor.api";

export const LOG_LANGUAGE = "log";

type Action = string | languages.IExpandedMonarchLanguageAction;
type Part = [source: string, action: Action];

const TIME = String.raw`\d[\dA-Za-z\-:., T]*\d`;
const LEVEL = "LEVEL";
const MESSAGE = "MESSAGE";

/** Header shapes, written with a LEVEL slot and an optional MESSAGE slot that only warnings and errors consume. */
const HEADERS: Part[][] = [
  // [21:07:13] [Server thread/INFO]: and Forge's [19Dec2026 21:07:13.123] [main/INFO] [cpw.mods.Launcher/]:
  [
    [String.raw`\[`, "delimiter"],
    [String.raw`[^\]\n]+`, "timestamp"],
    [String.raw`\] \[`, "delimiter"],
    [String.raw`[^\]\n]*?`, "thread"],
    [String.raw`\/`, "delimiter"],
    [LEVEL, ""],
    [String.raw`\]`, "delimiter"],
    [String.raw`(?: \[[^\]\n]*\])?`, "logger"],
    [String.raw`:? ?`, "delimiter"],
    [MESSAGE, ""],
  ],
  // [21:07:13 INFO]: on Paper's console and Velocity, [2026-12-19 21:07:13:123 INFO] on Bedrock
  [
    [String.raw`\[`, "delimiter"],
    [TIME, "timestamp"],
    [" ", ""],
    [LEVEL, ""],
    [String.raw`\]:? ?`, "delimiter"],
    [MESSAGE, ""],
  ],
  // 21:07:13 [INFO] on BungeeCord and Waterfall
  [
    [TIME, "timestamp"],
    [String.raw` \[`, "delimiter"],
    [LEVEL, ""],
    [String.raw`\]:? ?`, "delimiter"],
    [MESSAGE, ""],
  ],
];

const LEVELS = {
  error: { pattern: "ERROR|SEVERE|FATAL", level: "level.error", message: "message.error" },
  warn: { pattern: "WARN|WARNING", level: "level.warn", message: "message.warn" },
};
const QUIET_LEVELS = "INFO|CONFIG|DEBUG|TRACE|FINE|FINER|FINEST";

function headerRule(parts: Part[], levels: string, level: Action, message?: string) {
  const used = message ? parts : parts.filter(([source]) => source !== MESSAGE);
  const source = used.map(([part]) => (part === LEVEL ? levels : part === MESSAGE ? ".*" : part));
  const actions = used.map(([part, action]) => (part === LEVEL ? level : part === MESSAGE ? (message ?? "") : action));
  return { regex: new RegExp(`^${source.map((part) => `(${part})`).join("")}`), action: actions };
}

function headerRules(): languages.IMonarchLanguageRule[] {
  return HEADERS.flatMap((parts) => [
    ...Object.values(LEVELS).map(({ pattern, level, message }) => headerRule(parts, pattern, level, message)),
    headerRule(parts, QUIET_LEVELS, { cases: { "INFO|CONFIG": "level.info", "@default": "level.debug" } }),
  ]);
}

/** Minecraft and proxy logs, crash reports and JVM fatal error logs (hs_err_pid). */
export const logGrammar: languages.IMonarchLanguage = {
  defaultToken: "",
  tokenPostfix: ".log",
  tokenizer: {
    root: [
      ...headerRules(),
      [/^(---- )(.*)( ----)$/, ["heading", "heading", "heading"]],
      [/^(-- )(.*)( --)$/, ["section", "section", "section"]],
      [/^-{3,}\s+[A-Z][A-Z ]*\s+-{3,}$/, "heading"],
      [/^\/\/ .*$/, "comment"],
      [/^#.*$/, "comment"],
      [/^(Time|Description|Details)(:)/, ["key", "delimiter"]],
      [/^(\t+)([A-Z][\w .()/'-]*?)(:)(?= |$)/, ["", "key", "delimiter"]],
      [
        /^(\s+)(at )([\w$.<>/~-]+)(\()([^)\n]*)(\))((?: ~?\[[^\]\n]*\])?(?: \{[^}\n]*\})?)/,
        ["", "keyword", "frame", "delimiter", "frame.location", "delimiter", "frame.dim"],
      ],
      [/^(\s*)(\.\.\. \d+ (?:more|common frames omitted))/, ["", "frame.dim"]],
      [/^(\s*)(Caused by:|Suppressed:)/, ["", "level.error"]],
      [/^Exception in thread "[^"\n]*"/, "level.error"],
      [/\b(?:[a-z_$][\w$]*\.)+[A-Z][\w$]*(?:Exception|Error|Throwable)\b/, "exception"],
      [/https?:\/\/[^\s"'<>)\]]+/, "link"],
      [/"(?:[^"\\\n]|\\.)*"/, "string"],
      [/<[A-Za-z0-9_]{1,16}>/, "player"],
      [/\b[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\b/i, "number"],
      [/\b\d{1,3}(?:\.\d{1,3}){3}(?::\d+)?\b/, "number"],
      [/\b(?:true|false|null)\b/, "keyword"],
      [/[A-Za-z_$][\w$]*/, ""],
      [/\b\d+(?:\.\d+)?(?:ms|s|MB|GB|KB|MiB|GiB|KiB)?\b%?/, "number"],
    ],
  },
};

export const logThemeRules = [
  { token: "timestamp.log", foreground: "8B8B93" },
  { token: "thread.log", foreground: "B79BD0" },
  { token: "logger.log", foreground: "8B8B93", fontStyle: "italic" },
  { token: "level.info.log", foreground: "4ADE80" },
  { token: "level.debug.log", foreground: "7A6A80" },
  { token: "level.warn.log", foreground: "FFB545", fontStyle: "bold" },
  { token: "message.warn.log", foreground: "FFD08A" },
  { token: "level.error.log", foreground: "FF5A7A", fontStyle: "bold" },
  { token: "message.error.log", foreground: "FF8FA6" },
  { token: "exception.log", foreground: "FF5A7A" },
  { token: "frame.log", foreground: "C8C0CC" },
  { token: "frame.location.log", foreground: "8B8B93" },
  { token: "frame.dim.log", foreground: "5F5866" },
  { token: "heading.log", foreground: "B24BFF", fontStyle: "bold" },
  { token: "section.log", foreground: "D9A8FF", fontStyle: "bold" },
  { token: "key.log", foreground: "B79BD0" },
  { token: "link.log", foreground: "8FB8FF", fontStyle: "underline" },
  { token: "player.log", foreground: "D9A8FF" },
];
