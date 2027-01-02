//! The application facade: one method per use case, named after its command.

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use veyra_analytics::port::{
    ActivityReader, BaseSumsReader, PricingReader, SizeReader, ToolReader,
};
use veyra_analytics::sessions::SessionReader;
use veyra_domain::audit::{AuditAction, AuditActor, AuditEntry, AuditLog};
use veyra_domain::billing::BillingRepository;
use veyra_domain::capture::{CaptureProxy, CaptureRoute};
use veyra_domain::import::ArchiveImport;
use veyra_domain::pricing::PriceCatalog;
use veyra_domain::project::ProjectRepository;
use veyra_domain::settings::SettingsRepository;
use veyra_domain::source::{ConnectorDescriptor, IngestControl, SourceRepository};
use veyra_domain::storage::{BackupError, BackupReason, DeletionChanged, StorageRepository};
use veyra_domain::telemetry::TelemetryReceiver;
use veyra_domain::time::UtcMillis;

use crate::dto::{
    Activity, ActivityRequest, AppInfo, AppInfoRequest, BackupInfo, BillingChanged,
    BillingEntryInfo, BillingRequest, BillingSettings, BudgetInfo, BuildProfile, Cache,
    CacheRequest, CaptureProxyInfo, CaptureProxyRequest, Cost, CostAssumptions,
    CostAssumptionsRequest, CostRequest, CreateBackupRequest, DataDeleted,
    DeleteBillingEntryRequest, DeleteBudgetRequest, DeleteDataRequest, DeletePreview,
    ExportImported, ExportPreview, ExportRequest, ExportSaved, ImportExportRequest,
    ListSourcesRequest, MergeProjectRequest, Models, ModelsRequest, Overview, OverviewRequest,
    PreviewDeleteRequest, ProjectDetail, ProjectInfo, ProjectList, ProjectRequest, ProjectsChanged,
    ProjectsRequest, RenameProjectRequest, RescanAccepted, RescanRequest, RestorePreview,
    RestoreRequest, RestoreScheduled, SaveBillingEntryRequest, SaveBudgetRequest, SessionDetail,
    SessionList, SessionRequest, SessionsRequest, SetCaptureProxyRequest, SetSourceEnabledRequest,
    SetTelemetryReceiverRequest, SourceList, SourceSummary, StorageOverview, StorageRequest,
    TelemetryReceiverInfo, TelemetryReceiverRequest, Tools, ToolsRequest, UnmergeProjectRequest,
    Usage, UsageRequest, WhatIf, WhatIfRequest,
};
use crate::error::ApiError;
use crate::export::{self, FileSaver};
use crate::names::DisplayNames;
use crate::shell::{AppControl, FilePicker, Question, confirmed, grouped};
use crate::start::{StartFailure, Started};
use crate::views::audit::note;
use crate::{scope, views};

/// Static facts about the build, supplied by the composition root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppMetadata {
    pub product_name: String,
    pub version: String,
    pub build_profile: BuildProfile,
}

/// Every analytics read port, as one object (implemented by the store).
pub trait AnalyticsReader:
    BaseSumsReader
    + ActivityReader
    + SessionReader
    + SizeReader
    + PricingReader
    + ToolReader
    + Send
    + Sync
{
}

impl<T> AnalyticsReader for T where
    T: BaseSumsReader
        + ActivityReader
        + SessionReader
        + SizeReader
        + PricingReader
        + ToolReader
        + Send
        + Sync
{
}

/// The database and ingestion ports, attached once they have started.
pub struct DataServices {
    pub sources: Arc<dyn SourceRepository>,
    pub projects: Arc<dyn ProjectRepository>,
    pub billing: Arc<dyn BillingRepository>,
    pub settings: Arc<dyn SettingsRepository>,
    pub audit: Arc<dyn AuditLog>,
    pub storage: Arc<dyn StorageRepository>,
    pub analytics: Arc<dyn AnalyticsReader>,
    /// The price catalogue events are priced with.
    pub catalog: Arc<PriceCatalog>,
    /// Descriptors of every connector in this build.
    pub connectors: Vec<ConnectorDescriptor>,
    /// Display names of providers, models and applications.
    pub names: DisplayNames,
    pub ingest: Box<dyn IngestControl>,
    /// The local OpenTelemetry receiver (ADR-038).
    pub telemetry: Box<dyn TelemetryReceiver>,
    /// The local capture proxy (ADR-039).
    pub proxy: Box<dyn CaptureProxy>,
    /// The providers the proxy forwards to, for their base URLs.
    pub capture_routes: Vec<Box<dyn CaptureRoute>>,
    /// Reads the chat-app data exports the user chooses (ADR-040).
    pub importer: Box<dyn ArchiveImport>,
    /// Saves reports where the user chooses.
    pub files: Box<dyn FileSaver>,
    /// Opens files the user chooses.
    pub picker: Box<dyn FilePicker>,
    /// Restarts Veyra, to apply a restored backup.
    pub control: Box<dyn AppControl>,
}

impl std::fmt::Debug for DataServices {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DataServices")
            .field("connectors", &self.connectors.len())
            .finish_non_exhaustive()
    }
}

/// Entry point for every use case exposed to the presentation layer.
///
/// Method names must match the command catalogue in `commands.rs`.
#[derive(Debug)]
pub struct Api {
    metadata: AppMetadata,
    /// Set once at startup: the services, or why they could not start.
    started: OnceLock<Started>,
    /// The file problems are logged to.
    pub(crate) log_file: OnceLock<PathBuf>,
    /// Whether this is the first start since the computer was started.
    pub(crate) first_open: OnceLock<bool>,
}

impl Api {
    #[must_use]
    pub fn new(metadata: AppMetadata) -> Self {
        Self {
            metadata,
            started: OnceLock::new(),
            log_file: OnceLock::new(),
            first_open: OnceLock::new(),
        }
    }

