//! The page rollups of ADR-030 give exactly what the raw events give.
//!
//! A query over whole buckets with filters on the rollup's keys is read from the rollup;
//! the same query ending one millisecond earlier selects the same events (all requests
//! fall on whole seconds) but is read from the events. Every read is compared both ways
//! on random data, after late writes and after a project merge, and the migration's
//! backfill is checked against the incremental rebuild. The store's token, cost and
//! by-period reads (ADR-031) are compared with the port's default implementations.

#![allow(clippy::unwrap_used, reason = "test code: a failure aborts the test")]

mod support;

use std::collections::BTreeMap;
use std::sync::Arc;

use jiff::tz::TimeZone;
use veyra_analytics::dimension::{Dimension, DimensionValue, Filters};
use veyra_analytics::engine::period_starts;
use veyra_analytics::port::{
    ActivityReader, BaseSumsQuery, BaseSumsReader, BaseSumsRow, PricingReader, RangeQuery,
    ReadError, SizeReader,
};
use veyra_analytics::query::{Period, TimeGrain};
use veyra_analytics::sessions::{SessionQuery, SessionReader, SessionSort};
use veyra_analytics::sums::BaseSums;
use veyra_domain::audit::{AuditAction, AuditActor, AuditEntry};
use veyra_domain::identity::{AppId, ModelId};
use veyra_domain::project::ProjectRepository;
use veyra_domain::storage::{DeletionScope, StorageRepository};
use veyra_domain::time::UtcMillis;
use veyra_store::{PricedEvent, Storage, Store};

use support::{HOUR, NOV_8, Rng, TempDb, bundled_catalog, event, priced, tokens};

const SPAN_HOURS: i64 = 6;
const SORTS: [SessionSort; 6] = [
    SessionSort::LastActive,
    SessionSort::Tokens,
    SessionSort::Cost,
    SessionSort::Events,
    SessionSort::CacheWrites,
    SessionSort::Duration,
];

/// Requests of eight sessions over six hours, at whole seconds. Sessions mostly keep one
/// project and application, but sometimes switch within a bucket, and models vary.
fn random_events(rng: &mut Rng, prefix: &str, count: usize) -> Vec<PricedEvent> {
    let catalog = bundled_catalog();
    let models = ["claude-sonnet-5-5", "claude-opus-5-5", "gpt-6.1-sol"];
    (0..count)
        .map(|i| {
            let session = rng.below(8);
            let second =
                i64::try_from(rng.below(u64::try_from(SPAN_HOURS * 3_600).unwrap())).unwrap();
            let mut e = event(
                &format!("{prefix}{i}"),
                NOV_8 + second * 1_000,
                tokens(rng.below(20_000), rng.below(3_000)),
            );
            e.context.session_key = Some(format!("claude-code:r{session}"));
            let project = if rng.chance(15) { 9 } else { session % 3 };
            e.context.project_key = Some(format!("/p/{project}"));
            if rng.chance(10) {
                e.attribution.app = AppId::new("codex").unwrap();
            }
            e.attribution.model = if rng.chance(10) {
                None
            } else {
                Some(ModelId::new(*rng.pick(&models)).unwrap())
            };
            priced(e, &catalog)
        })
        .collect()
}

/// The same events, read from the rollup and from the events.
fn both(filters: &Filters) -> (RangeQuery, RangeQuery) {
    let rollup = RangeQuery {
        from: UtcMillis(NOV_8),
        until: UtcMillis(NOV_8 + SPAN_HOURS * HOUR),
        filters: filters.clone(),
    };
    let events = RangeQuery {
        until: UtcMillis(rollup.until.0 - 1),
        ..rollup.clone()
    };
    (rollup, events)
}

fn page(range: &RangeQuery, sort: SessionSort, offset: u32) -> SessionQuery {
    SessionQuery {
        from: range.from,
        until: range.until,
        filters: range.filters.clone(),
        sort,
        limit: 4,
        offset,
    }
}

