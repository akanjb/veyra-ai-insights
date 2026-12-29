//! Projects across the pages: one label everywhere, folders that lost their usage, the
//! project of a session, budgets of several projects, days on which the clocks change, and
//! reports without folder paths.

#![expect(
    clippy::unwrap_used,
    reason = "test setup failures should abort the test"
)]

mod support;

use support::{Ingested, api, api_with_files, ingested, scope};
use veyra_app::Api;
use veyra_app::dto::{
    ActivityRequest, BudgetInput, CacheRequest, Cost, CostRequest, ExportFormat, ExportPreset,
    ExportRedaction, ExportRequest, MergeProjectRequest, OverviewRequest, ProjectInfo,
    ProjectsRequest, RankBy, RenameProjectRequest, SaveBudgetRequest, Scope, ScopeFilters,
    SessionList, SessionSort, SessionsRequest,
};
use veyra_domain::accuracy::{Accuracy, AccuracyMap};
use veyra_domain::event::{
    Attribution, DedupKey, EventContext, Granularity, ServiceTier, SourceRef, UsageEvent,
};
use veyra_domain::identity::{AppId, ConnectorId, Interface, ModelId, ProviderId};
use veyra_domain::pricing::price_event;
use veyra_domain::time::UtcMillis;
use veyra_domain::tokens::TokenCounts;
use veyra_registry::Registry;
use veyra_store::PricedEvent;

/// Noon of the fixture day, 2026-11-08, in UTC.
const NOON: i64 = 1_794_139_200_000;

/// Stores one request per `(key, session, project)`, a minute apart from noon.
fn add(data: &Ingested, requests: &[(&str, &str, &str)]) {
    add_at(data, UtcMillis(NOON), requests);
}

/// Stores one request per `(key, session, project)`, a minute apart from `start`.
fn add_at(data: &Ingested, start: UtcMillis, requests: &[(&str, &str, &str)]) {
    let registry = Registry::bundled().unwrap();
    let events: Vec<PricedEvent> = (0_i64..)
        .zip(requests)
        .map(|(minute, (key, session, project))| {
            let event = UsageEvent {
                dedup_key: DedupKey::new(*key).unwrap(),
                occurred_at: UtcMillis(start.0 + minute * 60_000),
                source: SourceRef {
                    connector: ConnectorId::new("claude-code").unwrap(),
                    parser_version: 1,
                    tool_version: None,
                },
                attribution: Attribution {
                    provider: Some(ProviderId::new("anthropic").unwrap()),
                    model: Some(ModelId::new("claude-sonnet-5-5").unwrap()),
                    raw_model: Some("claude-sonnet-5-5".to_owned()),
                    app: AppId::new("claude-code").unwrap(),
                    interface: Interface::Cli,
                    gateway: None,
                },
                context: EventContext {
                    session_key: Some(format!("claude-code:{session}")),
                    parent_session_key: None,
                    project_key: Some((*project).to_owned()),
                    device_key: None,
                    is_subagent: false,
                },
                // Only cache writes, so caching loses money and the Cache page lists it.
                tokens: TokenCounts {
                    input_uncached: Some(10),
                    cache_read: Some(0),
                    cache_write_short: Some(1_000_000),
                    output_total: Some(10),
                    ..TokenCounts::default()
                },
                requests: Some(1),
                reported_cost: None,
                accuracy: AccuracyMap::uniform(Accuracy::Exact),
                granularity: Granularity::Request,
                service_tier: ServiceTier::Standard,
                inference_geo_us: false,
                web_searches: None,
            };
            let cost = price_event(&event, registry.catalog());
            PricedEvent::new(event, cost)
        })
        .collect();
    data.store.write_events(&events, UtcMillis::now()).unwrap();
}

fn projects(api: &Api) -> Vec<ProjectInfo> {
    let request = ProjectsRequest { scope: scope() };
    let rows = api.list_projects(request).unwrap().rows;
    rows.into_iter().map(|row| row.project).collect()
}

fn labels(api: &Api) -> Vec<String> {
    let mut labels: Vec<_> = projects(api).into_iter().map(|p| p.label).collect();
    labels.sort();
    labels
}

fn id_of(api: &Api, path: &str) -> i64 {
    projects(api).iter().find(|p| p.path == path).unwrap().id
}

