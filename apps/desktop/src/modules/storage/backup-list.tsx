/** The backups with a way to restore each, on the Storage page and after a failed start. */
import type { BackupInfo } from "@veyra/contracts";
import { useState } from "react";

import { fmt } from "@/shared/format";
import { Button } from "@/shared/ui";

import { RestoreDialog } from "./restore-dialog";

export function BackupList({ backups }: { backups: readonly BackupInfo[] }) {
  const [restoring, setRestoring] = useState<BackupInfo | null>(null);
  if (backups.length === 0) return <p className="text-sm text-muted">No backups yet.</p>;
  return (
    <>
      <ul className="grid gap-2" aria-label="Backups">
        {backups.map((b) => (
          <li key={b.name} className="flex flex-wrap items-center gap-x-3 gap-y-1 text-sm">
            <span data-numeric>{fmt.dateTime(b.createdAt)}</span>
            <span className="text-muted" data-numeric>
              {fmt.bytes(b.bytes)}
            </span>
            {b.beforeDeletion ? <span className="text-muted">Before a deletion</span> : null}
            <Button
              size="sm"
              variant="ghost"
              className="ml-auto"
              aria-label={`Restore the backup of ${fmt.dateTime(b.createdAt)}`}
              onClick={() => {
                setRestoring(b);
              }}
            >
              Restore…
            </Button>
          </li>
        ))}
      </ul>
      {restoring === null ? null : (
        <RestoreDialog
          backup={restoring}
          onClose={() => {
            setRestoring(null);
          }}
        />
      )}
    </>
  );
}