fn sorted<T: std::fmt::Debug>(mut items: Vec<T>) -> Vec<T> {
    items.sort_by_key(|item| format!("{item:?}"));
    items
}

/// Every read agrees between the rollup and the events, for several filters.
fn assert_rollups_match_events(store: &Store) {
    let project = store
        .list_projects()
        .unwrap()
        .into_iter()
        .find(|p| p.path == "/p/1")
        .unwrap()
        .id;
    for filters in [
        Filters::new(),
        Filters::new().with(Dimension::Project, [Some(project.to_string())]),
        Filters::new().with(Dimension::App, [Some("codex".to_owned())]),
        Filters::new().with(Dimension::Model, [Some("claude-opus-5-5".to_owned()), None]),
    ] {
        let (rollup, events) = both(&filters);
        assert_eq!(store.spans(&rollup).unwrap(), store.spans(&events).unwrap());
        assert_eq!(
            store.project_spans(&rollup).unwrap(),
            store.project_spans(&events).unwrap()
        );
        assert_eq!(
            store.session_spans(&rollup, &[1, 3]).unwrap(),
            store.session_spans(&events, &[1, 3]).unwrap()
        );
        assert_eq!(
            sorted(store.session_sizes(&rollup).unwrap()),
            sorted(store.session_sizes(&events).unwrap())
        );
        assert_eq!(
            sorted(store.pricing_uses(&rollup).unwrap()),
            sorted(store.pricing_uses(&events).unwrap())
        );
        if filters.is_empty() {
            for listed in store
                .sessions(&page(&events, SessionSort::Cost, 0))
                .unwrap()
                .sessions
            {
                let whole = store.session(listed.id).unwrap().unwrap();
                assert_eq!(whole.summary, listed);
            }
        }
        for sort in SORTS {
            for offset in [0, 3] {
                assert_eq!(
                    store.sessions(&page(&rollup, sort, offset)).unwrap(),
                    store.sessions(&page(&events, sort, offset)).unwrap(),
                    "{sort:?} from {offset} with {filters:?}"
                );
            }
        }
    }
}

#[test]
fn every_page_read_matches_the_events() {
    let db = TempDb::new();
    let mut rng = Rng::new(0x0bad_5eed);
    db.store
        .write_events(&random_events(&mut rng, "a", 600), UtcMillis(NOV_8))
        .unwrap();
    // The data holds sessions that switch project or application within a bucket.
    let connection = rusqlite::Connection::open(db.path().join("veyra.db")).unwrap();
    let mixed: i64 = connection
        .query_row(
            "SELECT COUNT(*) FROM (SELECT 1 FROM rollup_15m_sessions \
             GROUP BY session_id, bucket_start HAVING COUNT(*) > 1)",
            [],
            |row| row.get(0),
        )
        .unwrap();
    drop(connection);
    assert!(mixed > 0);
    assert_rollups_match_events(&db.store);

    // Late requests land in buckets already rolled up.
    db.store
        .write_events(&random_events(&mut rng, "b", 200), UtcMillis(NOV_8))
        .unwrap();
    assert_rollups_match_events(&db.store);

    // Merging moves usage between projects, and the rollups follow.
    let projects = db.store.list_projects().unwrap();
    let id = |path: &str| projects.iter().find(|p| p.path == path).unwrap().id;
    db.store.merge_project(id("/p/9"), id("/p/1")).unwrap();
    assert_rollups_match_events(&db.store);

    // A deletion takes its requests out of the rollups, also from the middle of the range.
    let database = db.path().join("veyra.db");
    let store = Arc::new(Store::open(&database).unwrap());
    let storage = Storage::new(Arc::clone(&store), database, db.path().join("backups"));
    let scope = DeletionScope {
        from: Some(UtcMillis(NOV_8 + 2 * HOUR)),
        until: Some(UtcMillis(NOV_8 + 3 * HOUR)),
        connector: None,
    };
    let expected = storage.deletion_preview(&scope).unwrap().events;
    assert!(expected > 0);
    let entry = AuditEntry {
        at: UtcMillis(NOV_8),
        actor: AuditActor::User,
        action: AuditAction::Delete,
        detail: "synthetic".to_owned(),
    };
    storage.delete_events(&scope, expected, &entry).unwrap();
    assert_eq!(storage.deletion_preview(&scope).unwrap().events, 0);
    assert_rollups_match_events(&store);
}

