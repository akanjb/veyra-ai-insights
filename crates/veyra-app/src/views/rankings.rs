//! Rankings: the largest groups by tokens, cost or requests and an exact "Other", labelled for
//! display.

use veyra_analytics::concentration::share;
use veyra_analytics::dimension::{Dimension, DimensionValue};
use veyra_analytics::engine::GroupResult;
use veyra_analytics::metrics::MetricId;
use veyra_analytics::query::TimeGrain;
use veyra_analytics::top_n::top_n;

use super::project_names::ProjectNames;
use super::{evaluated, measures};
use crate::DataServices;
use crate::dto::{Measures, RankBy, RankRow};
use crate::error::ApiError;
use crate::scope::Resolved;

/// A group's filter key, display label and (for models) provider.
pub(crate) struct RowLabel {
    pub key: Option<String>,
    pub label: String,
    pub provider: Option<String>,
}

impl RankBy {
    const fn metric(self) -> MetricId {
        match self {
            Self::Tokens => MetricId::TotalTokens,
            Self::Cost => MetricId::ApiEquivalentCost,
            Self::Requests => MetricId::Requests,
        }
    }

    /// The ranked amount of a group (negative cost counts as none).
    pub(crate) fn amount(self, measures: &Measures) -> u64 {
        match self {
            Self::Tokens => measures.tokens,
            Self::Cost => u64::try_from(measures.cost_nano_usd.unwrap_or(0)).unwrap_or(0),
            Self::Requests => measures.requests,
        }
    }
}

/// A ranking: the top `n` groups by `by` and an exact "Other". Shares are of
/// `scope_total`, the scope's amount of the same measure.
pub(crate) fn ranking(
    groups: Vec<GroupResult>,
    n: usize,
    by: RankBy,
    scope_total: u64,
    label: impl Fn(&GroupResult) -> RowLabel,
) -> Vec<RankRow> {
    let ranked = top_n(groups, by.metric(), n);
    let mut rows: Vec<RankRow> = ranked
        .top
        .iter()
        .map(|group| {
            let RowLabel {
                key,
                label,
                provider,
            } = label(group);
            let measures = measures(&group.totals);
            RankRow {
                key,
                label,
                provider,
                measures,
                share: share(by.amount(&measures), scope_total),
                group_count: 1,
                is_other: false,
            }
        })
        .collect();
    if let Some(other) = ranked.other {
        let measures = measures(&other.totals);
        rows.push(RankRow {
            key: None,
            label: "Other".to_owned(),
            provider: None,
            measures,
            share: share(by.amount(&measures), scope_total),
            group_count: u64::try_from(other.group_count).unwrap_or(u64::MAX),
            is_other: true,
        });
    }
    rows
}

/// How groups of a dimension are keyed and labelled. Models are grouped with their
/// provider, so each model row carries its provider's identity colour.
pub(crate) struct Labeller {
    dimension: Dimension,
    /// Read only when projects are ranked.
    projects: Option<ProjectNames>,
}

impl Labeller {
    pub(crate) fn new(data: &DataServices, dimension: Dimension) -> Result<Self, ApiError> {
        let projects = (dimension == Dimension::Project)
            .then(|| ProjectNames::read(data))
            .transpose()?;
        Ok(Self {
            dimension,
            projects,
        })
    }

    /// The dimensions to group by.
    pub(crate) fn group_by(&self) -> Vec<Dimension> {
        match self.dimension {
            Dimension::Model => vec![Dimension::Provider, Dimension::Model],
            other => vec![other],
        }
    }

    pub(crate) fn label(&self, data: &DataServices, group: &GroupResult) -> RowLabel {
        self.label_key(data, &group.key)
    }