fn sessions(api: &Api, page: u32, page_size: u32) -> SessionList {
    api.list_sessions(SessionsRequest {
        scope: scope(),
        sort: SessionSort::Cost,
        page,
        page_size,
    })
    .unwrap()
}

#[test]
fn every_page_calls_a_project_the_same() {
    let data = ingested();
    add(
        &data,
        &[("a", "s1", "/home/work/api"), ("b", "s2", "/home/oss/api")],
    );
    let api = api(&data);
    assert_eq!(labels(&api), ["demo", "oss/api", "work/api"]);

    let overview = api
        .get_overview(OverviewRequest {
            scope: scope(),
            rank_by: RankBy::Tokens,
        })
        .unwrap();
    let mut ranked: Vec<_> = overview.projects.into_iter().map(|r| r.label).collect();
    ranked.sort();
    assert_eq!(ranked, labels(&api));

    let work = id_of(&api, "/home/work/api");
    let listed = sessions(&api, 0, 50);
    let longest = api
        .get_activity(ActivityRequest { scope: scope() })
        .unwrap()
        .longest;
    let losing = api
        .get_cache(CacheRequest { scope: scope() })
        .unwrap()
        .inefficient;
    for found in [
        listed.rows.into_iter().filter_map(|r| r.project).collect(),
        longest.into_iter().filter_map(|r| r.project).collect(),
        losing
            .into_iter()
            .filter_map(|r| r.project)
            .collect::<Vec<_>>(),
    ] {
        let project = found.iter().find(|p| p.id == work).unwrap();
        assert_eq!(project.label, "work/api");
        assert_eq!(project.path, "/home/work/api");
    }

    // Once one is renamed, the other no longer needs its parent folder.
    let renamed = api
        .rename_project(RenameProjectRequest {
            id: work,
            name: Some("Backend".to_owned()),
        })
        .unwrap();
    assert_eq!(renamed.label, "Backend");
    assert_eq!(labels(&api), ["Backend", "api", "demo"]);
}

#[test]
fn a_session_belongs_to_the_project_of_most_of_its_requests() {
    let data = ingested();
    add(
        &data,
        &[
            ("a", "s1", "/home/work/shop"),
            ("b", "s1", "/home/work/shop"),
            ("c", "s1", "/home/work/zoo"),
        ],
    );
    let api = api(&data);
    let project = sessions(&api, 0, 1).rows[0].project.clone().unwrap();
    assert_eq!(project.path, "/home/work/shop");

    // A merged project's sessions show the project they count toward.
    let into = id_of(&api, "/home/work/zoo");
    let from = id_of(&api, "/home/work/shop");
    api.merge_project(MergeProjectRequest { from, into })
        .unwrap();
    let project = sessions(&api, 0, 1).rows[0].project.clone().unwrap();
    assert_eq!((project.id, project.label.as_str()), (into, "zoo"));
}

#[test]
fn a_folder_that_lost_its_usage_is_not_listed_unless_it_was_named() {
    let data = ingested();
    add(
        &data,
        &[
            ("a", "s1", "/home/work/shop/web"),
            ("b", "s1", "/home/work/shop/api"),
        ],
    );
    let api = api(&data);
    api.rename_project(RenameProjectRequest {
        id: id_of(&api, "/home/work/shop/api"),
        name: Some("API".to_owned()),
    })
    .unwrap();
    // Read again, both requests turn out to belong to the folder above.
    add(
        &data,
        &[
            ("a", "s1", "/home/work/shop"),
            ("b", "s1", "/home/work/shop"),
        ],
    );
    assert_eq!(labels(&api), ["API", "demo", "shop"]);
}

