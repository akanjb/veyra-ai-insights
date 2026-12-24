//! Projects across the pages: one label everywhere, folders that lost their usage, the
//! project of a session, and reports without folder paths.

#![expect(
    clippy::unwrap_used,
    reason = "test setup failures should abort the test"
)]

mod support;

use support::{Ingested, api, api_with_files, ingested, scope};
use veyra_app::Api;
use veyra_app::dto::{
    ActivityRequest, CacheRequest, ExportFormat, ExportPreset, ExportRedaction, ExportRequest,
    MergeProjectRequest, OverviewRequest, ProjectInfo, ProjectsRequest, RankBy,
    RenameProjectRequest, SessionList, SessionSort, SessionsRequest,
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

/// Stores one request per `(key, session, project)`, a minute apart.
fn add(data: &Ingested, requests: &[(&str, &str, &str)]) {
    let registry = Registry::bundled().unwrap();
    let events: Vec<PricedEvent> = (0_i64..)
        .zip(requests)
        .map(|(minute, (key, session, project))| {
            let event = UsageEvent {
                dedup_key: DedupKey::new(*key).unwrap(),
                occurred_at: UtcMillis(NOON + minute * 60_000),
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
