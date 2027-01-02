/**
 * Shows the dashboard once Veyra's data is open. Until then it says that it is opening, and
 * when the database cannot be opened it says why and what can be done: restore a backup or
 * start with an empty database.
 */
import type { StartProblem, StartStatus } from "@veyra/contracts";
import { useCallback, useEffect, useState, type ReactNode } from "react";

import { BackupList, CopyDiagnostics } from "@/modules/storage";
import { useCommand, useCommandAction } from "@/shared/api";
import { Button, Card, FormError, Modal } from "@/shared/ui";

import { OpeningScreen, prefersStill } from "./brand";
import { Screen } from "./screen";

/** How often to look whether the database is open. */
const POLL_MS = 400;
/** Opening usually takes less than this, and then needs no message. */
const QUIET_MS = 500;

const PROBLEMS: Record<StartProblem, { title: string; text: string }> = {
  alreadyRunning: {
    title: "Veyra is already running",
    text: "Another copy of Veyra is using the database. Close this window and use the other one.",
  },
  newerVersion: {
    title: "This database is from a newer Veyra",
    text: "Install the latest version of Veyra to open it, or restore a backup from before the update.",
  },
  damaged: {
    title: "Veyra's database is damaged",
    text: "Restore a backup, or start with an empty database. Your tools' own files are not affected.",
  },
  other: {
    title: "Veyra could not open its database",
    text: "Another program may be holding the file, or the disk may be full. Start Veyra again first. If that does not help, restore a backup.",
  },
};

function Opening() {
  const [slow, setSlow] = useState(false);
  useEffect(() => {
    const timer = setTimeout(() => {
      setSlow(true);
    }, QUIET_MS);
    return () => {
      clearTimeout(timer);
    };
  }, []);
  return (
    <Screen>
      <p role="status" className="text-center text-sm text-muted">
        {slow ? "Opening your data. This takes longer after an update or a restore." : null}
      </p>
    </Screen>
  );
}

function StartFresh() {
  const [asking, setAsking] = useState(false);
  const fresh = useCommandAction("start_fresh");
  return (
    <>
      <Button
        size="sm"
        onClick={() => {
          setAsking(true);
        }}
      >
        Start with an empty database…
      </Button>
      <Modal
        open={asking}
        onOpenChange={(open) => {
          if (!open && !fresh.isPending) setAsking(false);
        }}
        title="Start with an empty database"
        showTitle
      >
        <div className="grid gap-3 p-5 text-sm">
          <p>
            The current file is renamed and stays in Veyra&apos;s data folder. Sources, project
            names, billing entries and settings start afresh, and usage is read again from your
            tools&apos; logs once you turn the sources on.
          </p>
          <FormError error={fresh.error} />
          <div className="flex justify-end gap-2">
            <Button
              variant="ghost"
              disabled={fresh.isPending}
              onClick={() => {
                setAsking(false);
              }}
            >
              Cancel
            </Button>
            <Button
              variant="primary"
              disabled={fresh.isPending || fresh.isSuccess}
              onClick={() => {
                fresh.mutate({});
              }}
            >
              {fresh.isSuccess ? "Restarting…" : "Start afresh and restart"}
            </Button>
          </div>
        </div>
      </Modal>
    </>
  );
}

function Failed({ status }: { status: StartStatus }) {
  const { title, text } = PROBLEMS[status.problem ?? "other"];
  return (
    <Screen>
      <Card title={title}>
        <div className="grid gap-4">
          <p role="alert" className="text-sm">
            {text}
          </p>
          {status.recoverable ? (
            <>
              <BackupList backups={status.backups} />
              <div>
                <StartFresh />
              </div>
            </>
          ) : null}
          {status.reference === null ? null : (
            <p className="text-xs break-all text-muted">Reference: {status.reference}</p>
          )}
          <CopyDiagnostics />
        </div>
      </Card>
    </Screen>
  );
}

export function StartGate({ children }: { children: ReactNode }) {
  const [settled, setSettled] = useState(false);
  const status = useCommand("get_start_status", {}, settled ? {} : { refetchMs: POLL_MS });
  const phase = status.data?.phase;
  if (!settled && phase !== undefined && phase !== "starting") setSettled(true);
  const [greeted, setGreeted] = useState(prefersStill);
  const endGreeting = useCallback(() => {
    setGreeted(true);
  }, []);
  if (status.data?.phase === "failed") return <Failed status={status.data} />;
  return (
    <>
      {/* Without an answer the pages say best themselves what does not work. */}
      {phase === "ready" || status.isError ? children : <Opening />}
      {status.data?.firstOpen === true && !greeted ? <OpeningScreen onEnd={endGreeting} /> : null}
    </>
  );
}
