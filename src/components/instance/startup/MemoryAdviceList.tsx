import { cn } from "@heroui/react";
import { useDebouncedValue } from "../../ui/useDebouncedValue";
import { useMemoryAdvice, type MemoryAdvice } from "../../../api/system";

const ADVICE_DEBOUNCE_MS = 300;

const TONE: Record<MemoryAdvice["severity"], string> = {
  info: "text-ink-3",
  warning: "text-amber",
  error: "text-rose",
};

export function MemoryAdviceList({ memoryMaxMb, instanceId }: { memoryMaxMb: number; instanceId?: number }) {
  const debounced = useDebouncedValue(memoryMaxMb, ADVICE_DEBOUNCE_MS);
  const advice = useMemoryAdvice(debounced, instanceId);
  if (!advice.data?.length) return null;
  return (
    <ul className="space-y-1">
      {advice.data.map((item) => (
        <li key={item.code} className={cn("text-xs", TONE[item.severity])}>
          {item.message}
        </li>
      ))}
    </ul>
  );
}
