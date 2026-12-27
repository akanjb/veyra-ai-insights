/**
 * What a browser tab shows instead of the dashboard. Only the desktop app can reach the
 * core that reads and stores usage, so a tab has no numbers, and says so.
 */
import { Card } from "@/shared/ui";

import { Screen } from "./screen";

function Command({ children }: { children: string }) {
  return <code className="font-mono text-xs break-all">{children}</code>;
}

export function OutsideApp() {
  return (
    <Screen>
      <Card title="Open the Veyra app to see your usage">
        <div className="grid gap-3 text-sm">
          <p>
            The Veyra desktop app reads your AI tools&apos; logs and keeps your usage on this
            device. A browser tab cannot reach it, so there is nothing to show here.
          </p>
          {import.meta.env.DEV ? (
            <p className="text-muted">
              Run <Command>pnpm dev</Command> in the project folder and use the window it opens. To
              work on the dashboard with made-up numbers, run{" "}
              <Command>pnpm --filter @veyra/desktop dev:sample</Command> instead.
            </p>
          ) : null}
        </div>
      </Card>
    </Screen>
  );
}
