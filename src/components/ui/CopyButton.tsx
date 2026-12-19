import { Button } from "@heroui/react";
import { Icon } from "@iconify-icon/react";
import copyToClipboard from "copy-to-clipboard";
import { useState, type ReactNode } from "react";

interface CopyButtonProps {
  value: string;
  label?: string;
  /** Replaces the default look, for copy targets such as chips. */
  className?: string;
  "aria-label"?: string;
  children?: (copied: boolean) => ReactNode;
}

export function CopyButton({ value, label = "Copy", className, "aria-label": ariaLabel, children }: CopyButtonProps) {
  const [copied, setCopied] = useState(false);

  const copy = () =>
    void copyToClipboard(value, { fallbackToPrompt: true }).then((succeeded) => {
      if (!succeeded) return;
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1500);
    });

  return (
    <Button
      size="sm"
      variant="ghost"
      onPress={copy}
      aria-label={ariaLabel}
      className={className ?? "rounded-control border border-line-strong text-ink-1"}
    >
      {children ? (
        children(copied)
      ) : (
        <>
          <Icon icon={copied ? "lucide:check" : "lucide:copy"} width={14} height={14} />
          {copied ? "Copied" : label}
        </>
      )}
    </Button>
  );
}
