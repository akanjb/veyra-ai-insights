//! Re-prices stored usage after the registry changed (FR-PRICE-03): new prices, and
//! models that were unknown when their usage was recorded.

use std::sync::atomic::{AtomicBool, Ordering};

use veyra_domain::pricing::price_event;
use veyra_domain::settings::SettingsRepository;
use veyra_registry::Registry;
use veyra_store::Store;

use crate::IngestError;

/// The catalogue version all stored usage was last priced with, as a JSON string.
const PRICED_WITH_KEY: &str = "pricing.catalog_version";
/// Events re-priced per transaction, so other writers never wait long.
const PAGE: usize = 1_000;

/// Prices every stored event again if the registry changed since this last completed.
/// Returns how many events were updated. An interrupted run continues at the next start.
///
/// # Errors
/// Returns [`IngestError::Store`] when the database fails, or [`IngestError::Cancelled`].
pub fn reprice(
    store: &Store,
    registry: &Registry,
    cancel: &AtomicBool,
) -> Result<u64, IngestError> {
    let catalog = registry.catalog();
    let current = format!("\"{}\"", catalog.version());
    // The setting only saves a pass over the stored costs: without it, look again.
    if store.setting(PRICED_WITH_KEY).ok().flatten().as_ref() == Some(&current) {
        return Ok(0);
    }
    let mut updated = 0;
    let mut after = 0;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(IngestError::Cancelled);
        }
        let page = store.events_priced_with_other_catalog(catalog.version(), after, PAGE)?;
        let Some(last) = page.last() else { break };
        after = last.id;
        let priced: Vec<_> = page
            .into_iter()
            .map(|mut stored| {
                let attribution = &mut stored.event.attribution;
                let reported = attribution.raw_model.as_deref();
                if let Some(model) = reported.and_then(|raw| registry.resolve_model(raw)) {
                    attribution.model = Some(model.id.clone());
                    attribution.provider = Some(model.provider.clone());
                }
                let cost = price_event(&stored.event, catalog);
                (stored, cost)
            })
            .collect();
        updated += u64::try_from(store.apply_costs(&priced)?).unwrap_or(u64::MAX);
    }
    let _ = store.set_setting(PRICED_WITH_KEY, &current);
    Ok(updated)
}
