/**
 * An {@link ApiClient} backed by the synthetic dataset, for development in a plain
 * browser and for UI tests. It behaves like the core: sources start disabled until the
 * user consents, rescans emit `data-changed`, and errors use the same typed union.
 */
import type {
  AppInfo,
  Capability,
  CommandName,
  EventMap,
  EventName,
  Scope,
  SourceSummary,
  StartProblem,
} from "@veyra/contracts";

import { daysInclusive } from "../../filters/dates";
import type { ApiClient, CommandRequest, CommandResponse } from "../api-client";
import { ApiCallError } from "../api-errors";
import type { Flat } from "./aggregate";
import { generateSessions, type FixtureSession } from "./dataset";
import { activity } from "./activity-view";
import { FixtureBilling } from "./billing-view";
import { listenerHandlers } from "./listeners-view";
import { cache } from "./cache-view";
import { costView } from "./cost-view";
import { exportPreview } from "./export-view";
import { sessionDetail } from "./session-view";
import { startStatus } from "./start-view";
import { FixtureStorage, deletePreview, deletionMatches } from "./storage-view";
import { models } from "./models-view";
import { costAssumptions } from "./pricing-view";
import { FixtureProjects } from "./projects-view";
import { tools } from "./tools-view";
import { usage } from "./usage-view";
import { whatIf } from "./what-if-view";
import { overview, sessions } from "./views";

/** What the Claude Code connector reports (as its descriptor in the core says). */
const CAPABILITIES: Capability[] = [
  { label: "Tokens", support: "full", note: null },
  { label: "Cache", support: "full", note: null },
  {
    label: "Reasoning",
    support: "partial",
    note: "Counted within output; not reported separately",
  },
  { label: "Tools", support: "full", note: null },
  { label: "Sessions", support: "full", note: null },
  { label: "Projects", support: "full", note: null },
];

const APP_INFO: AppInfo = {
  productName: "Veyra",
  version: "0.1.0",
  buildProfile: "debug",
  os: "fixture",
  arch: "web",
};

/** The other tools of this build, none of which the fixture device has. */
const NOT_FOUND = ["Codex", "Gemini CLI", "OpenCode", "GitHub Copilot CLI"];

export interface FixtureOptions {
  /** Start like a first run: the source is detected but not yet enabled. */
  fresh?: boolean;
  now?: number;
  /** Start as if the database could not be opened. */
  startProblem?: StartProblem | null;
  /** Start as if the computer had just been started. */
  firstOpen?: boolean;
  /** Usage to answer from, instead of the generated months before `now`. */
  sessions?: readonly FixtureSession[];
}

class FixtureState {
  private readonly all: readonly FixtureSession[];
  private enabled: boolean;
  private consentedAt: number | null;
  private readonly listeners = new Map<string, Set<(payload: never) => void>>();
  /** Events deleted from Veyra in this session. */
  private readonly deleted = new WeakSet<object>();

  constructor(private readonly options: Required<FixtureOptions>) {
    this.all = options.sessions;
    this.enabled = !options.fresh;
    this.consentedAt = options.fresh ? null : options.now - 90 * 86_400_000;
  }

  readonly projects = new FixtureProjects();
  readonly billing = new FixtureBilling();
  readonly storage = new FixtureStorage();

  get startProblem(): StartProblem | null {
    return this.options.startProblem;
  }

  get firstOpen(): boolean {
    return this.options.firstOpen;
  }

  get now(): number {
    return this.options.now;
  }

  /** Every event with its session, in the project it is merged into and by its new name. */
  flat(): Flat[] {
    if (!this.enabled) return [];
    return this.all.flatMap((original) => {
      const session = { ...original, project: this.projects.shown(original.project.id) };
      return session.events
        .filter((event) => !this.deleted.has(event))
        .map((event) => ({ session, event }));
    });
  }

  /** Forgets events, as deleting them from the database would. */
  delete(events: readonly Flat[]): void {
    for (const { event } of events) this.deleted.add(event);
  }

