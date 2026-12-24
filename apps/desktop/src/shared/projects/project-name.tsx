import type { ProjectRef } from "@veyra/contracts";

import { MISSING } from "@/shared/format";
import { Tip } from "@/shared/ui";

/** A project in a table row: its label, with the whole folder path on hover or focus. */
export function ProjectName({ project }: { project: ProjectRef | null }) {
  if (project === null) return MISSING;
  return (
    <Tip content={project.path}>
      <span tabIndex={0}>{project.label}</span>
    </Tip>
  );
}
