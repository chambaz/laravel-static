use crate::{
    BuildError, BuildOptions, BuildService, ContentRepository, MarkdownCollection, StaticSiteConfig,
};
use laravel::{
    Application,
    config::{Config, Env},
    console::{Console, command},
    container::{Inject, Registrar},
    foundation::ServiceProvider,
    prelude::*,
    view::{Html, View},
};
use std::{future::Future, net::SocketAddr, sync::Arc};

tokio::task_local! { static SNAPSHOT: ContentRepository; }
pub(crate) async fn with_snapshot<T>(
    snapshot: ContentRepository,
    future: impl Future<Output = T>,
) -> T {
    SNAPSHOT.scope(snapshot, future).await
}
fn framework_error(e: BuildError) -> laravel::Error {
    laravel::Error::msg(e.to_string())
}
pub struct StaticSiteServiceProvider;
impl ServiceProvider for StaticSiteServiceProvider {
    fn config(&self, config: &mut Config, _: &Env) {
        config.set(StaticSiteConfig::default());
    }
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        app.views()
            .namespace("static", laravel::embed!("resources/views"));
        app.instance(BuildService);
        let dynamic = Arc::new(tokio::sync::OnceCell::<ContentRepository>::new());
        app.bind(move |app| {
            let dynamic = Arc::clone(&dynamic);
            async move {
                if let Ok(snapshot) = SNAPSHOT.try_with(Clone::clone) {
                    return Ok(snapshot);
                }
                let repo = dynamic
                    .get_or_try_init(|| async {
                        let config = app.config().section::<StaticSiteConfig>();
                        let url = url::Url::parse(&app.config().app.url)
                            .map_err(|e| laravel::Error::msg(e.to_string()))?;
                        ContentRepository::discover(
                            &app.config().app.base_path,
                            config,
                            crate::build::prefix(&url),
                            false,
                        )
                        .map_err(framework_error)
                    })
                    .await?;
                Ok(repo.clone())
            }
        });
        let collections = app
            .config()
            .section::<StaticSiteConfig>()
            .collections
            .clone();
        app.routing().routes(move |route| {
            for collection in collections {
                let c = collection.clone();
                let pattern = collection.permalink.clone();
                route.get(
                    &pattern,
                    move |Params(slug): Params<String>, repo: Inject<ContentRepository>| {
                        let c = c.clone();
                        async move { post(&c, &repo, &slug) }
                    },
                );
                if let Some((path, template)) = collection.index.clone() {
                    let c = collection.clone();
                    let t = template.clone();
                    route.get(&path, move |repo: Inject<ContentRepository>| {
                        let c = c.clone();
                        let t = t.clone();
                        async move { index(&c, &repo, &t) }
                    });
                }
            }
        });
    }
}
fn post(c: &MarkdownCollection, repo: &ContentRepository, slug: &str) -> laravel::Result<View> {
    let page = repo
        .find(&c.name, slug)
        .cloned()
        .ok_or_else(|| laravel::abort(404))?;
    Ok(view(
        &page.template,
        data! {page=>&page, collection=>&c.name, site=>site_data()},
    )
    .with_html("content", Html::raw(page.body_html)))
}
fn index(c: &MarkdownCollection, repo: &ContentRepository, template: &str) -> View {
    let posts = repo.entries(&c.name);
    view(
        template,
        data! {posts,collection=>&c.name,site=>site_data()},
    )
}
fn site_data() -> serde_json::Value {
    serde_json::json!({"url":laravel::config().app.url,"name":laravel::config().app.name})
}

#[command("site:build")]
pub async fn build(
    app: &Application,
    console: &mut Console,
    #[arg(long)] drafts: bool,
) -> laravel::Result<()> {
    console.info("Building static site...");
    let report = BuildService
        .build(app, &BuildOptions { drafts })
        .await
        .map_err(framework_error)?;
    console.info(format!(
        "Published {} pages, {} collections and {} assets to {} in {} ms",
        report.pages,
        report.collections,
        report.assets,
        report.output.display(),
        report.elapsed_ms
    ));
    Ok(())
}
#[command("site:list")]
pub async fn list(
    app: &Application,
    console: &mut Console,
    #[arg(long)] drafts: bool,
) -> laravel::Result<()> {
    for target in BuildService
        .check(app, &BuildOptions { drafts })
        .await
        .map_err(framework_error)?
    {
        console.line(format!(
            "{}  {}  {}",
            target.canonical_path,
            target.source,
            target.output_path.display()
        ));
    }
    Ok(())
}
#[command("site:check")]
pub async fn check(
    app: &Application,
    console: &mut Console,
    #[arg(long)] drafts: bool,
) -> laravel::Result<()> {
    let targets = BuildService
        .check(app, &BuildOptions { drafts })
        .await
        .map_err(framework_error)?;
    console.info(format!("Validated {} export targets", targets.len()));
    Ok(())
}
#[command("site:serve", long_running)]
pub async fn serve(
    app: &Application,
    console: &mut Console,
    #[arg(long, default_value_t = 8080)] port: u16,
    #[arg(long, default_value = "127.0.0.1")] host: std::net::IpAddr,
    #[arg(long)] drafts: bool,
) -> laravel::Result<()> {
    let config = app.config().section::<StaticSiteConfig>();
    crate::build::config_validate(config).map_err(framework_error)?;
    let mut relative = config.output.clone();
    if drafts {
        let name = format!(
            "{}-drafts",
            relative
                .file_name()
                .ok_or_else(|| laravel::Error::msg("invalid output"))?
                .to_string_lossy()
        );
        relative.set_file_name(name);
    }
    let root = app.config().app.base_path.join(relative);
    if !root.join(".laravel-static-manifest.json").is_file() {
        return Err(laravel::Error::msg("Run site:build first"));
    }
    let addr = SocketAddr::new(host, port);
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .map_err(|e| laravel::Error::msg(e.to_string()))?;
    let url = crate::build::site_url(app).map_err(framework_error)?;
    let prefix = crate::build::prefix(&url);
    let service = tower_http::services::ServeDir::new(root);
    let router = if prefix.is_empty() {
        axum::Router::new().fallback_service(service)
    } else {
        axum::Router::new().nest_service(prefix, service)
    };
    console.info(format!("Preview: http://{addr}{prefix}/"));
    axum::serve(listener, router)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await
        .map_err(|e| laravel::Error::msg(e.to_string()))
}