#[test]
fn each_budget_counts_what_the_cost_page_shows_for_its_project() {
    const DAY_MS: i64 = 86_400_000;
    let data = ingested();
    let (shop, zoo) = ("/home/work/shop", "/home/work/zoo");
    add(
        &data,
        &[("a", "s1", shop), ("b", "s1", shop), ("c", "s2", zoo)],
    );
    // Near the end of the month, so that the run rate differs between projects too.
    let later = UtcMillis(NOON + 20 * DAY_MS);
    add_at(&data, later, &[("d", "s3", shop), ("e", "s4", "/home/x")]);
    let api = api(&data);
    let cost = |projects: Vec<String>| -> Cost {
        let filters = ScopeFilters {
            projects,
            ..ScopeFilters::default()
        };
        api.get_cost(CostRequest {
            scope: Scope { filters, ..scope() },
        })
        .unwrap()
    };
    for project_id in [None, Some(id_of(&api, shop)), Some(id_of(&api, zoo))] {
        api.save_budget(SaveBudgetRequest {
            id: None,
            budget: BudgetInput {
                label: "Budget".to_owned(),
                limit_nano_usd: 1_000_000_000,
                warn_percent: 80,
                project_id,
            },
        })
        .unwrap();
    }

    let budgets = cost(vec![]).budgets;
    assert_eq!(budgets.len(), 3);
    let mut spent = Vec::new();
    for budget in budgets {
        let page = cost(budget.project.iter().map(|p| p.key.clone()).collect());
        assert_eq!(
            (budget.month_to_date_nano_usd, budget.forecast_nano_usd),
            (
                page.month.month_to_date_nano_usd,
                page.month.forecast_nano_usd
            )
        );
        spent.push(budget.month_to_date_nano_usd);
    }
    spent.sort_unstable();
    // One request, three requests and everything.
    assert!(spent[0] > 0);
    assert_eq!(spent[1], 3 * spent[0]);
    assert!(spent[2] > spent[0] + spent[1]);
}

#[test]
fn a_day_on_which_the_clocks_change_holds_all_its_hours() {
    let data = ingested();
    // New York turned its clocks back on 1 November 2026, a day of 25 hours.
    for (key, at) in [
        ("before", "2026-10-28T03:30:00Z"),   // 27 October, 23:30
        ("previous", "2026-10-28T04:30:00Z"), // 28 October, 00:30
        ("first", "2026-11-01T04:30:00Z"),    // 1 November, 00:30
        ("last", "2026-11-02T04:30:00Z"),     // 1 November, 23:30
        ("next", "2026-11-02T05:30:00Z"),     // 2 November, 00:30
        ("after", "2026-11-03T05:00:00Z"),    // 3 November, 00:00
    ] {
        let at: jiff::Timestamp = at.parse().unwrap();
        let project = "/home/work/shop";
        add_at(
            &data,
            UtcMillis(at.as_millisecond()),
            &[(key, "s", project)],
        );
    }
    let overview = api(&data)
        .get_overview(OverviewRequest {
            scope: Scope {
                time_zone: "America/New_York".to_owned(),
                start: "2026-10-31".to_owned(),
                end: "2026-11-02".to_owned(),
                ..scope()
            },
            rank_by: RankBy::Tokens,
        })
        .unwrap();
    let days: Vec<(&str, u64)> = overview
        .daily
        .iter()
        .map(|day| {
            let requests = day.values.iter().map(|v| v.requests).sum();
            (day.date.as_str(), requests)
        })
        .collect();
    assert_eq!(
        days,
        [("2026-10-31", 0), ("2026-11-01", 2), ("2026-11-02", 1)]
    );
    let requests = &overview.kpis.requests;
    assert_eq!((requests.value, requests.previous), (Some(3.0), Some(1.0)));
}

#[test]
fn a_page_past_the_end_shows_the_last_page() {
    let data = ingested();
    let api = api(&data);
    let last = sessions(&api, 7, 1);
    assert_eq!((last.page, last.total, last.rows.len()), (1, 2, 1));
    assert_eq!(last.rows, sessions(&api, 1, 1).rows);
}

#[test]
fn reports_without_paths_never_show_a_parent_folder() {
    let data = ingested();
    add(
        &data,
        &[("a", "s1", "/home/work/api"), ("b", "s2", "/home/oss/api")],
    );
    let (api, files) = api_with_files(&data);
    let names = |drop_paths| {
        api.save_export(ExportRequest {
            scope: scope(),
            preset: ExportPreset::ByProject,
            format: ExportFormat::Json,
            redaction: ExportRedaction {
                hash_project_names: false,
                drop_paths,
            },
        })
        .unwrap();
        let (_, bytes) = files.lock().unwrap().pop().unwrap();
        let report: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let mut names: Vec<String> = report["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["project"].as_str().unwrap().to_owned())
            .collect();
        names.sort();
        names
    };
    assert_eq!(names(false), ["demo", "oss/api", "work/api"]);
    let (work, oss) = (id_of(&api, "/home/work/api"), id_of(&api, "/home/oss/api"));
    let mut expected = vec![
        format!("api (project {work})"),
        format!("api (project {oss})"),
        "demo".to_owned(),
    ];
    expected.sort();
    assert_eq!(names(true), expected);
}
