import { cn } from "@heroui/react";
import { Icon } from "@iconify-icon/react";
import { useSlugCheck } from "../../api/hosting";
import { FormField } from "../instance/FormField";
import { useDebouncedValue } from "../ui/useDebouncedValue";
import { normalizeSlug, slugError, suggestSlug } from "./address";

const CHECK_DEBOUNCE_MS = 300;
const FALLBACK_SLUG = "server";

export interface SlugStatus {
  /** The slug the server will get. */
  slug: string;
  /** Blocks saving. */
  error: string | null;
  /** Worth knowing, but the panel resolves it, such as a taken name getting a number. */
  note: string | null;
  checking: boolean;
  available: boolean;
}

interface SlugOptions {
  /** The server being edited. Its own slug and aliases count as free. */
  instanceId?: number;
  /** The slug the server has now. Without one, a blank field takes a slug made from `name`. */
  current?: string;
  enabled: boolean;
}

export function useSlugStatus(input: string, name: string, { instanceId, current, enabled }: SlugOptions): SlugStatus {
  const typed = normalizeSlug(input);
  const fromName = current === undefined && typed === "";
  const slug = typed || current || suggestSlug(name) || FALLBACK_SLUG;
  const local = current !== undefined || typed !== "" ? slugError(typed) : null;
  const unchanged = slug === current;
  const debounced = useDebouncedValue(slug, CHECK_DEBOUNCE_MS);
  const check = useSlugCheck(debounced, instanceId, enabled && !unchanged && local === null);
  const answer = debounced === slug && check.data?.slug === slug ? check.data : undefined;
  const refused = answer && !answer.available ? (answer.reason ?? "This address cannot be used.") : null;
  const checking = enabled && !unchanged && local === null && answer === undefined && !check.isError;
  let note: string | null = null;
  if (fromName && refused) note = `${slug} is taken or not allowed, so the panel picks the next free address.`;
  else if (check.isError) note = `The address could not be checked: ${check.error.message}`;

  return {
    slug,
    error: local ?? (fromName ? null : refused),
    note,
    checking,
    available: unchanged || answer?.available === true,
  };
}

interface SlugFieldProps {
  value: string;
  onChange: (value: string) => void;
  status: SlugStatus;
  accountHost: string;
  placeholder?: string;
  isDisabled?: boolean;
  extraHint?: string;
}

export function SlugField({ value, onChange, status, accountHost, placeholder, isDisabled, extraHint }: SlugFieldProps) {
  const icon = status.checking ? "lucide:loader-circle" : status.available ? "lucide:circle-check" : "lucide:at-sign";
  return (
    <FormField
      label="Address"
      value={value}
      onChange={onChange}
      placeholder={placeholder}
      isDisabled={isDisabled}
      error={status.error}
      hint={
        <span className="block space-y-1">
          <span className="flex min-w-0 items-center gap-1.5">
            <Icon
              icon={icon}
              width={13}
              height={13}
              className={cn("shrink-0", status.checking && "animate-spin", status.available ? "text-green" : "text-ink-3")}
            />
            <span>Players join at</span>
            <code className="truncate font-mono text-ink-1">
              {status.slug}.{accountHost}
            </code>
          </span>
          {status.note && <span className="block text-amber">{status.note}</span>}
          {extraHint && <span className="block">{extraHint}</span>}
        </span>
      }
    />
  );
}
