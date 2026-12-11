//! The service provider: configuration defaults, services, views and collection routes.
use crate::{
    BuildService, ContentEntry, ContentRepository, Feed, MarkdownCollection, StaticSiteConfig,
    content::Markdown, dev, paths::ensure_relative, site::SiteUrl,
};
use axum::http::header;
use laravel::{
    config::{Config, Env},
    container::{Inject, Registrar},
    foundation::ServiceProvider,
    prelude::*,
    view::{
        Html, View,
        minijinja::{self, value::Kwargs},
    },
};
use serde::Serialize;
use std::{
    future::Future,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};

tokio::task_local! {
    /// The content snapshot of the build that is in progress.
    static SNAPSHOT: ContentRepository;
}

/// Returns true while a build renders pages.
pub(crate) fn in_build() -> bool {
    SNAPSHOT.try_with(|_| ()).is_ok()
}

/// The content outside a build, read on first use.
///
/// In debug mode, the content is read again when a file of a collection changes.
#[derive(Default)]
struct LiveContent {
    /// The fingerprint of the collection files, and the content that was read from them.
    cached: Mutex<Option<(u64, ContentRepository)>>,
}

impl LiveContent {
    fn get(
        &self,
        base: &Path,
        config: &StaticSiteConfig,
        watch: bool,
    ) -> crate::Result<ContentRepository> {
        let roots: Vec<PathBuf> = config
            .collections
            .iter()
            .map(|c| base.join(&c.directory))
            .collect();
        let stamp = match watch {
            true => dev::fingerprint(roots.iter().map(PathBuf::as_path), |_| false),
            false => 0,
        };
        let mut cached = self.cached.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((cached_stamp, content)) = cached.as_ref()
            && *cached_stamp == stamp
        {
            return Ok(content.clone());
        }
        let content = ContentRepository::discover(base, config, config.serve_drafts)?;
        *cached = Some((stamp, content.clone()));
        Ok(content)
    }
}

/// Runs `future` with `snapshot` as the repository that handlers receive.
pub(crate) async fn with_snapshot<T>(
    snapshot: ContentRepository,
    future: impl Future<Output = T>,
) -> T {
    SNAPSHOT.scope(snapshot, future).await
}

/// Registers Laravel Static in an application.
///
/// ```ignore
/// Application::configure().with_providers(|providers| {
///     providers.add(StaticSiteServiceProvider);
/// })
/// ```
pub struct StaticSiteServiceProvider;

impl ServiceProvider for StaticSiteServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        let mut site = StaticSiteConfig::default();
        site.serve_drafts(env.get("SITE_DRAFTS").unwrap_or(false));
        config.set(site);
    }

    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        app.views()
            .namespace("static", laravel::embed!("resources/views"));
        let config = app.config().section::<StaticSiteConfig>();
        let highlighting = config.highlighting.clone();
        let smart_punctuation = config.smart_punctuation;
        let collections = config.collections.clone();
        let base = app.config().app.base_path.clone();
        app.views().minijinja(move |environment| {
            let highlighting = highlighting.clone();
            environment.add_filter("markdown", move |text: &str, options: Kwargs| {
                let markdown = Markdown {
                    raw_html: false,
                    smart_punctuation,
                    highlighting: highlighting.as_ref(),
                };
                markdown_filter(text, &options, markdown)
            });
        });
        app.instance(BuildService);
        let debug = app.config().app.debug;
        if debug {
            app.middleware().append(dev::live_reload);
        }

        let live = Arc::new(LiveContent::default());
        app.bind(move |app| {
            let live = Arc::clone(&live);
            async move {
                if let Ok(snapshot) = SNAPSHOT.try_with(Clone::clone) {
                    return Ok(snapshot);
                }
                let config = app.config();
                let site = config.section::<StaticSiteConfig>();
                live.get(&config.app.base_path, site, config.app.debug)
                    .map_err(|e| laravel::Error::msg(e.to_string()))
            }
        });

        app.routing().routes(move |route| {
            if debug {
                route.get(dev::VERSION_PATH, dev::current_version);
            }
            for collection in collections {
                let has_root = base.join(&collection.directory).join("index.md").is_file();
                register_collection(route, Arc::new(collection), has_root);
            }
        });
    }
}

