//! Workspace path resolution.
//!
//! File tools only see paths inside one folder selected by the user. The rules
//! are intentionally strict and small so they are easy to audit:
//! - model-supplied paths must be relative (no absolute paths, no `..`)
//! - existing targets are canonicalized and must still be inside the root
//! - targets that do not exist yet are checked through their deepest existing
//!   ancestor, which catches symlinks along the way

use std::path::{Component, Path, PathBuf};

/// Validate a folder chosen by the user and return its canonical path.
pub fn canonical_root(path: &str) -> Result<PathBuf, String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err("Workspace path is empty.".to_string());
    }
    let root = std::fs::canonicalize(trimmed)
        .map_err(|err| format!("Cannot open workspace '{trimmed}': {err}"))?;
    if !root.is_dir() {
        return Err(format!("Workspace '{trimmed}' is not a folder."));
    }
    Ok(root)
}

/// Resolve a model-supplied path inside the canonical workspace `root`.
pub fn resolve(root: &Path, requested: &str) -> Result<PathBuf, String> {
    if requested.contains('\0') {
        return Err("Path contains a NUL byte.".to_string());
    }

    let requested_path = Path::new(requested);
    if requested_path.is_absolute() {
        return Err(
            "Absolute paths are not allowed. Use a path relative to the workspace.".to_string(),
        );
    }

    // Build a relative path, rejecting anything that could climb out.
    let mut relative = PathBuf::new();
    for component in requested_path.components() {
        match component {
            Component::Normal(part) => relative.push(part),
            Component::CurDir => {}
            Component::ParentDir => {
                return Err("Parent directory segments ('..') are not allowed.".to_string());
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err(
                    "Absolute paths are not allowed. Use a path relative to the workspace."
                        .to_string(),
                );
            }
        }
    }

    // `root` is canonical and `relative` only has normal parts, so this join
    // cannot escape lexically. Symlinks still need checking.
    let candidate = root.join(&relative);

    match std::fs::canonicalize(&candidate) {
        Ok(target) => {
            if target.starts_with(root) {
                Ok(target)
            } else {
                Err(format!("Path '{requested}' escapes the workspace."))
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            // The target may not exist yet (write_file / edit_file). Walk up to
            // the deepest existing ancestor and resolve that instead.
            resolve_missing_ancestor(root, &candidate, requested)
        }
        Err(err) => Err(format!("Cannot resolve path '{requested}': {err}")),
    }
}

fn resolve_missing_ancestor(
    root: &Path,
    candidate: &Path,
    requested: &str,
) -> Result<PathBuf, String> {
    let mut existing = candidate.to_path_buf();
    let mut missing: Vec<std::ffi::OsString> = Vec::new();

    loop {
        match std::fs::canonicalize(&existing) {
            Ok(ancestor) => {
                if !ancestor.starts_with(root) {
                    return Err(format!("Path '{requested}' escapes the workspace."));
                }
                let mut resolved = ancestor;
                for part in missing.iter().rev() {
                    resolved.push(part);
                }
                return Ok(resolved);
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                // A symlink whose target is missing also produces NotFound.
                if let Ok(metadata) = std::fs::symlink_metadata(&existing)
                    && metadata.file_type().is_symlink()
                {
                    return Err(format!(
                        "Path '{requested}' is a symlink whose target does not exist."
                    ));
                }
                let Some(name) = existing.file_name() else {
                    return Err(format!("Cannot resolve path '{requested}'."));
                };
                missing.push(name.to_os_string());
                if !existing.pop() {
                    return Err(format!("Cannot resolve path '{requested}'."));
                }
            }
            Err(err) => {
                return Err(format!("Cannot resolve path '{requested}': {err}"));
            }
        }
    }
}

/// Show a path relative to the workspace with forward slashes.
pub fn display_path(root: &Path, path: &Path) -> String {
    let relative = path.strip_prefix(root).unwrap_or(path);
    let text = relative.to_string_lossy().replace('\\', "/");
    if text.is_empty() {
        ".".to_string()
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = canonical_root(dir.path().to_str().unwrap()).unwrap();
        (dir, root)
    }

    #[test]
    fn resolves_paths_inside_the_workspace() {
        let (_dir, root) = setup();
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/main.rs"), "fn main() {}").unwrap();

        let resolved = resolve(&root, "src/main.rs").unwrap();
        assert_eq!(resolved, root.join("src/main.rs"));
        assert_eq!(resolve(&root, "./src/main.rs").unwrap(), resolved);
        assert_eq!(resolve(&root, ".").unwrap(), root);
    }

    #[test]
    fn rejects_parent_and_absolute_paths() {
        let (_dir, root) = setup();
        assert!(resolve(&root, "../outside.txt").is_err());
        assert!(resolve(&root, "src/../../outside.txt").is_err());
        assert!(resolve(&root, "/etc/passwd").is_err());
        assert!(resolve(&root, "nested/../escape").is_err());
    }

    #[test]
    fn resolves_missing_targets_inside_the_workspace() {
        let (_dir, root) = setup();
        let resolved = resolve(&root, "new/dir/file.txt").unwrap();
        assert_eq!(resolved, root.join("new/dir/file.txt"));
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlinks_that_point_outside() {
        use std::os::unix::fs::symlink;

        let (_dir, root) = setup();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("secret.txt"), "nope").unwrap();
        symlink(outside.path(), root.join("escape")).unwrap();

        assert!(resolve(&root, "escape/secret.txt").is_err());
        assert!(resolve(&root, "escape/new-file.txt").is_err());

        // A symlink to a file that does not exist is also rejected.
        symlink(outside.path().join("gone.txt"), root.join("broken")).unwrap();
        assert!(resolve(&root, "broken").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn allows_symlinks_that_stay_inside() {
        use std::os::unix::fs::symlink;

        let (_dir, root) = setup();
        std::fs::write(root.join("real.txt"), "hello").unwrap();
        symlink(root.join("real.txt"), root.join("alias.txt")).unwrap();

        let resolved = resolve(&root, "alias.txt").unwrap();
        assert_eq!(resolved, root.join("real.txt"));
    }
}