#[test]
fn the_migration_fills_the_page_rollups_like_the_rebuild() {
    let db = TempDb::new();
    let mut rng = Rng::new(0x5ca1_ab1e);
    db.store
        .write_events(&random_events(&mut rng, "m", 400), UtcMillis(NOV_8))
        .unwrap();
    let (rollup, _) = both(&Filters::new());
    let before = (
        db.store.spans(&rollup).unwrap(),
        db.store.pricing_uses(&rollup).unwrap(),
        db.store
            .sessions(&page(&rollup, SessionSort::Cost, 0))
            .unwrap(),
    );

    // Back to the schema before the page rollups (dropping what later migrations add),
    // then reopen: the migrations run again.
    let path = db.path().join("veyra.db");
    let connection = rusqlite::Connection::open(&path).unwrap();
    connection
        .execute_batch(
            "DROP TABLE settings; DROP TABLE audit_log; DROP TABLE deleted_events; \
             DROP INDEX ingest_runs_started_at; \
             ALTER TABLE source_files DROP COLUMN parser_state; \
             DROP TABLE connector_events; DROP INDEX sessions_parent; \
             DROP TRIGGER connector_events_insert; DROP TRIGGER connector_events_delete; \
             DROP TRIGGER connector_events_update; \
             DROP TABLE rollup_15m_sessions; DROP TABLE rollup_15m_services; \
             DROP TABLE rollup_15m_pricing; DROP TABLE rollup_15m_size_totals; \
             DROP TABLE rollup_15m_tools; \
             ALTER TABLE usage_events DROP COLUMN web_searches; \
             ALTER TABLE event_costs DROP COLUMN web_search_nusd; \
             ALTER TABLE rollup_15m DROP COLUMN cost_web_search_nusd; \
             ALTER TABLE rollup_15m_totals DROP COLUMN cost_web_search_nusd; \
             ALTER TABLE rollup_15m_by_dimension DROP COLUMN cost_web_search_nusd; \
             ALTER TABLE rollup_15m DROP COLUMN requests_priced; \
             ALTER TABLE rollup_15m DROP COLUMN output_priced; \
             ALTER TABLE rollup_15m_totals DROP COLUMN requests_priced; \
             ALTER TABLE rollup_15m_totals DROP COLUMN output_priced; \
             ALTER TABLE rollup_15m_by_dimension DROP COLUMN requests_priced; \
             ALTER TABLE rollup_15m_by_dimension DROP COLUMN output_priced; \
             PRAGMA user_version = 6;",
        )
        .unwrap();
    drop(connection);
    let store = Store::open(&path).unwrap();
    let after = (
        store.spans(&rollup).unwrap(),
        store.pricing_uses(&rollup).unwrap(),
        store
            .sessions(&page(&rollup, SessionSort::Cost, 0))
            .unwrap(),
    );
    assert_eq!(before, after);
}

#[test]
fn request_size_totals_match_the_sizes_by_dimension() {
    let db = TempDb::new();
    let mut rng = Rng::new(0x51ce_0f00);
    db.store
        .write_events(&random_events(&mut rng, "z", 500), UtcMillis(NOV_8))
        .unwrap();
    let (unfiltered, _) = both(&Filters::new());
    // A filter that keeps every application reads the per-dimension sizes instead.
    let (every_app, _) = both(&Filters::new().with(
        Dimension::App,
        [
            Some("claude-code".to_owned()),
            Some("codex".to_owned()),
            None,
        ],
    ));
    let totals = db.store.request_sizes(&unfiltered).unwrap();
    assert_ne!(totals.len(), 0);
    assert_eq!(totals, db.store.request_sizes(&every_app).unwrap());
}

