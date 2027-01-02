import { useEffect, useRef } from "react";

import { cn } from "@/shared/ui";

import { LogoMark, type LogoHandle } from "./logo-mark";
import { SIDEBAR_TIMELINE, poseAt } from "./logo-motion";
import { play, prefersStill } from "./play";

/** The logo and the name at the top of the sidebar; `animated` plays the logo's motion once. */
export function Brand({ collapsed, animated = false }: { collapsed: boolean; animated?: boolean }) {
  const logo = useRef<LogoHandle>(null);
  useEffect(() => {
    if (!animated || prefersStill()) return;
    return play(SIDEBAR_TIMELINE, (t) => logo.current?.draw(poseAt(t)));
  }, [animated]);
  return (
    <div
      className={cn(
        "flex shrink-0 items-center gap-2.5 pt-3.5 pb-2",
        collapsed ? "justify-center" : "px-3.5",
      )}
    >
      {/* The opening screen flies its logo here. */}
      <span data-brand-mark className="size-9 shrink-0">
        <LogoMark ref={logo} className="size-full" />
      </span>
      {collapsed ? null : <span className="text-[18px] font-bold tracking-tight">Veyra</span>}
    </div>
  );
}

/** Where the sidebar's logo is, unless there is no sidebar on screen. */
export function brandMarkPlace(): DOMRect | null {
  return document.querySelector("[data-brand-mark]")?.getBoundingClientRect() ?? null;
}
