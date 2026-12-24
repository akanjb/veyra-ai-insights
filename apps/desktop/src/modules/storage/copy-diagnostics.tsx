/** Copies the facts a problem report needs. Nothing is sent anywhere. */
import { useState } from "react";

import { useCommandAction } from "@/shared/api";
import { Button, FormError } from "@/shared/ui";

export function CopyDiagnostics() {
  const diagnostics = useCommandAction("get_diagnostics");
  const [outcome, setOutcome] = useState<"copied" | Error | null>(null);
  const copy = async () => {
    setOutcome(null);
    try {
      const { text } = await diagnostics.mutateAsync({});
      await navigator.clipboard.writeText(text);
      setOutcome("copied");
    } catch (error) {
      setOutcome(error instanceof Error ? error : new Error(String(error)));
    }
  };
  return (
    <div className="flex flex-wrap items-center gap-3">
      <Button
        size="sm"
        disabled={diagnostics.isPending}
        onClick={() => {
          void copy();
        }}
      >
        Copy diagnostics
      </Button>
      <span role="status" className="text-xs text-muted">
        {outcome === "copied" ? "Copied." : null}
      </span>
      <FormError error={outcome instanceof Error ? outcome : null} />
    </div>
  );
}