    /// Attaches the data services, or records why they failed to start. Only the first
    /// call has an effect; returns whether it was this one.
    pub fn attach(&self, services: Result<DataServices, StartFailure>) -> bool {
        let attached = self.started.set(Started::new(services)).is_ok();
        if attached && let Ok(data) = self.data() {
            views::telemetry::restore(data);
            views::capture::restore(data);
        }
        attached
    }

    pub(crate) fn started(&self) -> Option<&Started> {
        self.started.get()
    }

    pub(crate) fn data(&self) -> Result<&DataServices, ApiError> {
        match self.started() {
            Some(Started::Ready(services)) => Ok(services),
            Some(Started::Failed { error, .. }) => Err(error.clone()),
            None => Err(ApiError::starting()),
        }
    }

    /// Returns product name, version, build profile and platform.
    ///
    /// # Errors
    /// Never fails today; the `Result` keeps the signature uniform across commands.
    pub fn get_app_info(&self, _request: AppInfoRequest) -> Result<AppInfo, ApiError> {
        Ok(AppInfo {
            product_name: self.metadata.product_name.clone(),
            version: self.metadata.version.clone(),
            build_profile: self.metadata.build_profile,
            os: std::env::consts::OS.to_owned(),
            arch: std::env::consts::ARCH.to_owned(),
        })
    }

    /// Lists every usage source found on this device, enabled or not, with its health.
    ///
    /// # Errors
    /// [`ApiError::Busy`] while starting; [`ApiError::Internal`] on database failure.
    pub fn list_sources(&self, _request: ListSourcesRequest) -> Result<SourceList, ApiError> {
        views::sources::list(self.data()?, UtcMillis::now())
    }

    /// Enables (recording consent) or disables a source, then lets ingestion react: an
    /// enabled source is read at once; a disabled one is no longer read or watched.
    ///
    /// # Errors
    /// [`ApiError::NotFound`] for an unknown source; [`ApiError::Busy`] while starting;
    /// [`ApiError::Internal`] on database failure.
    pub fn set_source_enabled(
        &self,
        request: SetSourceEnabledRequest,
    ) -> Result<SourceSummary, ApiError> {
        let data = self.data()?;
        let record = data
            .sources
            .set_source_enabled(request.source_id, request.enabled, UtcMillis::now())
            .map_err(|e| ApiError::internal(&e))?
            .ok_or_else(|| ApiError::NotFound {
                message: format!("source {} does not exist", request.source_id),
            })?;
        data.ingest.sources_changed();
        let switched = if record.enabled { "on" } else { "off" };
        note(
            data,
            AuditAction::Source,
            &format!("{} source turned {switched}", record.connector_id),
        );
        Ok(views::sources::list(data, UtcMillis::now())?
            .sources
            .into_iter()
            .find(|s| s.id == record.id)
            .unwrap_or_else(|| views::sources::summary(data, &record, None)))
    }

    /// The local OpenTelemetry receiver: whether it is on, and what it has received.
    ///
    /// # Errors
    /// [`ApiError::Busy`] while starting; [`ApiError::Internal`] on database failure.
    pub fn get_telemetry_receiver(
        &self,
        _request: TelemetryReceiverRequest,
    ) -> Result<TelemetryReceiverInfo, ApiError> {
        views::telemetry::info(self.data()?)
    }

    /// Turns the local OpenTelemetry receiver on or off and keeps the choice. A port
    /// that cannot be opened is reported in the result, not as an error.
    ///
    /// # Errors
    /// [`ApiError::Busy`] while starting; [`ApiError::Internal`] on database failure.
    pub fn set_telemetry_receiver(
        &self,
        request: SetTelemetryReceiverRequest,
    ) -> Result<TelemetryReceiverInfo, ApiError> {
        let data = self.data()?;
        let info = views::telemetry::set(data, request.enabled)?;
        let switched = if request.enabled { "on" } else { "off" };
        note(
            data,
            AuditAction::Capture,
            &format!("OpenTelemetry receiver turned {switched}"),
        );
        Ok(info)
    }

    /// The local capture proxy: whether it is on, what it has relayed and the base URL
    /// to give each provider's clients.
    ///
    /// # Errors
    /// [`ApiError::Busy`] while starting; [`ApiError::Internal`] on database failure.
    pub fn get_capture_proxy(
        &self,
        _request: CaptureProxyRequest,
    ) -> Result<CaptureProxyInfo, ApiError> {
        views::capture::info(self.data()?)
    }

    /// Turns the local capture proxy on or off and keeps the choice. A port that cannot
    /// be opened is reported in the result, not as an error.
    ///
    /// # Errors
    /// [`ApiError::Busy`] while starting; [`ApiError::Internal`] on database failure.
    pub fn set_capture_proxy(
        &self,
        request: SetCaptureProxyRequest,
    ) -> Result<CaptureProxyInfo, ApiError> {
        let data = self.data()?;
        let info = views::capture::set(data, request.enabled)?;
        let switched = if request.enabled { "on" } else { "off" };
        note(
            data,
            AuditAction::Capture,
            &format!("API capture proxy turned {switched}"),
        );
        Ok(info)
    }

    /// Asks the user for a chat app's data export and imports its usage as Estimated
    /// records. Importing the same export again adds nothing.
    ///
    /// # Errors
    /// [`ApiError::Busy`] while starting; [`ApiError::Validation`] when the file is not an
    /// export Veyra reads or is damaged; [`ApiError::SourceUnavailable`] when it cannot be
    /// opened; [`ApiError::Internal`] on database failure.
    pub fn import_export(&self, _request: ImportExportRequest) -> Result<ExportImported, ApiError> {
        views::import::import(self.data()?)
    }