/// Registers the entry, bundle file, listing and feed routes of a collection.
///
/// `has_root` is true if a `{path}` collection has an `index.md` at its root. Then the collection
/// also serves the URL that it starts at, such as `/docs/`. A new root `index.md` needs a restart.
fn register_collection(
    route: &mut laravel::routing::Router,
    collection: Arc<MarkdownCollection>,
    has_root: bool,
) {
    if collection.uses_path() {
        // `{path}` has slashes, so one wildcard route serves the entries and their bundle files.
        let prefix = collection.path_prefix();
        if has_root {
            let entries = Arc::clone(&collection);
            route.get(prefix, move |repository: Inject<ContentRepository>| {
                let collection = Arc::clone(&entries);
                async move { path_entry(&collection, &repository, "").await }
            });
        }
        let entries = Arc::clone(&collection);
        route.get(
            &format!("{prefix}{{*path}}"),
            move |Params(path): Params<String>, repository: Inject<ContentRepository>| {
                let collection = Arc::clone(&entries);
                async move { path_entry(&collection, &repository, &path).await }
            },
        );
    } else {
        let entries = Arc::clone(&collection);
        route.get(
            &collection.permalink,
            move |Params(slug): Params<String>, repository: Inject<ContentRepository>| {
                let collection = Arc::clone(&entries);
                async move { entry(&collection, &repository, &slug) }
            },
        );
    }
    if !collection.uses_path() && collection.has_entry_directories() {
        let files = Arc::clone(&collection);
        route.get(
            &format!("{}{{file}}", collection.permalink),
            move |Params((slug, file)): Params<(String, String)>,
                  repository: Inject<ContentRepository>| {
                let collection = Arc::clone(&files);
                async move { bundle_file(&collection, &repository, &slug, &file).await }
            },
        );
    }
    if let Some((path, template)) = collection.index.clone() {
        let listing = Arc::clone(&collection);
        let first = template.clone();
        route.get(&path, move |repository: Inject<ContentRepository>| {
            let collection = Arc::clone(&listing);
            let template = first.clone();
            async move { index(&collection, &repository, &template, 1) }
        });
        if collection.per_page.is_some() {
            let listing = Arc::clone(&collection);
            route.get(
                &format!("{}/page/{{page}}", path.trim_end_matches('/')),
                move |Params(page): Params<usize>, repository: Inject<ContentRepository>| {
                    let collection = Arc::clone(&listing);
                    let template = template.clone();
                    async move {
                        // Page 1 is the index itself.
                        match page {
                            0 => Err(laravel::abort(404)),
                            1 => {
                                let path = collection.page_path(1).unwrap_or_default();
                                Ok(Redirect::to(path).permanent().into_response())
                            }
                            page => {
                                Ok(index(&collection, &repository, &template, page)?
                                    .into_response())
                            }
                        }
                    }
                },
            );
        }
    }
    for feed in collection.feeds.clone() {
        let feed = Arc::new(feed);
        let collection = Arc::clone(&collection);
        route.get(
            &feed.path.clone(),
            move |repository: Inject<ContentRepository>| {
                let collection = Arc::clone(&collection);
                let feed = Arc::clone(&feed);
                async move { feed_response(&feed, &collection, &repository) }
            },
        );
    }
}

fn find<'a>(
    collection: &MarkdownCollection,
    repository: &'a ContentRepository,
    slug: &str,
) -> laravel::Result<&'a ContentEntry> {
    repository
        .find(&collection.name, slug)
        .ok_or_else(|| laravel::abort(404))
}

fn entry(
    collection: &MarkdownCollection,
    repository: &ContentRepository,
    slug: &str,
) -> laravel::Result<View> {
    let page = find(collection, repository, slug)?;
    let data = data! { page => page, collection => &collection.name, site => site_data() };
    Ok(view(&page.template, data).with_html("content", Html::raw(page.body_html.clone())))
}

/// Serves the entry at `path`, or the bundle file at `path`, such as `guides/install/map.png`.
async fn path_entry(
    collection: &MarkdownCollection,
    repository: &ContentRepository,
    path: &str,
) -> laravel::Result<Response> {
    let path = path.trim_end_matches('/');
    if repository.find(&collection.name, path).is_some() {
        return Ok(entry(collection, repository, path)?.into_response());
    }
    // A path without a slash is a file of the root entry, such as `diagram.png` next to the
    // root `index.md`.
    let (slug, file) = path.rsplit_once('/').unwrap_or(("", path));
    bundle_file(collection, repository, slug, file).await
}