    /// Labels a group key (aligned with [`Self::group_by`]).
    pub(crate) fn label_key(&self, data: &DataServices, group: &[DimensionValue]) -> RowLabel {
        let names = &data.names;
        let key = group.first().cloned().flatten();
        let (key, label, provider) = match self.dimension {
            Dimension::Model => {
                let model = group.get(1).cloned().flatten();
                let label = model
                    .as_deref()
                    .map_or_else(|| "Unknown model".to_owned(), |id| names.model(id));
                (model, label, key)
            }
            Dimension::Provider => {
                let label = key.clone().map_or_else(
                    || "Unknown provider".to_owned(),
                    |k| names.label_provider(k).label,
                );
                (key, label, None)
            }
            Dimension::App => {
                let label = key.clone().map_or_else(
                    || "Unknown application".to_owned(),
                    |k| names.label_app(k).label,
                );
                (key, label, None)
            }
            Dimension::Interface => {
                let label = key.clone().map_or_else(
                    || "Unknown interface".to_owned(),
                    |k| names.label_interface(k).label,
                );
                (key, label, None)
            }
            Dimension::Gateway => {
                let label = key
                    .clone()
                    .map_or_else(|| "Direct".to_owned(), |k| names.label_provider(k).label);
                (key, label, None)
            }
            Dimension::Project => {
                let label = key
                    .as_ref()
                    .and_then(|id| self.projects.as_ref()?.label(id.parse().ok()?))
                    .unwrap_or("No project")
                    .to_owned();
                (key, label, None)
            }
            // Device keys arrive with the Organisation Hub; until then all usage is local.
            Dimension::Device => (key, "This device".to_owned(), None),
        };
        RowLabel {
            key,
            label,
            provider,
        }
    }
}

/// The ranking of one dimension over a scope's totals.
pub(crate) fn dimension_ranking(
    data: &DataServices,
    groups: Vec<GroupResult>,
    labeller: &Labeller,
    n: usize,
    by: RankBy,
    scope_total: u64,
) -> Vec<RankRow> {
    ranking(groups, n, by, scope_total, |group| {
        labeller.label(data, group)
    })
}

/// Groups of a scope by one dimension, totals only.
pub(crate) fn groups_of(
    data: &DataServices,
    scope: &Resolved,
    labeller: &Labeller,
) -> Result<Vec<GroupResult>, ApiError> {
    Ok(evaluated(
        data,
        &scope.spec(labeller.group_by(), TimeGrain::Total, false),
    )?
    .groups)
}

#[cfg(test)]
mod tests {
    use veyra_analytics::engine::GroupResult;
    use veyra_analytics::sums::BaseSums;
    use veyra_domain::money::NanoUsd;

    use super::{RowLabel, ranking};
    use crate::dto::RankBy;

    fn group(name: &str, tokens: u64, requests: u64, cost: i64) -> GroupResult {
        let mut totals = BaseSums {
            requests: Some(requests),
            tokens_priced: tokens,
            ..BaseSums::default()
        };
        totals.tokens.input_uncached = Some(tokens);
        totals.cost.total = NanoUsd(cost);
        GroupResult {
            key: vec![Some(name.to_owned())],
            totals,
            previous: None,
            series: vec![],
        }
    }

    #[test]
    fn the_first_row_is_the_largest_by_the_chosen_measure() {
        let groups = vec![
            group("large", 900, 20, 100),
            group("costly", 80, 10, 600),
            group("busy", 20, 70, 300),
        ];
        let first = |by, total| {
            let rows = ranking(groups.clone(), 1, by, total, |g| RowLabel {
                key: g.key[0].clone(),
                label: String::new(),
                provider: None,
            });
            assert!(rows[1].is_other && rows[1].group_count == 2);
            (rows[0].key.clone().unwrap(), rows[0].share)
        };
        assert_eq!(first(RankBy::Tokens, 1_000), ("large".to_owned(), 0.9));
        assert_eq!(first(RankBy::Cost, 1_000), ("costly".to_owned(), 0.6));
        assert_eq!(first(RankBy::Requests, 100), ("busy".to_owned(), 0.7));
    }
}
