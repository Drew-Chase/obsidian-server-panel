import { Icon } from "@iconify-icon/react";
import type { LogAnalysis } from "../../../api/logs";

export function LogHints({ analysis }: { analysis: LogAnalysis | undefined }) {
  if (!analysis || (analysis.hints.length === 0 && !analysis.summary)) return null;
  return (
    <section className="flex gap-3 rounded-panel border border-amber/40 bg-amber/10 px-4 py-3">
      <Icon icon="lucide:lightbulb" width={18} height={18} className="mt-0.5 shrink-0 text-amber" />
      <div className="min-w-0 flex-1 space-y-2">
        <p className="font-mono text-[11px] tracking-wider text-amber uppercase">What went wrong</p>
        {analysis.summary && <p className="font-mono text-xs break-words text-ink-2">{analysis.summary}</p>}
        {analysis.hints.length > 0 && (
          <ul className="list-disc space-y-1 pl-4 text-sm text-ink-1">
            {analysis.hints.map((hint) => (
              <li key={hint}>{hint}</li>
            ))}
          </ul>
        )}
      </div>
    </section>
  );
}
