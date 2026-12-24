//! Which project a line belongs to.
//!
//! Each line records the directory Claude Code was in at that moment, which changes when
//! the agent moves into a sub-folder. The project is the directory the session was
//! started in, and the log's own folder is named after it: Claude Code replaces every
//! character that is not a letter or digit with `-`.

use std::path::{Component, Path};

/// The project folder of a line: the ancestor of `cwd` (or `cwd` itself) that the log's
/// folder is named after, or `cwd` when none is, such as after moving to another
/// repository.
pub fn project_folder<'a>(cwd: &'a str, relative: &Path) -> &'a str {
    let folder = match relative.components().next() {
        Some(Component::Normal(name)) => name.to_str(),
        _ => None,
    };
    folder
        .and_then(|folder| ancestors(cwd).find(|path| names(folder, path)))
        .unwrap_or(cwd)
}

/// `path` without trailing separators, then each folder above it, up to the root.
fn ancestors(path: &str) -> impl Iterator<Item = &str> {
    let is_separator = |c: char| c == '/' || c == '\\';
    let trimmed = path.trim_end_matches(is_separator);
    let start = if trimmed.is_empty() { path } else { trimmed };
    std::iter::successors(Some(start), move |path| {
        let end = path.trim_end_matches(is_separator).rfind(is_separator)?;
        let above = path[..end].trim_end_matches(is_separator);
        // A root keeps its separator: "/" and "C:\".
        Some(if above.is_empty() || above.ends_with(':') {
            &path[..=end]
        } else {
            above
        })
        .filter(|above| above.len() < path.len())
    })
}

/// Whether Claude Code names the log folder of `path` `folder`. Case is ignored, because
/// Windows tools write drive letters either way.
fn names(folder: &str, path: &str) -> bool {
    let encoded = path.chars().flat_map(|c| {
        // Characters are replaced per UTF-16 unit, as JavaScript counts them.
        let (c, times) = if c.is_ascii_alphanumeric() {
            (c, 1)
        } else {
            ('-', c.len_utf16())
        };
        std::iter::repeat_n(c.to_ascii_lowercase(), times)
    });
    encoded.eq(folder.chars().map(|c| c.to_ascii_lowercase()))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::project_folder;

    fn folder<'a>(cwd: &'a str, log_folder: &str) -> &'a str {
        project_folder(cwd, &Path::new(log_folder).join("session.jsonl"))
    }

    #[test]
    fn a_sub_folder_belongs_to_the_folder_the_log_is_named_after() {
        let log = "C--Users-Dev-my-shop";
        for cwd in [
            "C:\\Users\\Dev\\my-shop",
            "C:\\Users\\Dev\\my-shop\\",
            "C:\\Users\\Dev\\my-shop\\apps\\web\\src",
            "c:/Users/Dev/my-shop/apps",
        ] {
            let found = folder(cwd, log);
            assert_eq!(found.len(), "C:/Users/Dev/my-shop".len(), "{cwd} → {found}");
        }
        assert_eq!(
            folder("/home/dev/shop/api", "-home-dev-shop"),
            "/home/dev/shop"
        );
        assert_eq!(
            folder("/home/dev/größe/x", "-home-dev-gr--e"),
            "/home/dev/größe"
        );
    }

    #[test]
    fn sessions_started_at_a_root_are_recognised() {
        assert_eq!(folder("/srv/app", "-"), "/");
        assert_eq!(folder("C:\\work\\app", "C--"), "C:\\");
    }

    #[test]
    fn an_unrelated_folder_is_its_own_project() {
        assert_eq!(folder("/work/other", "-home-dev-shop"), "/work/other");
        assert_eq!(folder("", "-home-dev-shop"), "");
    }
}
