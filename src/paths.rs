//! Validation and mapping of URL paths and filesystem paths.
use crate::{BuildError, Result};
use std::{
    fs,
    path::{Component, Path, PathBuf},
};

/// The characters that a URL path segment can have without percent-encoding.
const ENCODED: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

/// Percent-encodes a file name for a URL path segment: `My Photo@2x.png` becomes
/// `My%20Photo%402x.png`.
pub(crate) fn encode_segment(name: &str) -> String {
    percent_encoding::utf8_percent_encode(name, ENCODED).to_string()
}

/// The characters other than letters and digits that a URL path segment can have without
/// percent-encoding, as RFC 3986 defines them, and `%` for escapes. `:` and `*` are left out,
/// because Windows does not allow them in file names.
const SEGMENT_CHARACTERS: &[u8] = b"-._~!$&'()+,;=@%";

/// Decodes one URL path segment. Returns `None` if the segment is not safe as a file name.
fn decode_segment(segment: &str) -> Option<String> {
    let raw_safe = segment
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || SEGMENT_CHARACTERS.contains(&b));
    let escapes_valid = segment.split('%').skip(1).all(|escape| {
        escape.len() >= 2 && escape.as_bytes()[..2].iter().all(u8::is_ascii_hexdigit)
    });
    if !raw_safe || !escapes_valid {
        return None;
    }
    let decoded = percent_encoding::percent_decode_str(segment)
        .decode_utf8()
        .ok()?
        .into_owned();
    let safe = decoded != "."
        && decoded != ".."
        && !decoded.contains(['/', '\\'])
        && !decoded.chars().any(char::is_control);
    safe.then_some(decoded)
}

/// Checks that a URL path is absolute, has no query, and uses only safe segments.
///
/// A segment can have letters, digits, the other characters that RFC 3986 allows in a path
/// except `:` and `*`, such as `@` in `/@adam`, and percent-escapes, such as `My%20Photo.png`. Decoded, it must be a
/// safe file name.
pub(crate) fn validate_url_path(path: &str) -> Result<()> {
    if !path.starts_with('/')
        || path.contains("//")
        || !path
            .trim_matches('/')
            .split('/')
            .all(|segment| segment.is_empty() || decode_segment(segment).is_some())
    {
        return Err(BuildError::InvalidPath(path.to_owned()));
    }
    Ok(())
}

/// Returns the published URL path of an application path: `/about` becomes `/about/`.
///
/// A path whose last segment has a file extension, such as `/feed.json`, is not changed. Add a
/// trailing slash to publish such a path as a page: `/v1.2/`.
pub(crate) fn published_path(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    let is_file = trimmed
        .rsplit('/')
        .next()
        .is_some_and(|segment| segment.contains('.'));
    if is_file && !path.ends_with('/') {
        trimmed.to_owned()
    } else {
        format!("{trimmed}/")
    }
}

/// Maps a URL path to its published URL path and its output file.
///
/// `/about` becomes `/about/` in `about/index.html`, and `/feed.json` stays `feed.json`.
pub(crate) fn output_path(path: &str) -> Result<(String, PathBuf)> {
    validate_url_path(path)?;
    Ok(output_for(published_path(path)))
}

/// Maps the URL path of a file to its output file. The path does not change, so a file without
/// an extension, such as `/docs/Makefile`, stays a file.
pub(crate) fn file_output_path(path: &str) -> Result<(String, PathBuf)> {
    validate_url_path(path)?;
    if path.ends_with('/') {
        return Err(BuildError::InvalidPath(path.to_owned()));
    }
    Ok(output_for(path.to_owned()))
}

/// The output file of a published URL path.
fn output_for(published: String) -> (String, PathBuf) {
    // The output file has the decoded name: `/My%20Photo.png` is `My Photo.png`.
    let relative: PathBuf = published
        .split('/')
        .filter(|segment| !segment.is_empty())
        .filter_map(decode_segment)
        .collect();
    let output = if published.ends_with('/') {
        relative.join("index.html")
    } else {
        relative.to_owned()
    };
    (published, output)
}

/// Returns true if an output file is an HTML page.
pub(crate) fn is_page(output: &Path) -> bool {
    output
        .extension()
        .is_some_and(|extension| extension == "html")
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
            ("/feed.json", "/feed.json", "feed.json"),
            ("/a/robots.txt", "/a/robots.txt", "a/robots.txt"),
            ("/v1.2/", "/v1.2/", "v1.2/index.html"),
            (
                "/files/My%20Photo%402x.png",
                "/files/My%20Photo%402x.png",
                "files/My Photo@2x.png",
            ),
        ] {
            let (canonical, output) = output_path(path).unwrap();
            assert_eq!(canonical, url, "{path}");
            assert_eq!(output, Path::new(file), "{path}");
        }
    }

    #[test]
    fn only_html_files_are_pages() {
        assert!(is_page(Path::new("about/index.html")));
        assert!(is_page(Path::new("404.html")));
        assert!(!is_page(Path::new("feed.json")));
        assert!(!is_page(Path::new("LICENSE")));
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
            "/a:b",
            "/a*b",
            "/a\"b",
        ] {
            assert!(output_path(path).is_err(), "{path}");
        }
    }

    #[test]
    fn accepts_the_path_characters_of_rfc_3986() {
        let (published, output) = output_path("/@adam/it's(1)+2,3;a=b!$&").unwrap();
        assert_eq!(published, "/@adam/it's(1)+2,3;a=b!$&/");
        assert_eq!(output, Path::new("@adam/it's(1)+2,3;a=b!$&/index.html"));
    }

    #[test]
    fn rejects_unsafe_escapes() {
        for path in [
            "/%2e%2e/x",
            "/a%2fb",
            "/a%5cb",
            "/a%00",
            "/a%zz",
            "/a%2",
            "/%c3",
        ] {
            assert!(output_path(path).is_err(), "{path}");
        }
        assert_eq!(encode_segment("My Photo@2x.png"), "My%20Photo%402x.png");
        assert_eq!(encode_segment("caf\u{e9}.png"), "caf%C3%A9.png");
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
