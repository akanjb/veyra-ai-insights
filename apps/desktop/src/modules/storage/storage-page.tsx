/** The Storage page: Veyra's own database, what it holds, and its backups (ADR-033). */
import type { AuditedAction, MonthEvents, StorageOverview, TableBytes } from "@veyra/contracts";

import { useCommand, useCommandMutation } from "@/shared/api";
import { DataTable } from "@/shared/charts";
import { systemTimeZone } from "@/shared/filters";
import { fmt } from "@/shared/format";
import { Button, Card, ErrorState, FormError, Skeleton, Stat } from "@/shared/ui";

import { BackupList } from "./backup-list";
import { CopyDiagnostics } from "./copy-diagnostics";
import { DeleteData } from "./delete-data";

function Footprint({ storage }: { storage: StorageOverview }) {
  return (
    <Card title="Database">
      <dl className="grid grid-cols-2 gap-3 md:grid-cols-4">
        <Stat label="Size on disk" value={fmt.bytes(storage.databaseBytes)} />
        <Stat label="Events" value={fmt.integer(storage.events)} />
        <Stat
          label="First event"
          value={storage.firstEventAt === null ? fmt.MISSING : fmt.dateTime(storage.firstEventAt)}
        />
        <Stat label="Backups" value={fmt.integer(storage.backups.length)} />
      </dl>
    </Card>
  );
}

function Backups({ storage }: { storage: StorageOverview }) {
  const create = useCommandMutation("create_backup");
  return (
    <Card title="Backups">
      <div className="grid gap-3">
        <p className="text-xs text-muted">
          Veyra backs up its database once a day and keeps the newest {String(storage.keptBackups)},
          and a few more taken before deletions. Your tools&apos; own files are never touched.
        </p>
        <BackupList backups={storage.backups} />
        <FormError error={create.error} />
        <div>
          <Button
            size="sm"
            disabled={create.isPending}
            onClick={() => {
              create.mutate({});
            }}
          >
            {create.isPending ? "Backing up…" : "Back up now"}
          </Button>
        </div>
      </div>
    </Card>
  );
}

/** What the audit log recorded lately. */
function RecentChanges({ log }: { log: readonly AuditedAction[] }) {
  return (
    <Card
      title="Recent changes"
      definition="What was changed, exported, imported or deleted in Veyra, newest first. Kept on this computer only."
    >
      {log.length === 0 ? (
        <p className="text-sm text-muted">Nothing recorded yet.</p>
      ) : (
        <DataTable<AuditedAction & { key: string }>
          caption="Recent changes"
          columns={[
            { header: "When", cell: (e) => fmt.dateTime(e.at) },
            { header: "What", cell: (e) => <span className="break-words">{e.detail}</span> },
          ]}
          rows={log.map((e, i) => ({ ...e, key: String(i) }))}
          rowKey={(e) => e.key}
        />
      )}
    </Card>
  );
}

export function StoragePage() {
  const storage = useCommand("get_storage", { timeZone: systemTimeZone() });
  if (storage.isPending) return <Skeleton className="h-80" />;
  if (storage.isError)
    return <ErrorState error={storage.error} onRetry={() => void storage.refetch()} />;
  const data = storage.data;
  return (
    <div className="grid max-w-5xl gap-4">
      <Footprint storage={data} />
      <Backups storage={data} />
      <DeleteData />
      <div className="grid gap-4 xl:grid-cols-2">
        <Card title="Events per month">
          <DataTable<MonthEvents>
            caption="Events recorded per month"
            columns={[
              { header: "Month", cell: (m) => fmt.month(m.month) },
              { header: "Events", cell: (m) => fmt.integer(m.events), numeric: true },
            ]}
            rows={[...data.months].reverse()}
            rowKey={(m) => m.month}
          />
        </Card>
        <Card title="Space per table">
          <DataTable<TableBytes>
            caption="Space each table takes, with its indexes"
            columns={[
              { header: "Table", cell: (t) => <span className="break-all">{t.table}</span> },
              { header: "Size", cell: (t) => fmt.bytes(t.bytes), numeric: true },
            ]}
            rows={data.tables}
            rowKey={(t) => t.table}
          />
        </Card>
      </div>
      <RecentChanges log={data.auditLog} />
      <Card
        title="Diagnostics"
        definition="The version, the system and the latest lines of Veyra's problem log. No project, file or usage is named."
      >
        <CopyDiagnostics />
      </Card>
    </div>
  );
}