    /// Queues a scan of every enabled source; changes arrive as `data-changed` events.
    ///
    /// # Errors
    /// [`ApiError::Busy`] while starting.
    pub fn request_rescan(&self, _request: RescanRequest) -> Result<RescanAccepted, ApiError> {
        self.data()?.ingest.request_scan();
        Ok(RescanAccepted {})
    }

    /// The Overview page for a scope: headline numbers with comparisons, accuracy, the
    /// daily trend by application, model and project rankings, calendar and hours.
    ///
    /// # Errors
    /// [`ApiError::Validation`] for an invalid scope; [`ApiError::Busy`] while starting;
    /// [`ApiError::Internal`] on database failure.
    pub fn get_overview(&self, request: OverviewRequest) -> Result<Overview, ApiError> {
        let OverviewRequest {
            scope: requested,
            rank_by,
        } = request;
        let resolved = scope::resolve(&requested)?;
        views::overview::overview(self.data()?, &resolved, rank_by, UtcMillis::now())
    }

    /// The Usage page for a scope: token kinds over time, breakdowns with concentration,
    /// and request and session sizes.
    ///
    /// # Errors
    /// [`ApiError::Validation`] for an invalid scope; [`ApiError::Busy`] while starting;
    /// [`ApiError::Internal`] on database failure.
    pub fn get_usage(&self, request: UsageRequest) -> Result<Usage, ApiError> {
        let UsageRequest { scope: requested } = request;
        let resolved = scope::resolve(&requested)?;
        views::usage::usage(self.data()?, &resolved)
    }

    /// The Cost page for a scope: API-equivalent cost with its trend, month outlook,
    /// budgets, breakdowns, composition, effective rates and period change, beside the
    /// subscription spend and charges the user recorded (never added together).
    ///
    /// # Errors
    /// [`ApiError::Validation`] for an invalid scope; [`ApiError::Busy`] while starting;
    /// [`ApiError::Internal`] on database failure.
    pub fn get_cost(&self, request: CostRequest) -> Result<Cost, ApiError> {
        let CostRequest { scope: requested } = request;
        let resolved = scope::resolve(&requested)?;
        views::cost::cost(self.data()?, &resolved, UtcMillis::now())
    }

    /// How the scope's API-equivalent cost was estimated: the price rules applied, the
    /// assumptions made and the models with no price.
    ///
    /// # Errors
    /// [`ApiError::Validation`] for an invalid scope; [`ApiError::Busy`] while starting;
    /// [`ApiError::Internal`] on database failure.
    pub fn get_cost_assumptions(
        &self,
        request: CostAssumptionsRequest,
    ) -> Result<CostAssumptions, ApiError> {
        let CostAssumptionsRequest { scope: requested } = request;
        let resolved = scope::resolve(&requested)?;
        views::pricing::cost_assumptions(self.data()?, &resolved, UtcMillis::now())
    }

    /// The models with a current published price and, when one is asked for, the
    /// scope's tokens priced on it beside their API-equivalent cost.
    ///
    /// # Errors
    /// [`ApiError::Validation`] for an invalid scope or a model with no current price;
    /// [`ApiError::Busy`] while starting; [`ApiError::Internal`] on database failure.
    pub fn get_what_if(&self, request: WhatIfRequest) -> Result<WhatIf, ApiError> {
        let WhatIfRequest {
            scope: requested,
            model,
        } = request;
        let resolved = scope::resolve(&requested)?;
        views::what_if::what_if_view(self.data()?, &resolved, model.as_deref(), UtcMillis::now())
    }

    /// Every billing entry and budget, for editing.
    ///
    /// # Errors
    /// [`ApiError::Busy`] while starting; [`ApiError::Internal`] on database failure.
    pub fn get_billing(&self, request: BillingRequest) -> Result<BillingSettings, ApiError> {
        let BillingRequest {} = request;
        views::billing::settings(self.data()?)
    }

    /// Records a subscription or charge, or replaces one.
    ///
    /// # Errors
    /// [`ApiError::Validation`] for an invalid entry; [`ApiError::NotFound`] for an unknown
    /// id; [`ApiError::Busy`] while starting; [`ApiError::Internal`] on database failure.
    pub fn save_billing_entry(
        &self,
        request: SaveBillingEntryRequest,
    ) -> Result<BillingEntryInfo, ApiError> {
        let SaveBillingEntryRequest { id, entry } = request;
        let data = self.data()?;
        let saved = views::billing::save_entry(data, id, entry)?;
        note(data, AuditAction::Billing, "billing entry saved");
        Ok(saved)
    }

    /// Deletes a billing entry.
    ///
    /// # Errors
    /// [`ApiError::NotFound`] for an unknown id; [`ApiError::Busy`] while starting;
    /// [`ApiError::Internal`] on database failure.
    pub fn delete_billing_entry(
        &self,
        request: DeleteBillingEntryRequest,
    ) -> Result<BillingChanged, ApiError> {
        let DeleteBillingEntryRequest { id } = request;
        let data = self.data()?;
        data.billing
            .delete_billing_entry(id)
            .map_err(|e| views::billing::billing_error(&e))?;
        note(data, AuditAction::Billing, "billing entry deleted");
        Ok(BillingChanged {})
    }

    /// Creates a monthly budget, or replaces one.
    ///
    /// # Errors
    /// [`ApiError::Validation`] for an invalid budget; [`ApiError::NotFound`] for an
    /// unknown id or project; [`ApiError::Busy`] while starting; [`ApiError::Internal`] on
    /// database failure.
    pub fn save_budget(&self, request: SaveBudgetRequest) -> Result<BudgetInfo, ApiError> {
        let SaveBudgetRequest { id, budget } = request;
        let data = self.data()?;
        let saved = views::billing::save_budget(data, id, budget)?;
        note(data, AuditAction::Billing, "budget saved");
        Ok(saved)
    }

