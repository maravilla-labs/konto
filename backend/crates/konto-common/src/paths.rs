use std::path::{Component, PathBuf};

/// Parse a path that comes from data (a database row, a backup) and must stay
/// below a base directory. Only plain names are accepted: no absolute paths,
/// `.`, `..`, drive letters or backslashes, whatever system this runs on.
pub fn plain_relative_path(raw: &str) -> Option<PathBuf> {
    if raw.is_empty() || raw.len() > 1024 || raw.contains(['\\', ':', '\0']) {
        return None;
    }
    if raw.split('/').any(|part| part.is_empty() || part == "." || part == "..") {
        return None;
    }
    let path = PathBuf::from(raw);
    path.components().all(|c| matches!(c, Component::Normal(_))).then_some(path)
}

#[cfg(test)]
mod tests {
    use super::plain_relative_path;

    #[test]
    fn only_plain_relative_paths_are_accepted() {
        for good in ["a.pdf", "journal-attachments/x/y.pdf", "Müller & Co.pdf", "..a"] {
            assert!(plain_relative_path(good).is_some(), "{good}");
        }
        for bad in ["", "/etc/x", "../x", "a/../../x", "a//b", "./a", "a/", "C:/x", "a\\..\\b", "a\0"] {
            assert!(plain_relative_path(bad).is_none(), "{bad}");
        }
    }
}
