import { Link } from "@tanstack/react-router";
import { Monitor, Moon, PanelLeftClose, PanelLeftOpen, Sun } from "lucide-react";

import { useCommand } from "@/shared/api";
import { ScrollPane, Segmented, Tip, cn } from "@/shared/ui";

import { Brand } from "../brand";
import { PAGES } from "../navigation";
import { nextTheme, useResolvedTheme, useTheme, type ThemePreference } from "../theme";

const THEMES: readonly { value: ThemePreference; label: string }[] = [
  { value: "light", label: "Light" },
  { value: "system", label: "Auto" },
  { value: "dark", label: "Dark" },
];

const THEME_ICON = { light: Sun, system: Monitor, dark: Moon } as const;

function NavList({ collapsed }: { collapsed: boolean }) {
  const sections = [...new Set(PAGES.map((p) => p.section))];
  return (
    <nav aria-label="Pages" className="grid px-2.5">
      {sections.map((section) => (
        <div key={section} className="grid">
          {collapsed ? (
            <div aria-hidden className="mx-2.5 my-1.75 h-px bg-border" />
          ) : (
            <p className="px-2.5 pt-2.5 pb-0.75 text-[10px] font-semibold tracking-[0.09em] text-subtle uppercase">
              {section}
            </p>
          )}
          {PAGES.filter((p) => p.section === section).map((page) => {
            const Icon = page.icon;
            const link = (
              <Link
                to={page.to}
                activeOptions={{ exact: page.to === "/", includeSearch: false }}
                className={cn(
                  "group/page relative flex h-7.25 items-center gap-2.5 rounded-control text-sm font-medium text-muted transition-colors duration-150 hover:bg-gray-3 hover:text-text",
                  "data-[status=active]:bg-gray-3 data-[status=active]:font-semibold data-[status=active]:text-text",
                  // The marker of the current page, at the edge of the sidebar.
                  "before:absolute before:inset-y-1.25 before:-left-2.5 before:hidden before:w-0.75 before:rounded-r-full before:bg-linear-to-b before:from-(--brand-1) before:via-(--brand-3) before:to-(--brand-4) data-[status=active]:before:block",
                  collapsed ? "justify-center" : "px-2.5",
                )}
              >
                <Icon
                  size={16}
                  aria-hidden
                  className="shrink-0 group-data-[status=active]/page:text-accent"
                />
                {collapsed ? <span className="sr-only">{page.title}</span> : page.title}
              </Link>
            );
            return collapsed ? (
              <Tip key={page.to} content={page.title}>
                {link}
              </Tip>
            ) : (
              <div key={page.to}>{link}</div>
            );
          })}
        </div>
      ))}
    </nav>
  );
}

/** The theme control: every choice side by side, or one button that steps through them. */
function ThemeControl({ collapsed }: { collapsed: boolean }) {
  const [theme, setTheme] = useTheme();
  const shown = useResolvedTheme();
  if (!collapsed) {
    return <Segmented label="Theme" value={theme} options={THEMES} onChange={setTheme} />;
  }
  const Icon = THEME_ICON[theme];
  const name = THEMES.find((t) => t.value === theme)?.label ?? theme;
  const current = `Theme: ${name}${theme === "system" ? ` (${shown})` : ""}`;
  return (
    <Tip content={current}>
      <button
        type="button"
        aria-label={`Change theme. ${current}`}
        onClick={() => {
          setTheme(nextTheme(theme));
        }}
        className="grid h-7.25 place-items-center rounded-control text-muted hover:bg-gray-3 hover:text-text"
      >
        <Icon size={16} aria-hidden />
      </button>
    </Tip>
  );
}

/** Grouped navigation; collapses to an icon rail (shortcut "["). */
export function Sidebar({ collapsed, onToggle }: { collapsed: boolean; onToggle: () => void }) {
  // The first open after the computer was started has the large opening screen instead.
  const laterOpen = useCommand("get_start_status", {}).data?.firstOpen === false;
  return (
    <aside
      className={cn(
        "flex shrink-0 flex-col border-r border-border bg-sidebar transition-[width] duration-200",
        collapsed ? "w-17" : "w-52",
      )}
    >
      <Brand collapsed={collapsed} animated={laterOpen} />
      <ScrollPane className="pb-2">
        <NavList collapsed={collapsed} />
      </ScrollPane>
      <div className="grid gap-1.5 border-t border-border p-2.5 pt-2">
        <ThemeControl collapsed={collapsed} />
        <button
          type="button"
          onClick={onToggle}
          aria-label={collapsed ? "Expand sidebar" : "Collapse sidebar"}
          className={cn(
            "flex h-6.5 items-center gap-2.5 rounded-control text-xs text-subtle hover:bg-gray-3 hover:text-text",
            collapsed ? "justify-center" : "px-2.5",
          )}
        >
          {collapsed ? (
            <PanelLeftOpen size={16} aria-hidden />
          ) : (
            <PanelLeftClose size={16} aria-hidden />
          )}
          {collapsed ? null : "Collapse"}
        </button>
      </div>
    </aside>
  );
}
