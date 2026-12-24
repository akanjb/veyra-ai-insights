//! Re-pricing after a catalogue change (PRD FR-PRICE-03).
//!
//! The store pages through events priced with another catalogue version and persists new
//! attributions and costs; the caller resolves and prices them with the registry, keeping
//! pricing out of data access.

use std::collections::BTreeSet;
use std::sync::atomic::Ordering;

use veyra_domain::event::UsageEvent;
use veyra_domain::identity::{ModelId, ProviderId};
use veyra_domain::pricing::EventCost;

use crate::fingerprint::fingerprint;
use crate::mapping::{EVENT_SELECT, row_to_event};
use crate::write::upsert_cost;
use crate::{Store, StoreError, rollup};

/// A persisted event with its store id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredEvent {
    pub id: i64,
    pub event: UsageEvent,
    /// The fingerprint it had when it was read; a new cost is only applied while it is
    /// unchanged, so an update made by ingestion meanwhile is never overwritten.
    fingerprint: i64,
}

impl Store {
    /// Up to `limit` events after `after` (an event id) whose cost was computed with a
    /// catalogue version other than `catalog_version`, by id.
    ///
    /// # Errors
    /// Returns [`StoreError`] on database failure or unreadable stored data.
    pub fn events_priced_with_other_catalog(
        &self,
        catalog_version: &str,
        after: i64,
        limit: usize,
    ) -> Result<Vec<StoredEvent>, StoreError> {
        let limit = i64::try_from(limit).map_err(|_| StoreError::OutOfRange("limit"))?;
        self.with_reader(|connection| {
            let sql = format!(
                "{EVENT_SELECT} JOIN event_costs c ON c.event_id = e.id \
                 WHERE e.id > ?2 AND c.catalog_version <> ?1 ORDER BY e.id LIMIT ?3"
            );
            let mut statement = connection.prepare_cached(&sql)?;
            let parameters = rusqlite::params![catalog_version, after, limit];
            let rows = statement.query_map(parameters, |row| Ok(row_to_event(row)))?;
            rows.map(|row| {
                let (id, event, fingerprint) = row??;
                Ok(StoredEvent {
                    id,
                    event,
                    fingerprint,
                })
            })
            .collect()
        })
    }

    /// Persists the model, provider and cost of stored events and rebuilds the affected
    /// rollups. Events changed since they were read are skipped: they were priced again
    /// when they changed. Returns how many were updated.
    ///
    /// # Errors
    /// Returns [`StoreError`] on database failure; nothing is written in that case.
    pub fn apply_costs(&self, updates: &[(StoredEvent, EventCost)]) -> Result<usize, StoreError> {
        let mut writer = self.lock_writer()?;
        let transaction = writer.transaction()?;
        let mut buckets = BTreeSet::new();
        let mut count = 0;
        for (stored, cost) in updates {
            let attribution = &stored.event.attribution;
            let changed = transaction
                .prepare_cached(
                    "UPDATE usage_events SET fingerprint = ?3, provider_id = ?4, model_id = ?5 \
                     WHERE id = ?1 AND fingerprint = ?2",
                )?
                .execute(rusqlite::params![
                    stored.id,
                    stored.fingerprint,
                    fingerprint(&stored.event, cost),
                    attribution.provider.as_ref().map(ProviderId::as_str),
                    attribution.model.as_ref().map(ModelId::as_str),
                ])?;
            if changed == 0 {
                continue;
            }
            upsert_cost(&transaction, stored.id, cost)?;
            buckets.insert(stored.event.occurred_at.bucket_start().0);
            count += 1;
        }
        rollup::rebuild(&transaction, &buckets)?;
        transaction.commit()?;
        if count > 0 {
            self.data_version.fetch_add(1, Ordering::AcqRel);
        }
        Ok(count)
    }
}
