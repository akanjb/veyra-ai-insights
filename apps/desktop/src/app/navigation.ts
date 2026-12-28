/**
 * The pages of the dashboard: the single source for the sidebar, page titles, the
 * command palette and the "g" shortcuts (docs/planning/03-ux.md §2.1).
 */
import {
  Activity,
  CalendarClock,
  ChartColumnStacked,
  Cpu,
  DatabaseZap,
  Database,
  FolderGit2,
  HardDrive,
  LayoutDashboard,
  Settings,
  Wallet,
  Wrench,
  type LucideIcon,
} from "lucide-react";

/** What the header shows about the current location. */
export interface PageHeading {
  /** `null` for a path that is not a page. */
  to: PagePath | null;
  title: string;
  /** The question the page answers. */
  purpose: string;
  /** Whether the global query bar applies to this page. */
  scoped: boolean;
}

type PagePath =
  | "/"
  | "/usage"
  | "/cost"
  | "/cache"
  | "/models"
  | "/activity"
  | "/tools"
  | "/projects"
  | "/sessions"
  | "/sources"
  | "/storage"
  | "/settings";

export interface Page extends PageHeading {
  to: PagePath;
  section: string;
  icon: LucideIcon;
  /** Second key of the "g" shortcut. */
  shortcut: string;
  /** Whether single items have a page of their own under this one ("/projects/7"). */
  details?: true;
}

const OVERVIEW: Page = {
  to: "/",
  title: "Overview",
  purpose: "How am I using AI overall?",
  section: "Veyra",
  icon: LayoutDashboard,
  shortcut: "o",
  scoped: true,
};

export const PAGES: readonly Page[] = [
  OVERVIEW,
  {
    to: "/usage",
    title: "Usage",
    purpose: "What is consumed, and where?",
    section: "Analyze",
    icon: ChartColumnStacked,
    shortcut: "u",
    scoped: true,
  },
  {
    to: "/cost",
    title: "Cost",
    purpose: "What does it cost: estimated, actual, subscription?",
    section: "Analyze",
    icon: Wallet,
    shortcut: "d",
    scoped: true,
  },
  {
    to: "/cache",
    title: "Cache",
    purpose: "Is caching working, and what does it save?",
    section: "Analyze",
    icon: DatabaseZap,
    shortcut: "c",
    scoped: true,
  },
  {
    to: "/models",
    title: "Models & Providers",
    purpose: "Which models do I use and how do they compare?",
    section: "Analyze",
    icon: Cpu,
    shortcut: "m",
    scoped: true,
  },
  {
    to: "/activity",
    title: "Activity",
    purpose: "When do I work with AI?",
    section: "Analyze",
    icon: CalendarClock,
    shortcut: "a",
    scoped: true,
  },
  {
    to: "/tools",
    title: "Tools & Agents",
    purpose: "What do the agents do with their tools, and which ones fail?",
    section: "Analyze",
    icon: Wrench,
    shortcut: "l",
    scoped: true,
  },
  {
    to: "/projects",
    details: true,
    title: "Projects",
    purpose: "Which projects drive usage, and what happened in them?",
    section: "Explore",
    icon: FolderGit2,
    shortcut: "p",
    scoped: true,
  },
  {
    to: "/sessions",
    details: true,
    title: "Sessions",
    purpose: "Which sessions drove usage, and what happened in them?",
    section: "Explore",
    icon: Activity,
    shortcut: "s",
    scoped: true,
  },
  {
    to: "/sources",
    title: "Sources & Health",
    purpose: "What Veyra reads, how fresh it is, and what went wrong.",
    section: "System",
    icon: Database,
    shortcut: "h",
    scoped: false,
  },
  {
    to: "/storage",
    title: "Storage",
    purpose: "How much space Veyra takes, and its backups.",
    section: "System",
    icon: HardDrive,
    shortcut: "b",
    scoped: false,
  },
  {
    to: "/settings",
    title: "Settings",
    purpose: "Number format, subscriptions, charges and budgets.",
    section: "System",
    icon: Settings,
    shortcut: "t",
    scoped: false,
  },
];

const NOT_FOUND: PageHeading = {
  to: null,
  title: "Page not found",
  purpose: "No page of Veyra has this address.",
  scoped: false,
};

/** The page a pathname belongs to; detail pages belong to their list. */
export function pageFor(pathname: string): PageHeading {
  return (
    PAGES.find(
      (p) => pathname === p.to || (p.details === true && pathname.startsWith(`${p.to}/`)),
    ) ?? NOT_FOUND
  );
}