    /// Deletes a budget.
    ///
    /// # Errors
    /// [`ApiError::NotFound`] for an unknown id; [`ApiError::Busy`] while starting;
    /// [`ApiError::Internal`] on database failure.
    pub fn delete_budget(&self, request: DeleteBudgetRequest) -> Result<BillingChanged, ApiError> {
        let DeleteBudgetRequest { id } = request;
        let data = self.data()?;
        data.billing
            .delete_budget(id)
            .map_err(|e| views::billing::billing_error(&e))?;
        note(data, AuditAction::Billing, "budget deleted");
        Ok(BillingChanged {})
    }

    /// The Cache page for a scope: net benefit, savings and overhead with their price
    /// coverage, reads and writes over time, hit ratios, writes per TTL and the sessions
    /// whose cache writes cost more than they saved.
    ///
    /// # Errors
    /// [`ApiError::Validation`] for an invalid scope; [`ApiError::Busy`] while starting;
    /// [`ApiError::Internal`] on database failure.
    pub fn get_cache(&self, request: CacheRequest) -> Result<Cache, ApiError> {
        let CacheRequest { scope: requested } = request;
        let resolved = scope::resolve(&requested)?;
        views::cache::cache(self.data()?, &resolved)
    }

    /// The Models & Providers page for a scope: provider shares over time, the model
    /// leaderboard, provider and model use per application, and when each model was used.
    ///
    /// # Errors
    /// [`ApiError::Validation`] for an invalid scope; [`ApiError::Busy`] while starting;
    /// [`ApiError::Internal`] on database failure.
    pub fn get_models(&self, request: ModelsRequest) -> Result<Models, ApiError> {
        let ModelsRequest { scope: requested } = request;
        let resolved = scope::resolve(&requested)?;
        views::models::models(self.data()?, &resolved)
    }

    /// The Activity page for a scope: active and wall time per day, the calendar, hours of
    /// the week, session lengths and the longest sessions.
    ///
    /// # Errors
    /// [`ApiError::Validation`] for an invalid scope; [`ApiError::Busy`] while starting;
    /// [`ApiError::Internal`] on database failure.
    pub fn get_activity(&self, request: ActivityRequest) -> Result<Activity, ApiError> {
        let ActivityRequest { scope: requested } = request;
        let resolved = scope::resolve(&requested)?;
        views::activity::activity(self.data()?, &resolved)
    }

    /// The Tools & Agents page for a scope: tool calls by kind and day, the most called
    /// and most failing tools, and MCP servers.
    ///
    /// # Errors
    /// [`ApiError::Validation`] for an invalid scope; [`ApiError::Busy`] while starting;
    /// [`ApiError::Internal`] on database failure.
    pub fn get_tools(&self, request: ToolsRequest) -> Result<Tools, ApiError> {
        let ToolsRequest { scope: requested } = request;
        let resolved = scope::resolve(&requested)?;
        views::tools::tools(self.data()?, &resolved)
    }

    /// Every project that is not merged into another, with its usage in the scope.
    ///
    /// # Errors
    /// [`ApiError::Validation`] for an invalid scope; [`ApiError::Busy`] while starting;
    /// [`ApiError::Internal`] on database failure.
    pub fn list_projects(&self, request: ProjectsRequest) -> Result<ProjectList, ApiError> {
        let ProjectsRequest { scope: requested } = request;
        let resolved = scope::resolve(&requested)?;
        views::projects::list(self.data()?, &resolved)
    }

    /// One project over the scope: headline numbers, daily trend, model and provider mix
    /// and its most expensive sessions.
    ///
    /// # Errors
    /// [`ApiError::NotFound`] for an unknown project; [`ApiError::Validation`] for an
    /// invalid scope; [`ApiError::Busy`] while starting; [`ApiError::Internal`] on
    /// database failure.
    pub fn get_project(&self, request: ProjectRequest) -> Result<ProjectDetail, ApiError> {
        let ProjectRequest {
            scope: requested,
            id,
            rank_by,
        } = request;
        let resolved = scope::resolve(&requested)?;
        views::projects::detail(self.data()?, &resolved, id, rank_by, UtcMillis::now())
    }

    /// Sets or clears a project's name.
    ///
    /// # Errors
    /// [`ApiError::NotFound`] for an unknown project; [`ApiError::Validation`] for a name
    /// that is too long; [`ApiError::Busy`] while starting; [`ApiError::Internal`] on
    /// database failure.
    pub fn rename_project(&self, request: RenameProjectRequest) -> Result<ProjectInfo, ApiError> {
        let RenameProjectRequest { id, name } = request;
        let data = self.data()?;
        let saved = views::projects::rename(data, id, name.as_deref())?;
        note(data, AuditAction::Project, "project name changed");
        Ok(saved)
    }

    /// Merges a project into another: its usage, past and future, counts toward the
    /// other one, until the merge is undone.
    ///
    /// # Errors
    /// [`ApiError::NotFound`] for an unknown project; [`ApiError::Validation`] for a merge
    /// into itself; [`ApiError::Busy`] while starting; [`ApiError::Internal`] on database
    /// failure.
    pub fn merge_project(&self, request: MergeProjectRequest) -> Result<ProjectsChanged, ApiError> {
        let MergeProjectRequest { from, into } = request;
        let data = self.data()?;
        data.projects
            .merge_project(from, into)
            .map_err(|e| views::projects::project_error(&e))?;
        note(data, AuditAction::Project, "project merged into another");
        Ok(ProjectsChanged {})
    }

    /// Undoes a merge: the project's usage counts as its own again.
    ///
    /// # Errors
    /// [`ApiError::NotFound`] for an unknown project; [`ApiError::Validation`] for a project
    /// that is not merged; [`ApiError::Busy`] while starting; [`ApiError::Internal`] on
    /// database failure.
    pub fn unmerge_project(
        &self,
        request: UnmergeProjectRequest,
    ) -> Result<ProjectsChanged, ApiError> {
        let UnmergeProjectRequest { id } = request;
        let data = self.data()?;
        data.projects
            .unmerge_project(id)
            .map_err(|e| views::projects::project_error(&e))?;
        note(data, AuditAction::Project, "merged project separated again");
        Ok(ProjectsChanged {})
    }

