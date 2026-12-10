//! The service provider: configuration defaults, services, views and collection routes.
use crate::{
    BuildService, ContentEntry, ContentRepository, Feed, MarkdownCollection, StaticSiteConfig,
    content::Markdown, site::SiteUrl,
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
use std::{future::Future, sync::Arc};
use tokio::sync::OnceCell;

tokio::task_local! {
    /// The content snapshot of the build that is in progress.
    static SNAPSHOT: ContentRepository;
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
    fn config(&self, config: &mut Config, _: &Env) {
        config.set(StaticSiteConfig::default());
    }

    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        app.views()
            .namespace("static", laravel::embed!("resources/views"));
        let config = app.config().section::<StaticSiteConfig>();
        let highlighting = config.highlighting.clone();
        let smart_punctuation = config.smart_punctuation;
        let collections = config.collections.clone();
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

        // Outside a build, the repository is read on first use and kept until the process stops.
        let published = Arc::new(OnceCell::<ContentRepository>::new());
        app.bind(move |app| {
            let published = Arc::clone(&published);
            async move {
                if let Ok(snapshot) = SNAPSHOT.try_with(Clone::clone) {
                    return Ok(snapshot);
                }
                let repository = published
                    .get_or_try_init(|| async {
                        let config = app.config();
                        ContentRepository::discover(
                            &config.app.base_path,
                            config.section::<StaticSiteConfig>(),
                            false,
                        )
                    })
                    .await
                    .map_err(|e| laravel::Error::msg(e.to_string()))?;
                Ok(repository.clone())
            }
        });

        app.routing().routes(move |route| {
            for collection in collections {
                register_collection(route, Arc::new(collection));
            }
        });
    }
}

/// Registers the entry, bundle file, listing and feed routes of a collection.
fn register_collection(route: &mut laravel::routing::Router, collection: Arc<MarkdownCollection>) {
    let entries = Arc::clone(&collection);
    route.get(
        &collection.permalink,
        move |Params(slug): Params<String>, repository: Inject<ContentRepository>| {
            let collection = Arc::clone(&entries);
            async move { entry(&collection, &repository, &slug) }
        },
    );
    if collection.permalink.ends_with("{slug}/") {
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
                        if page < 2 {
                            return Err(laravel::abort(404));
                        }
                        index(&collection, &repository, &template, page)
                    }
                },
            );
        }
    }
    if let Some(feed) = collection.feed.clone() {
        let feed = Arc::new(feed);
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
    let xml = feed
        .render(&site, &config.app.name, collection, repository)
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

fn site_data() -> serde_json::Value {
    let app = &laravel::config().app;
    serde_json::json!({ "url": app.url, "name": app.name })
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