async fn bundle_file(
    collection: &MarkdownCollection,
    repository: &ContentRepository,
    slug: &str,
    file: &str,
) -> laravel::Result<Response> {
    let path = find(collection, repository, slug)?
        .asset(file)
        .ok_or_else(|| laravel::abort(404))?;
    let bytes = tokio::fs::read(path)
        .await
        .map_err(|e| laravel::Error::msg(format!("{}: {e}", path.display())))?;
    let content_type = mime_guess::from_path(path).first_or_octet_stream();
    Ok(([(header::CONTENT_TYPE, content_type.to_string())], bytes).into_response())
}

/// The position of a listing page, for links to the other pages.
#[derive(Serialize)]
struct Pagination {
    /// The number of this page, from 1.
    page: usize,
    pages: usize,
    per_page: Option<usize>,
    /// The number of entries on all pages.
    total: usize,
    previous: Option<String>,
    next: Option<String>,
}

fn index(
    collection: &MarkdownCollection,
    repository: &ContentRepository,
    template: &str,
    page: usize,
) -> laravel::Result<View> {
    let entries = repository.entries(&collection.name);
    let pages = collection.page_count(entries.len());
    if page > pages {
        return Err(laravel::abort(404));
    }
    let posts: Vec<_> = match collection.per_page {
        Some(per_page) => entries
            .iter()
            .skip((page - 1) * per_page)
            .take(per_page)
            .collect(),
        None => entries.iter().collect(),
    };
    let pagination = Pagination {
        page,
        pages,
        per_page: collection.per_page,
        total: entries.len(),
        previous: (page > 1).then(|| collection.page_path(page - 1)).flatten(),
        next: (page < pages)
            .then(|| collection.page_path(page + 1))
            .flatten(),
    };
    Ok(view(
        template,
        data! { posts, pagination, collection => &collection.name, site => site_data() },
    ))
}

fn feed_response(
    feed: &Feed,
    collection: &MarkdownCollection,
    repository: &ContentRepository,
) -> laravel::Result<Response> {
    let config = laravel::config();
    let site = SiteUrl::parse(&config.app.url).map_err(|e| laravel::Error::msg(e.to_string()))?;
    // A feed renders as a route, without the files of the build, so it looks for the file in
    // the asset directories and the page bundles.
    let base = &config.app.base_path;
    let assets = &config.section::<StaticSiteConfig>().assets;
    let is_file = |path: &str| {
        ensure_relative(Path::new(path)).is_ok()
            && (assets.iter().any(|dir| base.join(dir).join(path).is_file())
                || repository.has_bundle_file(path))
    };
    let xml = feed
        .render(&site, &config.app.name, collection, repository, &is_file)
        .map_err(|e| laravel::Error::msg(e.to_string()))?;
    Ok(([(header::CONTENT_TYPE, feed.content_type())], xml).into_response())
}

/// The template filter `markdown`: `{{ text | markdown }}`, or `{{ text | markdown(inline=true) }}`
/// without the paragraph around a single paragraph. Raw HTML is escaped.
fn markdown_filter(
    text: &str,
    options: &Kwargs,
    markdown: Markdown<'_>,
) -> Result<minijinja::Value, minijinja::Error> {
    let inline: Option<bool> = options.get("inline")?;
    options.assert_all_used()?;
    let html = markdown
        .render(text)
        .map_err(|e| minijinja::Error::new(minijinja::ErrorKind::InvalidOperation, e.to_string()))?
        .html;
    let html = match inline.unwrap_or(false) {
        true => unwrap_paragraph(&html).unwrap_or(&html),
        false => &html,
    };
    Ok(minijinja::Value::from_safe_string(html.to_owned()))
}

/// Returns the content of `<p>..</p>` if the HTML is one paragraph.
fn unwrap_paragraph(html: &str) -> Option<&str> {
    let inner = html.trim_end().strip_prefix("<p>")?.strip_suffix("</p>")?;
    (!inner.contains("<p>")).then_some(inner)
}

/// The site data of collection views. `url` is the origin, such as `https://example.com`,
/// without the deployment prefix: links to the site get the prefix when the build rewrites them,
/// as they do with Laravel's `url()`.
fn site_data() -> serde_json::Value {
    let app = &laravel::config().app;
    let url = SiteUrl::parse(&app.url).map_or_else(|_| app.url.clone(), |site| site.origin());
    serde_json::json!({ "url": url, "name": app.name })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unwraps_only_a_single_paragraph() {
        assert_eq!(
            unwrap_paragraph("<p>One <em>a</em></p>\n"),
            Some("One <em>a</em>")
        );
        assert_eq!(unwrap_paragraph("<p>One</p>\n<p>Two</p>\n"), None);
        assert_eq!(unwrap_paragraph("<ul><li>a</li></ul>"), None);
    }
}
