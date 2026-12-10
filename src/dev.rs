//! Development in server mode: content reload and live reload. Both work only in debug mode.
//!
//! Each HTML page gets a script that asks for the version of the project once a second, and
//! reloads the page when the version changes. The version changes when a file of the project
//! changes, or when the server restarts.
use crate::StaticSiteConfig;
use axum::{
    body::{Body, to_bytes},
    http::{HeaderValue, header},
};
use laravel::http::{Next, Request, Response, middleware};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    sync::LazyLock,
    time::SystemTime,
};
use walkdir::WalkDir;

/// The route that returns the version of the project.
pub(crate) const VERSION_PATH: &str = "/_static/version";

/// The largest page that gets the live reload script.
const MAX_PAGE: usize = 16 * 1024 * 1024;

/// Directories that never affect a page: build output, dependencies and Rust code. A change to
/// Rust code needs a restart, which also changes the version.
const IGNORED: [&str; 4] = ["target", "node_modules", "storage", "src"];

/// A value that is different for each run of the server.
static BOOT: LazyLock<String> = LazyLock::new(|| {
    let started = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("{:x}{started:x}", std::process::id())
});

/// Returns a hash of the path, size and modification time of each file below the roots.
///
/// A root that does not exist adds nothing. A file that cannot be read is skipped.
pub(crate) fn fingerprint<'a>(
    roots: impl IntoIterator<Item = &'a Path>,
    skip: impl Fn(&Path) -> bool,
) -> u64 {
    let mut hasher = DefaultHasher::new();
    for root in roots {
        let files = WalkDir::new(root)
            .sort_by_file_name()
            .into_iter()
            .filter_entry(|entry| entry.depth() == 0 || !skip(entry.path()))
            .filter_map(Result::ok)
            .filter(|entry| entry.file_type().is_file());
        for file in files {
            file.path().hash(&mut hasher);
            if let Ok(metadata) = file.metadata() {
                metadata.len().hash(&mut hasher);
                metadata.modified().ok().hash(&mut hasher);
            }
        }
    }
    hasher.finish()
}

/// The version of the project: the server run and a fingerprint of the files that can change a
/// page, such as content, views, data and public files.
pub(crate) fn version(base: &Path, config: &StaticSiteConfig) -> String {
    let outputs: Vec<PathBuf> = [config.output_for(false), config.output_for(true)]
        .into_iter()
        .map(|output| base.join(output))
        .collect();
    let skip = |path: &Path| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        name.starts_with('.')
            || outputs.iter().any(|output| output == path)
            || (path.parent() == Some(base) && IGNORED.contains(&name.as_ref()))
    };
    format!("{}-{:x}", *BOOT, fingerprint([base], skip))
}

/// The handler of [`VERSION_PATH`].
pub(crate) async fn current_version() -> String {
    let config = laravel::config();
    let base = config.app.base_path.clone();
    let site = config.section::<StaticSiteConfig>().clone();
    tokio::task::spawn_blocking(move || version(&base, &site))
        .await
        .unwrap_or_default()
}

/// Adds the live reload script to each HTML page that is not part of a build.
#[middleware]
pub(crate) async fn live_reload(request: Request, next: Next) -> laravel::Result<Response> {
    let response = next.run(request).await;
    let is_html = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.starts_with("text/html"));
    if !is_html || crate::provider::in_build() {
        return Ok(response);
    }
    let (mut parts, body) = response.into_http().into_parts();
    let Ok(bytes) = to_bytes(body, MAX_PAGE).await else {
        return Err(laravel::Error::msg("the page is too large for live reload"));
    };
    let Ok(html) = String::from_utf8(bytes.to_vec()) else {
        return Ok(Response::from_http(axum::http::Response::from_parts(
            parts,
            Body::from(bytes),
        )));
    };
    let html = insert_script(&html, &script(&current_version().await));
    parts.headers.remove(header::CONTENT_LENGTH);
    parts
        .headers
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(Response::from_http(axum::http::Response::from_parts(
        parts,
        Body::from(html),
    )))
}

fn script(version: &str) -> String {
    format!(
        r#"<script>(() => {{
  const version = "{version}";
  const check = () => fetch("{VERSION_PATH}", {{ cache: "no-store" }})
    .then((response) => response.ok ? response.text() : version)
    .then((current) => current === version ? setTimeout(check, 1000) : location.reload())
    .catch(() => setTimeout(check, 1000));
  setTimeout(check, 1000);
}})();</script>"#
    )
}

/// Inserts `script` before the last `</body>`, or at the end if the page has none.
fn insert_script(html: &str, script: &str) -> String {
    let position = html
        .to_ascii_lowercase()
        .rfind("</body>")
        .unwrap_or(html.len());
    let mut output = String::with_capacity(html.len() + script.len());
    output.push_str(&html[..position]);
    output.push_str(script);
    output.push_str(&html[position..]);
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn the_script_goes_before_the_end_of_the_body() {
        assert_eq!(
            insert_script("<html><BODY>a</BODY></html>", "<s>"),
            "<html><BODY>a<s></BODY></html>"
        );
        assert_eq!(insert_script("<p>a</p>", "<s>"), "<p>a</p><s>");
    }

    #[test]
    fn the_version_changes_with_files_that_can_change_a_page() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path();
        for path in [
            "content/a.md",
            "src/main.rs",
            "node_modules/x.js",
            ".git/HEAD",
            "_site/index.html",
        ] {
            fs::create_dir_all(base.join(path).parent().unwrap()).unwrap();
            fs::write(base.join(path), "1").unwrap();
        }
        let config = StaticSiteConfig::default();
        let first = version(base, &config);
        assert_eq!(first, version(base, &config));
        for ignored in [
            "src/main.rs",
            "node_modules/x.js",
            ".git/HEAD",
            "_site/index.html",
        ] {
            fs::write(base.join(ignored), "changed").unwrap();
            assert_eq!(first, version(base, &config), "{ignored}");
        }
        fs::write(base.join("content/a.md"), "changed").unwrap();
        assert_ne!(first, version(base, &config));
        let second = version(base, &config);
        fs::write(base.join("content/b.md"), "new").unwrap();
        assert_ne!(second, version(base, &config));
    }

    #[test]
    fn a_missing_root_has_a_fingerprint() {
        let temp = tempfile::tempdir().unwrap();
        let missing = temp.path().join("missing");
        assert_eq!(
            fingerprint([missing.as_path()], |_| false),
            fingerprint([missing.as_path()], |_| false)
        );
    }
}
