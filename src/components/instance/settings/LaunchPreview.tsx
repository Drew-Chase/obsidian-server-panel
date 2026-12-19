import { useLaunchPreview, type LaunchPreviewInput } from "../../../api/instances";
import { useDebouncedValue } from "../../ui/useDebouncedValue";

const PREVIEW_DEBOUNCE_MS = 300;

export function LaunchPreview({ id, input, isValid }: { id: number; input: LaunchPreviewInput; isValid: boolean }) {
  const debounced = useDebouncedValue(input, PREVIEW_DEBOUNCE_MS);
  const preview = useLaunchPreview(id, debounced, isValid);
  return (
    <div className="space-y-1.5">
      <p className="text-sm font-medium text-ink-2">Launch command</p>
      {preview.error ? (
        <p className="text-sm text-rose">{preview.error.message}</p>
      ) : (
        <pre
          data-native-scroll
          className="max-h-40 overflow-auto whitespace-pre-wrap break-all rounded-control border border-line bg-input px-3 py-2 font-mono text-xs text-ink-2"
        >
          {preview.data?.command ?? "…"}
        </pre>
      )}
    </div>
  );
}
