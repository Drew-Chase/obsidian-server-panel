import { useState } from "react";
import { useReinstallInstance } from "../../api/instances";
import { fetchInstallScripts, type ScriptReport } from "../../api/scripts";

export function useReinstallWithReview(instanceId: number) {
  const reinstall = useReinstallInstance(instanceId);
  const [report, setReport] = useState<ScriptReport | null>(null);
  const [checking, setChecking] = useState(false);
  const [checkError, setCheckError] = useState<string | null>(null);

  const start = async () => {
    setChecking(true);
    setCheckError(null);
    try {
      const found = await fetchInstallScripts(instanceId);
      if (found) setReport(found);
      else reinstall.mutate(null);
    } catch (error) {
      setCheckError(error instanceof Error ? error.message : "The install scripts could not be checked.");
    } finally {
      setChecking(false);
    }
  };

  const confirm = (digest: string) => reinstall.mutate(digest, { onSuccess: () => setReport(null) });
  const cancel = () => setReport(null);

  return { reinstall, start, checking, checkError, report, confirm, cancel };
}