    /// One page of sessions with activity in the scope, in the requested order.
    ///
    /// # Errors
    /// [`ApiError::Validation`] for an invalid scope or page; [`ApiError::Busy`] while
    /// starting; [`ApiError::Internal`] on database failure.
    pub fn list_sessions(&self, request: SessionsRequest) -> Result<SessionList, ApiError> {
        let SessionsRequest {
            scope: requested,
            sort,
            page,
            page_size,
        } = request;
        let resolved = scope::resolve(&requested)?;
        views::sessions::list(self.data()?, &resolved, sort, page, page_size)
    }

    /// A whole session: totals, the request timeline with tool names, and its subagents.
    ///
    /// # Errors
    /// [`ApiError::NotFound`] for an unknown session; [`ApiError::Busy`] while starting;
    /// [`ApiError::Internal`] on database failure.
    pub fn get_session(&self, request: SessionRequest) -> Result<SessionDetail, ApiError> {
        views::sessions::detail(self.data()?, request.id)
    }

    /// The first rows of a report exactly as they will be written, its size and the file
    /// name the save dialog will suggest (ADR-032).
    ///
    /// # Errors
    /// [`ApiError::Validation`] for an invalid scope; [`ApiError::Busy`] while starting;
    /// [`ApiError::Internal`] on database failure.
    pub fn preview_export(&self, request: ExportRequest) -> Result<ExportPreview, ApiError> {
        /// Rows a preview shows.
        const PREVIEW_ROWS: usize = 20;
        let format = request.format;
        let report = views::export::report(self.data()?, request)?;
        Ok(ExportPreview {
            columns: report
                .table
                .columns
                .iter()
                .map(|column| column.label.to_owned())
                .collect(),
            rows: report
                .table
                .rows
                .iter()
                .take(PREVIEW_ROWS)
                .map(|row| row.iter().map(export::Cell::text).collect())
                .collect(),
            row_count: row_count(&report.table),
            file_name: export::file_name(&report.info, format),
        })
    }

    /// Writes a report to a file the user picks in the operating system's save dialog,
    /// and records the export in the audit log without the file's name or location.
    ///
    /// # Errors
    /// [`ApiError::Validation`] for an invalid scope; [`ApiError::Busy`] while starting;
    /// [`ApiError::Internal`] when the report or the file cannot be written.
    pub fn save_export(&self, request: ExportRequest) -> Result<ExportSaved, ApiError> {
        let data = self.data()?;
        let format = request.format;
        let report = views::export::report(data, request)?;
        let bytes = export::encode(&report.table, &report.info, format)
            .map_err(|e| ApiError::internal(&e))?;
        let rows = row_count(&report.table);
        let saved = data
            .files
            .save(
                &export::file_name(&report.info, format),
                export::extension(format),
                &bytes,
            )
            .map_err(|e| ApiError::internal(&e))?;
        if saved {
            note(
                data,
                AuditAction::Export,
                &export::audit_detail(&report.info, format, rows),
            );
        }
        Ok(ExportSaved {
            saved,
            row_count: rows,
        })
    }
}

impl Api {
    /// The database's size, per-table sizes, events per month and backups.
    ///
    /// # Errors
    /// [`ApiError::Validation`] for an unknown time zone; [`ApiError::Busy`] while
    /// starting; [`ApiError::Internal`] on database or file failure.
    pub fn get_storage(&self, request: StorageRequest) -> Result<StorageOverview, ApiError> {
        let StorageRequest { time_zone } = request;
        let zone = jiff::tz::TimeZone::get(&time_zone).map_err(|_| ApiError::Validation {
            message: format!("unknown time zone `{time_zone}`"),
        })?;
        views::storage::overview(self.data()?, &zone)
    }

    /// Backs up the database now, keeping only the newest backups.
    ///
    /// # Errors
    /// [`ApiError::Busy`] while starting; [`ApiError::Internal`] when the copy fails.
    pub fn create_backup(&self, _request: CreateBackupRequest) -> Result<BackupInfo, ApiError> {
        let backup = self
            .data()?
            .storage
            .create_backup(UtcMillis::now(), BackupReason::Regular)
            .map_err(|e| ApiError::internal(&e))?;
        Ok(views::storage::backup_info(backup))
    }

    /// What restoring a backup would replace, before anything changes.
    ///
    /// # Errors
    /// [`ApiError::NotFound`] for an unknown backup; [`ApiError::Validation`] for one this
    /// version cannot restore; [`ApiError::Busy`] while starting.
    pub fn preview_restore(&self, request: RestoreRequest) -> Result<RestorePreview, ApiError> {
        let RestoreRequest { name } = request;
        let (files, _) = self.backup_files()?;
        let contents = files.backup_contents(&name).map_err(|e| backup_error(&e))?;
        let backup = files
            .backups()
            .map_err(|e| ApiError::internal(&e))?
            .into_iter()
            .find(|b| b.name == name)
            .ok_or_else(|| ApiError::NotFound {
                message: format!("no backup is named `{name}`"),
            })?;
        // Unknown when the database could not be opened, which is when it matters less.
        let current = match self.data() {
            Ok(data) => Some(
                data.storage
                    .footprint()
                    .map_err(|e| ApiError::internal(&e))?,
            ),
            Err(_) => None,
        };
        Ok(RestorePreview {
            backup: views::storage::backup_info(backup),
            events: contents.events,
            first_event_at: contents.first_event_at.map(|at| at.0),
            last_event_at: contents.last_event_at.map(|at| at.0),
            current_events: current.map(|held| held.events),
        })
    }

