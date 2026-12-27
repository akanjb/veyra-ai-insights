/**
 * A pane that scrolls, with Veyra's own scroll bar: a slim rounded thumb that widens and
 * takes the accent colour under the pointer, and can be dragged. Scrolling itself stays the
 * browser's, so the wheel, touch and the keyboard work as everywhere else.
 *
 * Small panes inside cards and dialogs keep the browser's scroll bar, styled to match in
 * global.css, where it cannot be animated.
 */
import type { ReactNode } from "react";
import { getNonce } from "get-nonce";
import { ScrollArea } from "radix-ui";

import { cn } from "./primitives";

/** The bar is wider than its thumb, so it is easy to catch at the edge of the window. */
function ScrollBar() {
  return (
    <ScrollArea.Scrollbar
      orientation="vertical"
      className="group/bar z-10 flex w-4 touch-none flex-col p-0.5 transition-opacity duration-300 select-none starting:opacity-0"
    >
      <span
        aria-hidden
        className="absolute inset-0.5 rounded-full bg-gray-4 opacity-0 transition-opacity duration-200 group-hover/bar:opacity-100 group-active/bar:opacity-100"
      />
      <ScrollArea.Thumb className="relative">
        <span
          className={cn(
            "absolute inset-y-0 right-0.5 w-1.5 rounded-full bg-(--gray-9)",
            "transition-[width,background-color,box-shadow] duration-200 ease-out",
            "group-hover/bar:w-2 group-hover/bar:bg-accent",
            "group-active/bar:w-2 group-active/bar:bg-accent-hover group-active/bar:ring-2 group-active/bar:ring-accent/30",
          )}
        />
      </ScrollArea.Thumb>
    </ScrollArea.Scrollbar>
  );
}

export function ScrollPane({
  as: Pane = "div",
  id,
  tabIndex,
  className,
  children,
}: {
  as?: "div" | "main";
  id?: string;
  tabIndex?: number;
  /** Styles of the scrolling element, such as its padding. */
  className?: string;
  children: ReactNode;
}) {
  return (
    <ScrollArea.Root type="auto" className="min-h-0 flex-1">
      <ScrollArea.Viewport
        asChild
        disableImplicitContentElement
        nonce={getNonce()}
        // Content that is too wide must stay reachable, not be cut off.
        style={{ overflowX: "auto" }}
      >
        {/* Positioned, so absolutely placed content, such as screen-reader captions, stays
            inside it instead of stretching the document. */}
        <Pane
          id={id}
          tabIndex={tabIndex}
          className={cn("relative size-full overscroll-contain", className)}
        >
          {/* Radix lays its content out as a table, which would grow with wide content. */}
          <ScrollArea.Content style={{ display: "block" }}>{children}</ScrollArea.Content>
        </Pane>
      </ScrollArea.Viewport>
      <ScrollBar />
    </ScrollArea.Root>
  );
}
