//! The website and documentation of Laravel Static, built with Laravel Static.
pub mod handlers;
pub mod navigation;

use laravel::{Application, foundation::ApplicationBuilder, routing::Router};
use laravel_static::{
    Highlighting, MarkdownCollection, StaticSiteConfig, StaticSiteServiceProvider,
};
use navigation::DocMatter;

/// Configures the application. `main` runs it, and tests create it.
pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_providers(|providers| {
            providers.add(StaticSiteServiceProvider);
        })
        .with_config(|config, _| {
            config
                .section_mut::<StaticSiteConfig>()
                .export_routes(true)
                .fail_on_broken_links(true)
                .smart_punctuation(true)
                .syntax_highlighting(Highlighting::light_dark("github-light", "github-dark"))
                .collection(
                    MarkdownCollection::new("docs")
                        .permalink("/docs/{path}/")
                        .template("docs.page")
                        .front_matter::<DocMatter>(),
                );
        })
        .with_middleware(|middleware, _| {
            middleware.append(handlers::share_layout);
        })
        .with_routing(|routing, _| {
            routing.routes(routes);
        })
}

fn routes(route: &mut Router) {
    route.get("/", handlers::home);
    route.get("/404.html", handlers::not_found);
    route.get("/robots.txt", handlers::robots);
    route.get("/llms.txt", handlers::llms);
    route.get("/llms-full.txt", handlers::llms_full);
    route.fallback(handlers::not_found);
}
