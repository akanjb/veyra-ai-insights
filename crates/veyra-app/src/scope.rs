//! Resolves a dashboard [`Scope`] into analytics terms: a time zone, a period of local
//! days, an optional comparison period and dimension filters.

use jiff::ToSpan;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use veyra_analytics::dimension::{Dimension, Filters};
use veyra_analytics::port::RangeQuery;
use veyra_analytics::query::{Period, QuerySpec, TimeGrain};

use crate::dto::{Comparison, Scope};
use crate::error::ApiError;

/// The most values one filter may list, and the longest one may be.
const MAX_FILTER_VALUES: usize = 200;
const MAX_FILTER_CHARS: usize = 200;

/// The longest range a view may cover.
const MAX_DAYS: i32 = 731;

/// A validated scope.
#[derive(Debug, Clone)]
pub(crate) struct Resolved {
    pub time_zone: TimeZone,
    pub start: Date,
    pub end: Date,
    /// Local days from `start` to `end`, inclusive.
    pub days: i32,
    pub period: Period,
    pub previous: Option<Period>,
    pub filters: Filters,
}

fn validation(message: impl Into<String>) -> ApiError {
    ApiError::Validation {
        message: message.into(),
    }
}

pub(crate) fn date(value: &str, what: &str) -> Result<Date, ApiError> {
    // The parser also reads other ISO 8601 forms, such as `20261107` or a date with a time.
    value
        .parse::<Date>()
        .ok()
        .filter(|date| date.to_string() == value)
        .ok_or_else(|| validation(format!("{what} `{value}` is not a YYYY-MM-DD date")))
}

/// Refuses filter values that no stored usage can have.
fn check_filter(dimension: Dimension, values: &[String]) -> Result<(), ApiError> {
    if values.len() > MAX_FILTER_VALUES {
        return Err(validation(format!(
            "a filter can list at most {MAX_FILTER_VALUES} values, not {}",
            values.len()
        )));
    }
    let is_valid = |value: &&String| match dimension {
        Dimension::Project => value.parse::<i64>().is_ok(),
        _ => value.chars().count() <= MAX_FILTER_CHARS,
    };
    match values.iter().find(|value| !is_valid(value)) {
        Some(value) => {
            let shown: String = value.chars().take(40).collect();
            Err(validation(format!("`{shown}` cannot be filtered by")))
        }
        None => Ok(()),
    }
}

/// Validates a scope.
///
/// # Errors
/// [`ApiError::Validation`] for an unknown time zone, invalid dates, a reversed or overlong
/// range.
pub(crate) fn resolve(scope: &Scope) -> Result<Resolved, ApiError> {
    let time_zone = TimeZone::get(&scope.time_zone)
        .map_err(|_| validation(format!("unknown time zone `{}`", scope.time_zone)))?;
    let start = date(&scope.start, "start")?;
    let end = date(&scope.end, "end")?;
    let days = start
        .until(end)
        .map_err(|e| validation(e.to_string()))?
        .get_days()
        + 1;
    if !(1..=MAX_DAYS).contains(&days) {
        return Err(validation(format!(
            "the range must cover 1 to {MAX_DAYS} days, not {days}"
        )));
    }
    let period =
        Period::local_days(start, days, &time_zone).map_err(|e| validation(e.to_string()))?;
    let previous = match scope.comparison {
        Comparison::None => None,
        // As many local days, so that days are compared with days also when the clock
        // changed in between.
        Comparison::Previous => {
            let first = start
                .checked_sub(days.days())
                .map_err(|e| validation(e.to_string()))?;
            Some(
                Period::local_days(first, days, &time_zone)
                    .map_err(|e| validation(e.to_string()))?,
            )
        }
    };
    let f = &scope.filters;
    let mut filters = Filters::new();
    for (dimension, values) in [
        (Dimension::Provider, &f.providers),
        (Dimension::Model, &f.models),
        (Dimension::App, &f.apps),
        (Dimension::Interface, &f.interfaces),
        (Dimension::Project, &f.projects),
    ] {
        check_filter(dimension, values)?;
        if !values.is_empty() {
            filters = filters.with(dimension, values.iter().cloned().map(Some));
        }
    }
    Ok(Resolved {
        time_zone,
        start,
        end,
        days,
        period,
        previous,
        filters,
    })
}