    /// Asks the user, sets a backup to replace the database, records it in the audit log, and
    /// restarts Veyra so the backup is in place before anything opens the database (ADR-033).
    ///
    /// # Errors
    /// As [`Self::preview_restore`]; [`ApiError::Validation`] when the user does not agree;
    /// [`ApiError::Internal`] when the backup cannot be
    /// staged.
    pub fn restore_backup(&self, request: RestoreRequest) -> Result<RestoreScheduled, ApiError> {
        let RestoreRequest { name } = request;
        let (files, control) = self.backup_files()?;
        let contents = files.backup_contents(&name).map_err(|e| backup_error(&e))?;
        confirmed(
            control,
            &Question {
                title: "Restore backup",
                message: format!(
                    "Replace the usage stored in Veyra with the backup {name}, which holds \
                     {} events? Veyra restarts to do so.",
                    grouped(contents.events)
                ),
                agree: "Restore and restart",
            },
        )?;
        files
            .schedule_restore(&name)
            .map_err(|e| backup_error(&e))?;
        // The entry is carried over to the restored database when Veyra starts. There is no
        // log to write to when the database could not be opened.
        if let Ok(data) = self.data() {
            let recorded = data.audit.record(&AuditEntry {
                at: UtcMillis::now(),
                actor: AuditActor::User,
                action: AuditAction::Restore,
                detail: "database replaced with a backup".to_owned(),
            });
            if let Err(error) = recorded {
                // The user is told that nothing was restored, so nothing may be later.
                files.cancel_restore().map_err(|e| ApiError::internal(&e))?;
                return Err(ApiError::internal(&error));
            }
        }
        control.restart();
        Ok(RestoreScheduled {})
    }

    /// The stored usage a deletion would remove, before anything changes.
    ///
    /// # Errors
    /// [`ApiError::Validation`] for an unknown time zone or connector, a malformed day or
    /// a last day before the first; [`ApiError::Busy`] while starting;
    /// [`ApiError::Internal`] on database failure.
    pub fn preview_delete(&self, request: PreviewDeleteRequest) -> Result<DeletePreview, ApiError> {
        let data = self.data()?;
        let scope = views::storage::deletion_scope(data, request)?;
        let held = data
            .storage
            .deletion_preview(&scope)
            .map_err(|e| ApiError::internal(&e))?;
        Ok(views::storage::delete_preview(&held))
    }

    /// Backs up the database, then deletes the stored usage the request covers and records
    /// the deletion in the audit log (ADR-037). The tools' own files are never touched.
    ///
    /// # Errors
    /// As [`Self::preview_delete`]; [`ApiError::Validation`] when the scope no longer covers
    /// the number of events the user confirmed, or when they do not agree in the dialog;
    /// [`ApiError::Internal`] when the backup or the deletion
    /// fails, in which case nothing is deleted.
    pub fn delete_data(&self, request: DeleteDataRequest) -> Result<DataDeleted, ApiError> {
        let data = self.data()?;
        let DeleteDataRequest {
            scope,
            expected_events: events,
        } = request;
        let scope = views::storage::deletion_scope(data, scope)?;
        // Checked again as it is deleted; checking first spares a backup.
        let held = data
            .storage
            .deletion_preview(&scope)
            .map_err(|e| ApiError::internal(&e))?;
        if held.events != events {
            return Err(deletion_error(
                &DeletionChanged {
                    expected: events,
                    found: held.events,
                }
                .into(),
            ));
        }
        confirmed(
            data.control.as_ref(),
            &Question {
                title: "Delete stored usage",
                message: format!(
                    "Delete {} stored events from Veyra? A backup is taken first.",
                    grouped(events)
                ),
                agree: "Back up and delete",
            },
        )?;
        let now = UtcMillis::now();
        let backup = data
            .storage
            .create_backup(now, BackupReason::BeforeDeletion)
            .map_err(|e| ApiError::internal(&e))?;
        let entry = AuditEntry {
            at: now,
            actor: AuditActor::User,
            action: AuditAction::Delete,
            detail: format!("{events} stored events deleted after a backup"),
        };
        data.storage
            .delete_events(&scope, events, &entry)
            .map_err(|e| deletion_error(&e))?;
        Ok(DataDeleted {
            events,
            backup: views::storage::backup_info(backup),
        })
    }
}

/// A scope that covers other events than the user confirmed must be confirmed again.
fn deletion_error(error: &veyra_domain::source::PortError) -> ApiError {
    match error.downcast_ref::<DeletionChanged>() {
        Some(changed) => ApiError::Validation {
            message: changed.to_string(),
        },
        None => ApiError::internal(error),
    }
}

/// A backup the user named that is unknown or unusable is their error, not Veyra's.
fn backup_error(error: &veyra_domain::source::PortError) -> ApiError {
    match error.downcast_ref::<BackupError>() {
        Some(BackupError::NotFound(_)) => ApiError::NotFound {
            message: error.to_string(),
        },
        Some(BackupError::Unusable(_)) => ApiError::Validation {
            message: error.to_string(),
        },
        None => ApiError::internal(error),
    }
}