  source(): SourceSummary {
    const events = this.flat().length;
    return {
      id: 1,
      connectorId: "claude-code",
      displayName: "Claude Code",
      root: "C:\\Users\\dev\\.claude\\projects",
      enabled: this.enabled,
      documentedFormat: false,
      consentedAt: this.consentedAt,
      lastScanAt: this.enabled ? this.options.now - 12_000 : null,
      lastSuccessAt: this.enabled ? this.options.now - 12_000 : null,
      lastError: null,
      filesActive: this.enabled ? 214 : 0,
      filesMissing: 0,
      lastIngestedAt: this.enabled ? this.options.now - 12_000 : null,
      events,
      recentIssues: this.enabled ? [{ kind: "malformed-json", occurrences: 2 }] : [],
      recentProblems: this.enabled ? 2 : 0,
      capabilities: CAPABILITIES,
    };
  }

  setEnabled(enabled: boolean): SourceSummary {
    this.enabled = enabled;
    if (enabled) this.consentedAt ??= this.now;
    setTimeout(() => {
      this.emit("data-changed", { inserted: enabled ? 1 : 0, updated: 0 });
    }, 300);
    return this.source();
  }

  on<E extends EventName>(event: E, handler: (payload: EventMap[E]) => void): () => void {
    const set = this.listeners.get(event) ?? new Set();
    set.add(handler);
    this.listeners.set(event, set);
    return () => set.delete(handler);
  }

  emit<E extends EventName>(event: E, payload: EventMap[E]): void {
    for (const handler of this.listeners.get(event) ?? [])
      (handler as (p: EventMap[E]) => void)(payload);
  }
}

type Handlers = { [C in CommandName]: (request: CommandRequest<C>) => CommandResponse<C> };

type BillingCommand =
  "get_billing" | "save_billing_entry" | "delete_billing_entry" | "save_budget" | "delete_budget";

function billingHandlers(billing: FixtureBilling): Pick<Handlers, BillingCommand> {
  return {
    get_billing: () => billing.settings(),
    save_billing_entry: (r) => billing.saveEntry(r.id, r.entry),
    delete_billing_entry: (r) => {
      billing.deleteEntry(r.id);
      return {};
    },
    save_budget: (r) => billing.saveBudget(r.id, r.budget),
    delete_budget: (r) => {
      billing.deleteBudget(r.id);
      return {};
    },
  };
}

function exportHandlers(state: FixtureState): Pick<Handlers, "preview_export" | "save_export"> {
  return {
    preview_export: (r) => exportPreview(state.flat(), r),
    // There is no file system in the browser: report what would have been saved.
    save_export: (r) => ({ saved: true, rowCount: exportPreview(state.flat(), r).rowCount }),
  };
}

function startHandlers(
  state: FixtureState,
): Pick<Handlers, "get_start_status" | "start_fresh" | "get_diagnostics"> {
  if (state.startProblem !== null) state.storage.create(state.flat(), state.now - 86_400_000);
  return {
    get_start_status: () => startStatus(state.startProblem, state.firstOpen, state.storage.list()),
    start_fresh: () => ({}),
    get_diagnostics: () => ({ text: "Veyra 0.1.0 (Debug)\n\nLog:\n(empty)\n" }),
  };
}

type StorageCommand =
  | "get_storage"
  | "create_backup"
  | "preview_restore"
  | "restore_backup"
  | "preview_delete"
  | "delete_data";

