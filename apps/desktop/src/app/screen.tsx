import type { ReactNode } from "react";

/** A message that takes the whole window, for when there is no dashboard to show. */
export function Screen({ children }: { children: ReactNode }) {
  return (
    <main className="grid h-screen justify-items-center overflow-auto p-4">
      <div className="my-auto w-full max-w-xl min-w-0">{children}</div>
    </main>
  );
}
