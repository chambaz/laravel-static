//! The `russet:*` console commands.
use crate::{
    BrokenLink, BuildError, BuildOptions, BuildService, StaticSiteConfig, publish::MANIFEST,
    site::SiteUrl,
};
use laravel::{
    Application,
    console::{Console, command},
};
use std::net::{IpAddr, SocketAddr};
use tower_http::services::{ServeDir, ServeFile};

fn framework_error(error: BuildError) -> laravel::Error {
    laravel::Error::msg(error.to_string())
}

fn report_broken_links(console: &mut Console, links: &[BrokenLink]) {
    for link in links {
        console.warn(format!(
            "Broken link: {} links to {}, which is not in the output",
            link.linked_from, link.path
        ));
    }
}

/// Build the static site.
#[command("russet:build")]
pub async fn build(
    app: &Application,
    console: &mut Console,
    #[arg(long)] drafts: bool,
) -> laravel::Result<()> {
    console.info("Building static site...");
    let options = BuildOptions::default().with_drafts(drafts);
    let report = match BuildService.build(app, &options).await {
        Ok(report) => report,
        Err(BuildError::BrokenLinks(links)) => {
            report_broken_links(console, &links);
            return Err(laravel::Error::msg(format!(
                "{} broken links. The previous output has not been changed",
                links.len()
            )));
        }
        Err(error) => return Err(framework_error(error)),
    };
    report_broken_links(console, &report.broken_links);
    let site = SiteUrl::parse(&app.config().app.url).map_err(framework_error)?;
    if site.is_local() {
        console.warn(format!(
            "APP_URL is {}. The sitemap, feeds and absolute links use this URL. Set APP_URL to the public URL of the site before you deploy",
            site.as_str()
        ));
    }
    console.success(format!(
        "Published {}, {} and {} to {} in {} ms",
        count(report.targets.len(), "page"),
        count(report.collections, "collection"),
        count(report.assets, "asset"),
        report.output.display(),
        report.elapsed.as_millis()
    ));
    Ok(())
}

/// `count` and `noun`, with the plural form of `noun` if `count` is not 1.
fn count(count: usize, noun: &str) -> String {
    match count {
        1 => format!("1 {noun}"),
        count => format!("{count} {noun}s"),
    }
}

/// List the pages that a build exports.
#[command("russet:list")]
pub async fn list(
    app: &Application,
    console: &mut Console,
    #[arg(long)] drafts: bool,
) -> laravel::Result<()> {
    let options = BuildOptions::default().with_drafts(drafts);
    let report = BuildService
        .check(app, &options)
        .await
        .map_err(framework_error)?;
    for target in &report.targets {
        let redirect = target
            .redirect
            .as_ref()
            .map(|location| format!("  -> {location}"))
            .unwrap_or_default();
        console.line(format!(
            "{}  {}  {}{redirect}",
            target.canonical_path,
            target.source,
            target.output_path.display(),
        ));
    }
    Ok(())
}

/// Render every page and check every link, without a change to the output.
///
/// Fails on broken links.
#[command("russet:check")]
pub async fn check(
    app: &Application,
    console: &mut Console,
    #[arg(long)] drafts: bool,
) -> laravel::Result<()> {
    let options = BuildOptions::default().with_drafts(drafts);
    let report = BuildService
        .check(app, &options)
        .await
        .map_err(framework_error)?;
    report_broken_links(console, &report.broken_links);
    if !report.broken_links.is_empty() {
        return Err(laravel::Error::msg(format!(
            "{} broken links",
            report.broken_links.len()
        )));
    }
    console.success(format!(
        "Validated {} pages and {} assets",
        report.targets.len(),
        report.assets
    ));
    Ok(())
}

/// Serve the built site for a local preview.
#[command("russet:serve", long_running)]
pub async fn serve(
    app: &Application,
    console: &mut Console,
    #[arg(long, default_value_t = 8080)] port: u16,
    #[arg(long, default_value = "127.0.0.1")] host: IpAddr,
    #[arg(long)] drafts: bool,
) -> laravel::Result<()> {
    let config = app.config().section::<StaticSiteConfig>();
    config.validate().map_err(framework_error)?;
    let root = app.config().app.base_path.join(config.output_for(drafts));
    if !root.join(MANIFEST).is_file() {
        return Err(laravel::Error::msg(format!(
            "{} has no build. Run russet:build first",
            root.display()
        )));
    }
    let site = SiteUrl::parse(&app.config().app.url).map_err(framework_error)?;
    let files = ServeDir::new(&root).not_found_service(ServeFile::new(root.join("404.html")));
    let router = match site.prefix() {
        "" => axum::Router::new().fallback_service(files),
        prefix => axum::Router::new().nest_service(prefix, files),
    };
    let address = SocketAddr::new(host, port);
    let listener = tokio::net::TcpListener::bind(address)
        .await
        .map_err(|e| laravel::Error::msg(format!("{address}: {e}")))?;
    console.info(format!("Preview: http://{address}{}/", site.prefix()));
    axum::serve(listener, router)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await
        .map_err(|e| laravel::Error::msg(e.to_string()))
}