function storageHandlers(state: FixtureState): Pick<Handlers, StorageCommand> {
  return {
    get_storage: (r) => state.storage.overview(state.flat(), r.timeZone),
    create_backup: () => state.storage.create(state.flat(), Date.now()),
    preview_restore: (r) => {
      const preview = state.storage.preview(state.flat(), r.name);
      return state.startProblem === null ? preview : { ...preview, currentEvents: null };
    },
    // A browser cannot restart Veyra; the restore is only checked.
    restore_backup: (r) => {
      state.storage.preview(state.flat(), r.name);
      return {};
    },
    preview_delete: (r) => deletePreview(deletionMatches(state.flat(), r)),
    delete_data: (r) => {
      const matched = deletionMatches(state.flat(), r.scope);
      if (matched.length !== r.expectedEvents) {
        throw new ApiCallError("delete_data", {
          kind: "validation",
          message: `the stored usage changed: ${String(matched.length)} events match now`,
        });
      }
      const backup = state.storage.create(state.flat(), Date.now(), true);
      state.storage.note(`${String(matched.length)} stored events deleted after a backup`);
      state.delete(matched);
      return { events: matched.length, backup };
    },
  };
}

function projectChanges(
  state: FixtureState,
): Pick<Handlers, "rename_project" | "merge_project" | "unmerge_project"> {
  return {
    rename_project: (r) => state.projects.rename(r.id, r.name),
    merge_project: (r) => {
      state.projects.merge(r.from, r.into);
      return {};
    },
    unmerge_project: (r) => {
      state.projects.unmerge(r.id);
      return {};
    },
  };
}

/** The longest period the core reads, in days. */
const MAX_DAYS = 731;

/** Refuses a period the core refuses. */
function checkPeriod(command: CommandName, { start, end }: Scope): void {
  const days = daysInclusive(start, end);
  if (days < 1 || days > MAX_DAYS)
    throw new ApiCallError(command, {
      kind: "validation",
      message: `the range must cover 1 to ${String(MAX_DAYS)} days, not ${String(days)}`,
    });
}

/** Creates the fixture client. */
export function createFixtureApiClient(options: FixtureOptions = {}): ApiClient {
  const now = options.now ?? Date.now();
  const state = new FixtureState({
    fresh: options.fresh ?? false,
    now,
    startProblem: options.startProblem ?? null,
    firstOpen: options.firstOpen ?? false,
    sessions: options.sessions ?? generateSessions(now),
  });
  const handlers: Handlers = {
    get_app_info: () => APP_INFO,
    list_sources: () => ({ sources: [state.source()], notFound: NOT_FOUND }),
    set_source_enabled: (r) => state.setEnabled(r.enabled),
    ...listenerHandlers(),
    ...startHandlers(state),
    request_rescan: () => {
      setTimeout(() => {
        state.emit("data-changed", { inserted: 0, updated: 0 });
      }, 300);
      return {};
    },
    get_overview: (r) => overview(state.flat(), r.scope, r.rankBy),
    get_usage: (r) => usage(state.flat(), r.scope),
    get_cost: (r) => costView(state.flat(), r.scope, state),
    get_cost_assumptions: (r) => costAssumptions(state.flat(), r.scope, state.now),
    get_what_if: (r) => whatIf(state.flat(), r.scope, r.model),
    get_cache: (r) => cache(state.flat(), r.scope),
    get_models: (r) => models(state.flat(), r.scope),
    get_activity: (r) => activity(state.flat(), r.scope),
    get_tools: (r) => tools(state.flat(), r.scope),
    list_projects: (r) => state.projects.list(state.flat(), r.scope),
    get_project: (r) => state.projects.detail(state.flat(), r.scope, r.id, r.rankBy),
    ...projectChanges(state),
    ...billingHandlers(state.billing),
    ...exportHandlers(state),
    ...storageHandlers(state),
    list_sessions: (r) => sessions(state.flat(), r),
    get_session: (r) => sessionDetail(state.flat(), r.id),
  };
  return {
    call(command, request) {
      // Resolve asynchronously, like IPC, so loading states are exercised.
      return new Promise((resolve, reject) => {
        setTimeout(() => {
          try {
            if ("scope" in request && "comparison" in request.scope)
              checkPeriod(command, request.scope);
            resolve(
              (handlers[command] as (r: typeof request) => CommandResponse<typeof command>)(
                request,
              ),
            );
          } catch (error) {
            reject(error instanceof Error ? error : new Error(String(error)));
          }
        }, 60);
      });
    },
    subscribe: (event, handler) => state.on(event, handler),
  };
}
