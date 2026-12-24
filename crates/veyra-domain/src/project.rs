//! Projects as the user names and groups them (ADR-027).
//!
//! A project is first identified by its normalised root path. Users can give it a
//! display name, and merge projects that are really one (a moved or renamed folder, a
//! second checkout). A merged project keeps its own identity, so merging can always be
//! undone exactly.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::source::PortError;

/// A stored project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectRecord {
    pub id: i64,
    /// Normalised project root path.
    pub path: String,
    /// The name the user gave it, if any.
    pub display_name: Option<String>,
    /// The project this one is merged into, if any. Merges are flattened, so this is
    /// always a project that is not itself merged.
    pub merged_into: Option<i64>,
    /// Whether any usage is recorded in it. A folder can lose its usage when its events
    /// turn out to belong to the project above it.
    pub has_usage: bool,
}

/// The parts of a normalised path (`c:/work/api` → `c:`, `work`, `api`).
fn segments(path: &str) -> Vec<&str> {
    path.split('/').filter(|part| !part.is_empty()).collect()
}

/// The last folder of a project's path, or the whole path when it has none ("/").
#[must_use]
pub fn folder_name(path: &str) -> &str {
    segments(path).last().copied().unwrap_or(path)
}

/// The last `depth` parts of a path, or the whole path when it has no more.
fn path_end(path: &str, depth: usize) -> String {
    let parts = segments(path);
    if depth >= parts.len() {
        return path.to_owned();
    }
    parts[parts.len() - depth..].join("/")
}

/// What to call each project where its path does not fit, by project id: the name the
/// user gave it, or else its folder's name, with as many parent folders as it takes to
/// tell it from every other project shown ("work/api" and "oss/api").
///
/// Projects merged into another are not shown on their own, so they do not lengthen
/// anyone's label.
#[must_use]
pub fn project_labels(projects: &[ProjectRecord]) -> BTreeMap<i64, String> {
    let mut labels: BTreeMap<i64, String> = projects
        .iter()
        .map(|p| {
            let label = p.display_name.as_deref().unwrap_or(folder_name(&p.path));
            (p.id, label.to_owned())
        })
        .collect();
    let shown = || projects.iter().filter(|p| p.merged_into.is_none());
    let names: HashSet<String> = shown()
        .filter_map(|p| p.display_name.as_deref())
        .map(str::to_lowercase)
        .collect();
    let mut open: Vec<&ProjectRecord> = shown().filter(|p| p.display_name.is_none()).collect();
    let mut depth = 1;
    // Each round lengthens the labels that still match another; a whole path is unique.
    while !open.is_empty() {
        let mut uses: HashMap<String, usize> = HashMap::new();
        for project in &open {
            *uses.entry(labels[&project.id].to_lowercase()).or_default() += 1;
        }
        depth += 1;
        open.retain(|project| {
            let label = labels[&project.id].to_lowercase();
            (uses[&label] > 1 || names.contains(&label)) && labels[&project.id] != project.path
        });
        for project in &open {
            labels.insert(project.id, path_end(&project.path, depth));
        }
    }
    labels
}

/// Why a project change was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProjectChangeError {
    #[error("project {0} does not exist")]
    NotFound(i64),
    #[error("a project cannot be merged into itself")]
    SelfMerge,
    #[error("project {0} is not merged into another project")]
    NotMerged(i64),
}

/// The longest display name a project may have, in characters.
pub const MAX_PROJECT_NAME_CHARS: usize = 80;

/// A display name as stored: trimmed, `None` when empty. Longer names are refused by the
/// caller before they reach storage.
#[must_use]
pub fn normalise_project_name(name: Option<&str>) -> Option<String> {
    name.map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_owned)
}

/// Reads and changes projects (implemented by the data layer).
pub trait ProjectRepository: Send + Sync {
    /// Every project, merged or not.
    ///
    /// # Errors
    /// Returns [`PortError`] when persistence fails.
    fn list_projects(&self) -> Result<Vec<ProjectRecord>, PortError>;

    /// Sets or clears a project's display name.
    ///
    /// # Errors
    /// [`ProjectChangeError::NotFound`] inside [`PortError`] for an unknown project, or a
    /// persistence failure.
    fn rename_project(&self, id: i64, name: Option<&str>) -> Result<ProjectRecord, PortError>;

    /// Merges `from` (and every project already merged into it) into `into`, so their
    /// usage counts as `into`'s from then on, including what was recorded before.
    ///
    /// # Errors
    /// [`ProjectChangeError`] inside [`PortError`] for unknown projects or a merge into
    /// itself, or a persistence failure.
    fn merge_project(&self, from: i64, into: i64) -> Result<(), PortError>;

    /// Undoes a merge: the project's usage counts as its own again.
    ///
    /// # Errors
    /// [`ProjectChangeError`] inside [`PortError`] for an unknown or unmerged project, or a
    /// persistence failure.
    fn unmerge_project(&self, id: i64) -> Result<(), PortError>;
}

#[cfg(test)]
mod tests {
    use super::{ProjectRecord, normalise_project_name, project_labels};

    fn project(id: i64, path: &str) -> ProjectRecord {
        ProjectRecord {
            id,
            path: path.to_owned(),
            display_name: None,
            merged_into: None,
            has_usage: true,
        }
    }

    fn labels(projects: &[ProjectRecord]) -> Vec<String> {
        project_labels(projects).into_values().collect()
    }

    #[test]
    fn a_project_is_called_by_its_name_or_its_folder() {
        let named = ProjectRecord {
            display_name: Some("Shop".to_owned()),
            ..project(2, "/home/dev/storefront")
        };
        assert_eq!(
            labels(&[project(1, "c:/users/dev/veyra"), named, project(3, "/")]),
            ["veyra", "Shop", "/"]
        );
    }

    #[test]
    fn folders_with_the_same_name_show_the_parents_that_differ() {
        assert_eq!(
            labels(&[
                project(1, "c:/work/api"),
                project(2, "c:/oss/api"),
                project(3, "c:/work/web"),
            ]),
            ["work/api", "oss/api", "web"]
        );
        assert_eq!(
            labels(&[
                project(1, "c:/a/src/api"),
                project(2, "c:/b/src/api"),
                project(3, "d:/a/src/api"),
                project(4, "/api"),
            ]),
            ["c:/a/src/api", "b/src/api", "d:/a/src/api", "/api"]
        );
    }

    #[test]
    fn a_folder_never_reads_like_another_projects_name() {
        let named = ProjectRecord {
            display_name: Some("API".to_owned()),
            ..project(1, "/x")
        };
        assert_eq!(
            labels(&[named, project(2, "/work/api")]),
            ["API", "/work/api"]
        );
    }

    #[test]
    fn merged_projects_do_not_lengthen_labels() {
        let merged = ProjectRecord {
            merged_into: Some(1),
            ..project(2, "/old/api")
        };
        assert_eq!(labels(&[project(1, "/work/api"), merged]), ["api", "api"]);
    }

    #[test]
    fn names_are_trimmed_and_empty_ones_cleared() {
        assert_eq!(
            normalise_project_name(Some("  Veyra ")),
            Some("Veyra".to_owned())
        );
        assert_eq!(normalise_project_name(Some("   ")), None);
        assert_eq!(normalise_project_name(None), None);
    }
}
