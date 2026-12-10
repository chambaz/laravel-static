//! Validation and mapping of URL paths and filesystem paths.
use crate::{BuildError, Result};
use std::{
    fs,
    path::{Component, Path, PathBuf},
};

/// Checks that a URL path is absolute, has no query or escape, and uses only safe segments.
pub(crate) fn validate_url_path(path: &str) -> Result<()> {
    let safe_segment = |segment: &str| {
        segment != "."
            && segment != ".."
            && segment
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    };
    if !path.starts_with('/')
        || path.contains("//")
        || path.contains(['?', '#', '%', '\\', '{', '}'])
        || !path.trim_matches('/').split('/').all(safe_segment)
    {
        return Err(BuildError::InvalidPath(path.to_owned()));
    }
    Ok(())
}

/// Maps a URL path to its published URL and its output file.
///
/// `/about` becomes `/about/` in `about/index.html`. A path that ends in `.html` stays a file.
pub(crate) fn output_path(path: &str) -> Result<(String, PathBuf)> {
    validate_url_path(path)?;
    if path == "/" {
        return Ok(("/".into(), "index.html".into()));
    }
    let trimmed = path.trim_matches('/');
    if trimmed.ends_with(".html") && !path.ends_with('/') {
        return Ok((format!("/{trimmed}"), trimmed.into()));
    }
    Ok((
        format!("/{trimmed}/"),
        PathBuf::from(trimmed).join("index.html"),
    ))
}

/// Checks that a filesystem path is relative and cannot leave its root.
pub(crate) fn ensure_relative(path: &Path) -> Result<()> {
    if path.as_os_str().is_empty()
        || path
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
    {
        return Err(BuildError::InvalidPath(format!(
            "expected a safe relative path, found {}",
            path.display()
        )));
    }
    Ok(())
}

/// Checks that no component of `path` below `base` is a symbolic link.
pub(crate) fn ensure_no_symlink(base: &Path, path: &Path) -> Result<()> {
    let mut current = base.to_owned();
    for component in path.components() {
        current.push(component);
        if fs::symlink_metadata(&current).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(BuildError::Symlink(current));
        }
    }
    Ok(())
}

/// Returns true if `value` can be used as one URL segment.
pub(crate) fn valid_slug(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_urls_to_output_files() {
        for (path, url, file) in [
            ("/", "/", "index.html"),
            ("/about", "/about/", "about/index.html"),
            ("/about/", "/about/", "about/index.html"),
            ("/blog/hello", "/blog/hello/", "blog/hello/index.html"),
            ("/404.html", "/404.html", "404.html"),
            ("/odd.html/", "/odd.html/", "odd.html/index.html"),
        ] {
            let (canonical, output) = output_path(path).unwrap();
            assert_eq!(canonical, url, "{path}");
            assert_eq!(output, Path::new(file), "{path}");
        }
    }

    #[test]
    fn rejects_unsafe_url_paths() {
        for path in [
            "",
            "about",
            "/../x",
            "/a/./b",
            "/foo/%2e%2e",
            "//example.com",
            "/a//b",
            "/foo?x=1",
            "/foo#x",
            "/foo\\bar",
            "/{slug}",
            "/caf\u{e9}",
            "/a b",
        ] {
            assert!(output_path(path).is_err(), "{path}");
        }
    }

    #[test]
    fn rejects_paths_that_are_not_safe_relative_paths() {
        for path in ["", "/etc", "../up", "a/../b", "./a"] {
            assert!(ensure_relative(Path::new(path)).is_err(), "{path}");
        }
        assert!(ensure_relative(Path::new("a/b.txt")).is_ok());
    }

    #[test]
    fn slugs_are_single_safe_segments() {
        assert!(valid_slug("hello-world_2"));
        for slug in ["", "a/b", "a.b", "a b", "caf\u{e9}"] {
            assert!(!valid_slug(slug), "{slug}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn finds_symlinked_components() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::create_dir(temp.path().join("real")).unwrap();
        std::os::unix::fs::symlink(temp.path().join("real"), temp.path().join("link")).unwrap();
        assert!(ensure_no_symlink(temp.path(), Path::new("real/file")).is_ok());
        assert!(matches!(
            ensure_no_symlink(temp.path(), Path::new("link/file")),
            Err(BuildError::Symlink(_))
        ));
    }
}