fn row_count(table: &export::Table) -> u32 {
    u32::try_from(table.rows.len()).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use veyra_domain::capture::{CaptureProxy, ProxyStatus};
    use veyra_domain::source::IngestControl;
    use veyra_domain::telemetry::{ReceiverStatus, TelemetryReceiver};
    use veyra_domain::time::UtcMillis;
    use veyra_store::Store;

    use super::{Api, AppMetadata, DataServices, DisplayNames};
    use crate::dto::{
        AppInfoRequest, BuildProfile, CaptureProxyRequest, Comparison, ListSourcesRequest,
        OverviewRequest, RescanRequest, Scope, ScopeFilters, SessionRequest, SessionSort,
        SessionsRequest, SetCaptureProxyRequest, SetSourceEnabledRequest,
        SetTelemetryReceiverRequest, StartProblem, TelemetryReceiverRequest,
    };
    use crate::{ApiError, StartFailure};

    fn api() -> Api {
        Api::new(AppMetadata {
            product_name: "Veyra".to_owned(),
            version: "1.2.3".to_owned(),
            build_profile: BuildProfile::Release,
        })
    }

    #[derive(Default)]
    struct Calls {
        scans: AtomicUsize,
        changes: AtomicUsize,
        receiver_on: AtomicBool,
        proxy_on: AtomicBool,
    }

    struct FakeProxy(Arc<Calls>);

    impl CaptureProxy for FakeProxy {
        fn set_enabled(&self, enabled: bool) {
            self.0.proxy_on.store(enabled, Ordering::Relaxed);
        }
        fn status(&self) -> ProxyStatus {
            ProxyStatus {
                listening: self.0.proxy_on.load(Ordering::Relaxed),
                endpoint: "http://127.0.0.1:4320".to_owned(),
                ..ProxyStatus::default()
            }
        }
    }

    struct FakeReceiver(Arc<Calls>);

    impl TelemetryReceiver for FakeReceiver {
        fn set_enabled(&self, enabled: bool) {
            self.0.receiver_on.store(enabled, Ordering::Relaxed);
        }
        fn status(&self) -> ReceiverStatus {
            ReceiverStatus {
                listening: self.0.receiver_on.load(Ordering::Relaxed),
                endpoint: "http://127.0.0.1:4318".to_owned(),
                ..ReceiverStatus::default()
            }
        }
    }

    struct FakeIngest(Arc<Calls>);

    impl IngestControl for FakeIngest {
        fn request_scan(&self) {
            self.0.scans.fetch_add(1, Ordering::Relaxed);
        }
        fn sources_changed(&self) {
            self.0.changes.fetch_add(1, Ordering::Relaxed);
        }
        fn stop(&self) {}
    }

    fn failure(details: &str) -> StartFailure {
        StartFailure {
            problem: StartProblem::Other,
            details: details.to_owned(),
            recovery: None,
        }
    }

    /// Never restarts: these tests do not restore.
    struct NoRestart;

    impl crate::AppControl for NoRestart {
        fn restart(&self) {}

        fn confirm(&self, _question: &crate::Question) -> bool {
            true
        }
    }

    /// Never saves: these tests do not export.
    struct NoFiles;

    impl crate::FileSaver for NoFiles {
        fn save(&self, _: &str, _: &str, _: &[u8]) -> Result<bool, String> {
            Ok(false)
        }
    }

    impl crate::FilePicker for NoFiles {
        fn pick(
            &self,
            _: &str,
            _: &[&str],
        ) -> Result<Option<Box<dyn veyra_domain::import::ReadSeek>>, String> {
            Ok(None)
        }
    }

    /// Never imports: these tests pick no file.
    struct NoImports;

    impl veyra_domain::import::ArchiveImport for NoImports {
        fn apps(&self) -> Vec<veyra_domain::source::ConnectorDescriptor> {
            Vec::new()
        }
        fn import(
            &self,
            _: &mut dyn veyra_domain::import::ReadSeek,
        ) -> Result<veyra_domain::import::ImportSummary, veyra_domain::import::ImportError>
        {
            Err(veyra_domain::import::ImportError::NotRecognized)
        }
    }

    /// An API with a store in a fresh temporary directory (removed by the caller).
    fn attached(name: &str) -> (Api, Arc<Store>, Arc<Calls>, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("veyra-app-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let store = Arc::new(Store::open(&dir.join("veyra.db")).unwrap());
        let calls = Arc::new(Calls::default());
        let api = api();
        assert!(
            api.attach(Ok(DataServices {
                sources: Arc::clone(&store) as _,
                projects: Arc::clone(&store) as _,
                billing: Arc::clone(&store) as _,
                settings: Arc::clone(&store) as _,
                audit: Arc::clone(&store) as _,
                storage: Arc::new(veyra_store::Storage::new(
                    Arc::clone(&store),
                    dir.join("veyra.db"),
                    dir.join("backups"),
                )),
                analytics: Arc::clone(&store) as _,
                catalog: Arc::new(
                    veyra_registry::Registry::bundled()
                        .unwrap()
                        .catalog()
                        .clone()
                ),
                connectors: veyra_connectors::all()
                    .iter()
                    .map(|c| c.descriptor().clone())
                    .collect(),
                names: DisplayNames::default(),
                ingest: Box::new(FakeIngest(Arc::clone(&calls))),
                telemetry: Box::new(FakeReceiver(Arc::clone(&calls))),
                proxy: Box::new(FakeProxy(Arc::clone(&calls))),
                capture_routes: veyra_connectors::capture::all(),
                importer: Box::new(NoImports),
                files: Box::new(NoFiles),
                picker: Box::new(NoFiles),
                control: Box::new(NoRestart),
            }))
        );
        (api, store, calls, dir)
    }

    fn day_scope(tz: &str) -> Scope {
        Scope {
            time_zone: tz.to_owned(),
            start: "2026-11-08".to_owned(),
            end: "2026-11-08".to_owned(),
            comparison: Comparison::Previous,
            filters: ScopeFilters::default(),
        }
    }

    #[test]
    fn app_info_reports_metadata_and_platform() {
        let info = api().get_app_info(AppInfoRequest {});
        assert_eq!(
            info.map(|i| (i.product_name, i.version, i.build_profile, i.os, i.arch)),
            Ok((
                "Veyra".to_owned(),
                "1.2.3".to_owned(),
                BuildProfile::Release,
                std::env::consts::OS.to_owned(),
                std::env::consts::ARCH.to_owned(),
            ))
        );
    }

    #[test]
    fn data_commands_report_busy_until_attached_and_the_failure_after() {
        let api = api();
        assert!(matches!(
            api.list_sources(ListSourcesRequest {}),
            Err(ApiError::Busy { .. })
        ));
        assert!(api.attach(Err(failure("disk full"))));
        assert!(matches!(
            api.request_rescan(RescanRequest {}),
            Err(ApiError::Internal { .. })
        ));
        assert!(
            !api.attach(Err(failure("again"))),
            "only the first attach counts"
        );
    }

    #[test]
    fn enabling_a_source_records_consent_and_notifies_ingestion() {
        let (api, store, calls, dir) = attached("enable");
        let source = store
            .register_source("claude-code", "/home/dev/.claude/projects", UtcMillis(5))
            .unwrap();

        let list = api.list_sources(ListSourcesRequest {}).unwrap();
        // Every other tool of this build is reported as not found.
        assert_eq!(
            list.not_found,
            ["Codex", "Gemini CLI", "OpenCode", "GitHub Copilot CLI"]
        );
        let listed = list.sources;
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].display_name, "Claude Code");
        let labels: Vec<&str> = listed[0]
            .capabilities
            .iter()
            .map(|c| c.label.as_str())
            .collect();
        assert_eq!(
            labels,
            [
                "Tokens",
                "Cache",
                "Reasoning",
                "Tools",
                "Sessions",
                "Projects"
            ]
        );
        assert!(
            listed[0]
                .capabilities
                .iter()
                .all(|c| (c.note.is_some()) == (c.support == crate::dto::SupportLevel::Partial)),
            "a partial capability always says why"
        );
        assert!(!listed[0].enabled);
        assert!(!listed[0].documented_format);
        assert_eq!(listed[0].consented_at, None);
        assert_eq!((listed[0].files_active, listed[0].events), (0, 0));

        let enabled = api
            .set_source_enabled(SetSourceEnabledRequest {
                source_id: source.id,
                enabled: true,
            })
            .unwrap();
        assert!(enabled.enabled);
        assert!(enabled.consented_at.is_some());
        assert_eq!(calls.changes.load(Ordering::Relaxed), 1);

        assert!(matches!(
            api.set_source_enabled(SetSourceEnabledRequest {
                source_id: 999,
                enabled: true,
            }),
            Err(ApiError::NotFound { .. })
        ));

        api.request_rescan(RescanRequest {}).unwrap();
        assert_eq!(calls.scans.load(Ordering::Relaxed), 1);
        drop((api, store));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_receiver_switch_is_kept_and_applied() {
        let (api, store, calls, dir) = attached("receiver");
        let off = api
            .get_telemetry_receiver(TelemetryReceiverRequest {})
            .unwrap();
        assert!(
            !off.enabled && !off.listening,
            "off until the user turns it on"
        );

        let on = api
            .set_telemetry_receiver(SetTelemetryReceiverRequest { enabled: true })
            .unwrap();
        assert!(on.enabled && on.listening);
        assert_eq!(on.endpoint, "http://127.0.0.1:4318");

        // At the next launch the kept choice starts it again.
        calls.receiver_on.store(false, Ordering::Relaxed);
        crate::views::telemetry::restore(api.data().unwrap());
        assert!(calls.receiver_on.load(Ordering::Relaxed));

        let off = api
            .set_telemetry_receiver(SetTelemetryReceiverRequest { enabled: false })
            .unwrap();
        assert!(!off.enabled && !off.listening);
        drop((api, store));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_proxy_switch_is_kept_and_applied_and_lists_base_urls() {
        let (api, store, calls, dir) = attached("proxy");
        let off = api.get_capture_proxy(CaptureProxyRequest {}).unwrap();
        assert!(
            !off.enabled && !off.listening,
            "off until the user turns it on"
        );

        let on = api
            .set_capture_proxy(SetCaptureProxyRequest { enabled: true })
            .unwrap();
        assert!(on.enabled && on.listening);
        let openai = on
            .providers
            .iter()
            .find(|p| p.name == "OpenAI API")
            .unwrap();
        assert_eq!(openai.base_url, "http://127.0.0.1:4320/openai/v1");
        assert_eq!(openai.upstream, "https://api.openai.com/v1");

        calls.proxy_on.store(false, Ordering::Relaxed);
        crate::views::capture::restore(api.data().unwrap());
        assert!(
            calls.proxy_on.load(Ordering::Relaxed),
            "kept for the next launch"
        );

        let off = api
            .set_capture_proxy(SetCaptureProxyRequest { enabled: false })
            .unwrap();
        assert!(!off.enabled && !off.listening);
        drop((api, store));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn analytics_commands_validate_and_handle_an_empty_database() {
        let (api, store, _calls, dir) = attached("empty");
        let overview = api
            .get_overview(OverviewRequest {
                scope: day_scope("UTC"),
                rank_by: crate::dto::RankBy::Tokens,
            })
            .unwrap();
        assert_eq!(overview.kpis.sessions.value, Some(0.0));
        assert_eq!(overview.daily.len(), 1);
        assert_eq!(overview.calendar.len(), 365);
        assert_eq!(overview.hours.len(), 7 * 24);
        assert_eq!(overview.models.len(), 0);

        assert!(matches!(
            api.get_overview(OverviewRequest {
                scope: day_scope("Nowhere/Invalid"),
                rank_by: crate::dto::RankBy::Tokens,
            }),
            Err(ApiError::Validation { .. })
        ));
        assert!(matches!(
            api.list_sessions(SessionsRequest {
                scope: day_scope("UTC"),
                sort: SessionSort::LastActive,
                page: 0,
                page_size: 0,
            }),
            Err(ApiError::Validation { .. })
        ));
        assert!(matches!(
            api.get_session(SessionRequest { id: 42 }),
            Err(ApiError::NotFound { .. })
        ));
        drop((api, store));
        let _ = std::fs::remove_dir_all(dir);
    }
}
