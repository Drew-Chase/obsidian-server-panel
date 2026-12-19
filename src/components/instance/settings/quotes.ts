export function quotesError(text: string): string | null {
  let quote: string | null = null;
  for (let i = 0; i < text.length; i++) {
    const ch = text[i];
    if (quote === "'") {
      if (ch === "'") quote = null;
    } else if (ch === "\\") {
      if (++i >= text.length) return "Ends with a backslash that escapes nothing.";
    } else if (quote === '"') {
      if (ch === '"') quote = null;
    } else if (ch === "'" || ch === '"') {
      quote = ch;
    }
  }
  return quote ? `Unclosed ${quote === '"' ? "double" : "single"} quote.` : null;
}
