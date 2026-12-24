//! What projects are called, for every view that shows one (ADR-027).

use std::collections::BTreeMap;

use veyra_domain::project::{ProjectRecord, project_labels};

use super::internal;
use crate::DataServices;
use crate::dto::{Labelled, ProjectRef};
use crate::error::ApiError;

/// Every project with its label.
pub(crate) struct ProjectNames {
    records: BTreeMap<i64, ProjectRecord>,
    labels: BTreeMap<i64, String>,
}

impl ProjectNames {
    pub(crate) fn read(data: &DataServices) -> Result<Self, ApiError> {
        let projects = data.projects.list_projects().map_err(|e| internal(&e))?;
        Ok(Self::of(projects))
    }

    fn of(projects: Vec<ProjectRecord>) -> Self {
        Self {
            labels: project_labels(&projects),
            records: projects.into_iter().map(|p| (p.id, p)).collect(),
        }
    }

    pub(crate) fn records(&self) -> &BTreeMap<i64, ProjectRecord> {
        &self.records
    }

    /// What a project is called where its path does not fit.
    pub(crate) fn label(&self, id: i64) -> Option<&str> {
        self.labels.get(&id).map(String::as_str)
    }

    /// The project a stored id's usage counts toward: the one it is merged into, or itself.
    pub(crate) fn effective(&self, id: i64) -> Option<&ProjectRecord> {
        let record = self.records.get(&id)?;
        self.records.get(&record.merged_into.unwrap_or(id))
    }

    pub(crate) fn labelled(&self, id: i64) -> Option<Labelled> {
        Some(Labelled {
            key: id.to_string(),
            label: self.label(id)?.to_owned(),
        })
    }

    pub(crate) fn reference(&self, id: Option<i64>) -> Option<ProjectRef> {
        let record = self.records.get(&id?)?;
        Some(ProjectRef {
            id: record.id,
            label: self.label(record.id)?.to_owned(),
            path: record.path.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use veyra_domain::project::ProjectRecord;

    use super::ProjectNames;

    #[test]
    fn a_merged_project_counts_as_the_one_it_is_merged_into() {
        let record = |id, merged_into| ProjectRecord {
            id,
            path: format!("/p/{id}"),
            display_name: None,
            merged_into,
            has_usage: true,
        };
        let names = ProjectNames::of(vec![record(1, None), record(2, Some(1))]);
        assert_eq!(names.effective(2).map(|p| p.id), Some(1));
        assert_eq!(names.effective(1).map(|p| p.id), Some(1));
        assert!(names.effective(9).is_none());
    }
}
