/** How starting went, shaped like the core's `get_start_status`. */
import type { BackupInfo, StartProblem, StartStatus } from "@veyra/contracts";

const READY: StartStatus = {
  phase: "ready",
  problem: null,
  reference: null,
  recoverable: false,
  backups: [],
};

/** The status after `problem`, or of a normal start. */
export function startStatus(problem: StartProblem | null, backups: BackupInfo[]): StartStatus {
  if (problem === null) return READY;
  // Another copy of Veyra is using the database, so nothing may be replaced.
  const recoverable = problem !== "alreadyRunning";
  return {
    phase: "failed",
    problem,
    reference: "00000000-0000-4000-8000-000000000000",
    recoverable,
    backups: recoverable ? backups : [],
  };
}