/// The store read through the port's default methods only: its token, cost and
/// by-period reads derive from `read_base_sums`.
struct Defaults<'a>(&'a Store);

impl BaseSumsReader for Defaults<'_> {
    fn read_base_sums(&self, query: &BaseSumsQuery) -> Result<Vec<BaseSumsRow>, ReadError> {
        self.0.read_base_sums(query)
    }
}

/// Totals, one dimension, services and every combination, unfiltered and filtered.
fn sum_queries(range: &RangeQuery) -> Vec<BaseSumsQuery> {
    let codex = Filters::new().with(Dimension::App, [Some("codex".to_owned())]);
    [
        (vec![], Filters::new()),
        (vec![], codex.clone()),
        (vec![Dimension::Model], Filters::new()),
        (vec![Dimension::Provider, Dimension::App], codex.clone()),
        (vec![Dimension::Project, Dimension::Model], codex),
    ]
    .into_iter()
    .map(|(group_by, filters)| BaseSumsQuery {
        from: range.from,
        until: range.until,
        filters,
        group_by,
        by_bucket: false,
    })
    .collect()
}

#[test]
fn token_and_cost_reads_equal_those_of_full_sums() {
    let db = TempDb::new();
    let mut rng = Rng::new(0x70ce_0005);
    db.store
        .write_events(&random_events(&mut rng, "t", 400), UtcMillis(NOV_8))
        .unwrap();
    let (range, _) = both(&Filters::new());
    let defaults = Defaults(&db.store);
    for query in sum_queries(&range) {
        for by_bucket in [false, true] {
            let query = BaseSumsQuery {
                by_bucket,
                ..query.clone()
            };
            assert_eq!(
                sorted(db.store.read_tokens(&query).unwrap()),
                sorted(defaults.read_tokens(&query).unwrap()),
                "tokens of {query:?}"
            );
            assert_eq!(
                sorted(db.store.read_costs(&query).unwrap()),
                sorted(defaults.read_costs(&query).unwrap()),
                "cost of {query:?}"
            );
        }
    }
}

/// Rows merged by period and key.
fn by_period_and_key(
    rows: Vec<BaseSumsRow>,
) -> BTreeMap<(Option<UtcMillis>, Vec<DimensionValue>), BaseSums> {
    let mut merged: BTreeMap<_, BaseSums> = BTreeMap::new();
    for row in rows {
        merged
            .entry((row.bucket_start, row.key))
            .or_default()
            .merge(&row.sums);
    }
    merged
}

#[test]
fn period_reads_equal_buckets_summed_per_period() {
    let db = TempDb::new();
    let mut rng = Rng::new(0x70ce_0006);
    db.store
        .write_events(&random_events(&mut rng, "p", 400), UtcMillis(NOV_8))
        .unwrap();
    let (whole, _) = both(&Filters::new());
    // A range starting inside the first period, as well as the whole data.
    let late = RangeQuery {
        from: UtcMillis(NOV_8 + 45 * 60_000),
        ..whole.clone()
    };
    let defaults = Defaults(&db.store);
    // Whole-hour, half-hour and quarter-hour offsets, by hour and by day.
    for zone in ["America/New_York", "Asia/Kolkata", "Asia/Kathmandu"] {
        let time_zone = TimeZone::get(zone).unwrap();
        for grain in [TimeGrain::Hour, TimeGrain::Day] {
            for range in [&whole, &late] {
                let period = Period::new(range.from, range.until).unwrap();
                let starts = period_starts(&period, grain, &time_zone).unwrap();
                for query in sum_queries(range) {
                    let rows = db.store.read_base_sums_by_period(&query, &starts).unwrap();
                    assert!(rows.iter().all(|row| {
                        row.bucket_start
                            .is_some_and(|start| starts.contains(&start))
                    }));
                    assert_eq!(
                        by_period_and_key(rows),
                        by_period_and_key(
                            defaults.read_base_sums_by_period(&query, &starts).unwrap()
                        ),
                        "{zone} {grain:?} {query:?}"
                    );
                }
            }
        }
    }
}
