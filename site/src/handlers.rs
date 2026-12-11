//! Route handlers, and the middleware that shares the data of the layout.
use crate::navigation::{self, Link, SidebarSection};
use laravel::{
    container::Inject,
    http::{Next, Request, Response, header, middleware},
    prelude::*,
    view::View,
};
use laravel_static::{ContentRepository, Heading};
use serde::Serialize;

/// The repository of Laravel Static, for "Edit this page" links.
const REPOSITORY: &str = "https://github.com/chambaz/laravel-static";

/// The data of a documentation page that is not in the page itself.
#[derive(Serialize)]
struct DocsPage<'a> {
    sidebar: Vec<SidebarSection>,
    previous: Option<Link>,
    next: Option<Link>,
    /// The second- and third-level headings, for the table of contents.
    toc: Vec<&'a Heading>,
    edit_url: String,
}

/// Shares the data of the layout with every view: the current path and, on a documentation
/// page, its sidebar, neighbors and table of contents.
#[middleware]
pub async fn share_layout(request: Request, next: Next) -> laravel::Result<Response> {
    let path = request.path().to_owned();
    laravel::view::share("current_path", &path);
    laravel::view::share("repository", REPOSITORY);
    let docs_slug = path
        .strip_prefix("/docs")
        .map(|slug| slug.trim_matches('/').to_owned());
    laravel::view::share("in_docs", docs_slug.is_some());
    if let Some(slug) = docs_slug {
        let content = laravel::resolve::<ContentRepository>().await?;
        if let Some(entry) = content.find("docs", &slug) {
            let (previous, next) = navigation::neighbors(&content, &slug);
            let file = if slug.is_empty() { "index" } else { &slug };
            laravel::view::share(
                "docs",
                DocsPage {
                    sidebar: navigation::sidebar(&content, &slug),
                    previous,
                    next,
                    toc: entry
                        .toc
                        .iter()
                        .filter(|heading| matches!(heading.level, 2 | 3))
                        .collect(),
                    edit_url: format!("{REPOSITORY}/edit/main/site/content/docs/{file}.md"),
                },
            );
        }
    }
    Ok(next.run(request).await)
}

pub async fn home() -> View {
    view("home", ())
}

/// The page for a missing URL. Static hosts serve it as `/404.html`.
pub async fn not_found() -> View {
    view("404", data! { not_found => true }).with_status(404)
}

fn text(body: String) -> Response {
    ([(header::CONTENT_TYPE, "text/plain; charset=utf-8")], body).into_response()
}

const SUMMARY: &str = "Laravel Static publishes a Laravel Rust application as a static website: it renders selected routes and Markdown collections through the application router, and writes HTML that any static host can serve.";

/// The public URL of the site, with the deployment prefix and without a trailing slash, such as
/// `https://example.com/project`. The build does not rewrite links in text files, so they use it.
fn site_url() -> String {
    laravel::config().app.url.trim_end_matches('/').to_owned()
}

/// `/robots.txt`: allows every crawler, and points to the sitemap.
pub async fn robots() -> Response {
    text(format!(
        "User-agent: *\nAllow: /\n\nSitemap: {}/sitemap.xml\n",
        site_url()
    ))
}

/// `/llms.txt`: the documentation pages, as <https://llmstxt.org> describes.
pub async fn llms(content: Inject<ContentRepository>) -> Response {
    let site = site_url();
    let mut body = format!("# Laravel Static\n\n> {SUMMARY}\n\n## Documentation\n\n");
    for entry in navigation::ordered(&content) {
        body.push_str(&format!(
            "- [{}]({site}{}): {}\n",
            entry.title,
            entry.permalink,
            entry.description.as_deref().unwrap_or_default()
        ));
    }
    body.push_str(&format!(
        "\n## Optional\n\n- [All pages in one file]({site}/llms-full.txt)\n"
    ));
    text(body)
}

/// `/llms-full.txt`: every documentation page as Markdown.
pub async fn llms_full(content: Inject<ContentRepository>) -> Response {
    let pages: Vec<String> = navigation::ordered(&content)
        .into_iter()
        .map(|entry| format!("# {}\n\n{}", entry.title, entry.markdown.trim()))
        .collect();
    text(format!(
        "# Laravel Static\n\n> {SUMMARY}\n\n{}\n",
        pages.join("\n\n---\n\n")
    ))
}
