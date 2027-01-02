/** Small owned building blocks styled with the design tokens. */
import { useLayoutEffect, useRef, type ButtonHTMLAttributes, type ReactNode } from "react";
import { Switch as RadixSwitch, ToggleGroup, Tooltip } from "radix-ui";
import { X } from "lucide-react";

export function cn(...parts: (string | false | null | undefined)[]): string {
  return parts.filter(Boolean).join(" ");
}

type ButtonProps = ButtonHTMLAttributes<HTMLButtonElement> & {
  variant?: "primary" | "secondary" | "ghost";
  size?: "sm" | "md";
};

const VARIANTS = {
  // The gradient reaches under the border, which would otherwise repeat it.
  primary:
    "bg-(image:--brand-fill) bg-origin-border text-white hover:brightness-110 border-transparent",
  secondary: "bg-raised text-text hover:bg-gray-3 border-border",
  ghost: "bg-transparent text-muted hover:bg-gray-3 hover:text-text border-transparent",
} as const;

export function Button({ variant = "secondary", size = "md", className, ...props }: ButtonProps) {
  return (
    <button
      type="button"
      className={cn(
        "inline-flex items-center justify-center gap-1.5 rounded-control border font-medium whitespace-nowrap",
        "transition-[background-color,color,filter,scale] duration-150 active:scale-97 disabled:pointer-events-none disabled:opacity-50",
        size === "sm" ? "h-7 px-2 text-xs" : "h-8 px-3 text-xs",
        VARIANTS[variant],
        className,
      )}
      {...props}
    />
  );
}

/** A labelled hover/focus hint. Text only: never the sole carrier of information. */
export function Tip({ content, children }: { content: ReactNode; children: ReactNode }) {
  return (
    <Tooltip.Root delayDuration={250}>
      <Tooltip.Trigger asChild>{children}</Tooltip.Trigger>
      <Tooltip.Portal>
        <Tooltip.Content
          sideOffset={6}
          className="z-50 max-w-72 rounded-control border border-border bg-raised px-2.5 py-1.5 text-xs text-text shadow-overlay"
        >
          {content}
        </Tooltip.Content>
      </Tooltip.Portal>
    </Tooltip.Root>
  );
}

export const TipProvider = Tooltip.Provider;

export function Switch({
  checked,
  onCheckedChange,
  label,
  disabled,
}: {
  checked: boolean;
  onCheckedChange: (checked: boolean) => void;
  label: string;
  disabled?: boolean;
}) {
  return (
    <RadixSwitch.Root
      checked={checked}
      onCheckedChange={onCheckedChange}
      aria-label={label}
      disabled={disabled ?? false}
      className="h-4.5 w-8 shrink-0 rounded-full border border-border-strong bg-gray-4 transition-colors duration-200 data-[state=checked]:border-accent data-[state=checked]:bg-accent disabled:opacity-50"
    >
      <RadixSwitch.Thumb className="block size-3 translate-x-0.5 rounded-full bg-white shadow-sm ring-1 ring-black/10 transition-transform duration-200 data-[state=checked]:translate-x-4" />
    </RadixSwitch.Root>
  );
}

/** Keeps the thumb of a {@link Segmented} under the chosen option, whatever moves it. */
function useThumb(value: string | null) {
  const group = useRef<HTMLDivElement>(null);
  const thumb = useRef<HTMLSpanElement>(null);
  useLayoutEffect(() => {
    const [root, mark] = [group.current, thumb.current];
    if (root === null || mark === null) return undefined;
    const place = () => {
      const chosen = root.querySelector<HTMLElement>("[data-state=on]");
      // Hidden until it is first placed, so that it slides only between options.
      mark.hidden = chosen === null;
      if (chosen === null) return;
      mark.style.width = `${String(chosen.offsetWidth)}px`;
      mark.style.height = `${String(chosen.offsetHeight)}px`;
      mark.style.translate = `${String(chosen.offsetLeft)}px ${String(chosen.offsetTop)}px`;
    };
    place();
    const observer = new ResizeObserver(place);
    observer.observe(root);
    return () => {
      observer.disconnect();
    };
  }, [value]);
  return { group, thumb };
}

/** A choice between a few options side by side; `null` when none of them applies. */
export function Segmented<T extends string>({
  value,
  options,
  onChange,
  label,
}: {
  value: T | null;
  /** `hint` says in full what a short label stands for. */
  options: readonly { value: T; label: string; hint?: string }[];
  onChange: (value: T) => void;
  label: string;
}) {
  const { group, thumb } = useThumb(value);
  return (
    <ToggleGroup.Root
      ref={group}
      type="single"
      value={value ?? ""}
      aria-label={label}
      onValueChange={(next) => {
        const option = options.find((o) => o.value === next);
        if (option !== undefined) onChange(option.value);
      }}
      className="relative inline-flex max-w-full flex-wrap rounded-control bg-sunken p-0.5"
    >
      <span
        ref={thumb}
        hidden
        aria-hidden
        className="absolute top-0 left-0 rounded-item bg-raised shadow-[0_1px_4px_rgb(10_10_40/0.22)] transition-[translate,width] duration-280 ease-out"
      />
      {options.map((o) => (
        <ToggleGroup.Item
          key={o.value}
          value={o.value}
          title={o.hint}
          className="relative h-6 grow rounded-item px-2.5 text-xs font-semibold whitespace-nowrap text-muted transition-colors duration-200 hover:text-text data-[state=on]:text-text"
        >
          {o.label}
        </ToggleGroup.Item>
      ))}
    </ToggleGroup.Root>
  );
}

export function Chip({
  children,
  onRemove,
  label,
}: {
  children: ReactNode;
  onRemove: () => void;
  label: string;
}) {
  return (
    <span className="inline-flex h-6 items-center gap-1 rounded-full border border-border bg-surface pr-1 pl-2.5 text-xs">
      {children}
      <button
        type="button"
        aria-label={label}
        onClick={onRemove}
        className="grid size-4 place-items-center rounded-full text-subtle hover:bg-gray-4 hover:text-text"
      >
        <X size={12} aria-hidden />
      </button>
    </span>
  );
}

export function Skeleton({ className }: { className?: string }) {
  return <div aria-hidden data-loading className={cn("shimmer rounded-card", className)} />;
}

export function Kbd({ children }: { children: ReactNode }) {
  return (
    <kbd className="rounded border border-border bg-sunken px-1.5 py-0.5 font-mono text-[11px] text-muted">
      {children}
    </kbd>
  );
}

/** A labelled figure inside a description list (`<dl>`). */
export function Stat({ label, value }: { label: string; value: ReactNode }) {
  return (
    <div className="min-w-0">
      <dt className="text-xs text-subtle">{label}</dt>
      <dd className="text-sm font-medium break-words" data-numeric>
        {value}
      </dd>
    </div>
  );
}