impl Resolved {
    /// A query over this scope.
    pub fn spec(&self, group_by: Vec<Dimension>, grain: TimeGrain, compare: bool) -> QuerySpec {
        QuerySpec {
            period: self.period,
            comparison: if compare { self.previous } else { None },
            filters: self.filters.clone(),
            group_by,
            grain,
            time_zone: self.time_zone.clone(),
        }
    }

    /// This scope narrowed to one project, whatever project filter it had.
    pub fn for_project(&self, id: i64) -> Self {
        Self {
            filters: self
                .filters
                .clone()
                .only(Dimension::Project, [Some(id.to_string())]),
            ..self.clone()
        }
    }

    /// The events of `period` that match this scope's filters.
    pub fn range(&self, period: Period) -> RangeQuery {
        RangeQuery {
            from: period.from(),
            until: period.until(),
            filters: self.filters.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::resolve;
    use crate::ApiError;
    use crate::dto::{Comparison, Scope, ScopeFilters};

    fn scope(start: &str, end: &str, tz: &str) -> Scope {
        Scope {
            time_zone: tz.to_owned(),
            start: start.to_owned(),
            end: end.to_owned(),
            comparison: Comparison::Previous,
            filters: ScopeFilters {
                models: vec!["claude-opus-5-5".to_owned()],
                ..ScopeFilters::default()
            },
        }
    }

    #[test]
    fn resolves_local_days_and_the_previous_period() {
        let resolved = resolve(&scope("2026-11-01", "2026-11-07", "Asia/Kolkata")).unwrap();
        let (from, until) = (resolved.period.from().0, resolved.period.until().0);
        assert_eq!(until - from, 7 * 86_400_000);
        // Midnight in Kolkata is 18:30 UTC the day before.
        assert_eq!(from % 86_400_000, 66_600_000);
        let previous = resolved.previous.unwrap();
        assert_eq!(previous.until(), resolved.period.from());
        assert!(!resolved.filters.is_empty());
    }

    fn with_projects(projects: Vec<String>) -> Scope {
        Scope {
            filters: ScopeFilters {
                projects,
                ..ScopeFilters::default()
            },
            ..scope("2026-11-01", "2026-11-02", "UTC")
        }
    }

    #[test]
    fn the_previous_period_has_as_many_local_days_across_a_clock_change() {
        // New York set its clocks back on 1 November 2026, a day of 25 hours.
        let resolved = resolve(&scope("2026-11-02", "2026-11-08", "America/New_York")).unwrap();
        let previous = resolved.previous.unwrap();
        assert_eq!(previous.until(), resolved.period.from());
        assert_eq!(
            previous.until().0 - previous.from().0,
            (7 * 24 + 1) * 3_600_000
        );
        assert_eq!(
            resolve(&with_projects(vec!["12".to_owned()])).unwrap().days,
            2
        );
    }

    #[test]
    fn rejects_invalid_scopes() {
        for bad in [
            scope("2026-11-07", "2026-11-01", "UTC"),
            scope("2026-13-01", "2026-13-02", "UTC"),
            scope("2026-11-01", "2026-11-02", "Mars/Olympus"),
            scope("2020-01-01", "2026-01-01", "UTC"),
            scope("20261101", "2026-11-02", "UTC"),
            scope("2026-11-01T10:00", "2026-11-02", "UTC"),
            with_projects(vec!["demo".to_owned()]),
            with_projects((0..500).map(|id| id.to_string()).collect()),
        ] {
            assert!(
                matches!(resolve(&bad), Err(ApiError::Validation { .. })),
                "{bad:?}"
            );
        }
    }
}
