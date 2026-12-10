//! The service provider: configuration defaults, services, views and collection routes.
use crate::{BuildService, ContentRepository, MarkdownCollection, StaticSiteConfig, site::SiteUrl};
use laravel::{
    config::{Config, Env},
    container::{Inject, Registrar},
    foundation::ServiceProvider,
    prelude::*,
    view::{Html, View},
};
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
                        let site = SiteUrl::parse(&config.app.url)?;
                        ContentRepository::discover(
                            &config.app.base_path,
                            config.section::<StaticSiteConfig>(),
                            site.prefix(),
                            false,
                        )
                    })
                    .await
                    .map_err(|e| laravel::Error::msg(e.to_string()))?;
                Ok(repository.clone())
            }
        });

        let collections = app
            .config()
            .section::<StaticSiteConfig>()
            .collections
            .clone();
        app.routing().routes(move |route| {
            for collection in collections {
                let collection = Arc::new(collection);
                let entries = Arc::clone(&collection);
                route.get(
                    &collection.permalink,
                    move |Params(slug): Params<String>, repository: Inject<ContentRepository>| {
                        let collection = Arc::clone(&entries);
                        async move { entry(&collection, &repository, &slug) }
                    },
                );
                if let Some((path, template)) = collection.index.clone() {
                    let listing = Arc::clone(&collection);
                    route.get(&path, move |repository: Inject<ContentRepository>| {
                        let collection = Arc::clone(&listing);
                        let template = template.clone();
                        async move { index(&collection, &repository, &template) }
                    });
                }
            }
        });
    }
}

fn entry(
    collection: &MarkdownCollection,
    repository: &ContentRepository,
    slug: &str,
) -> laravel::Result<View> {
    let page = repository
        .find(&collection.name, slug)
        .ok_or_else(|| laravel::abort(404))?;
    let data = data! { page => page, collection => &collection.name, site => site_data() };
    Ok(view(&page.template, data).with_html("content", Html::raw(page.body_html.clone())))
}

fn index(collection: &MarkdownCollection, repository: &ContentRepository, template: &str) -> View {
    let posts = repository.entries(&collection.name);
    view(
        template,
        data! { posts, collection => &collection.name, site => site_data() },
    )
}

fn site_data() -> serde_json::Value {
    let app = &laravel::config().app;
    serde_json::json!({ "url": app.url, "name": app.name })
}
