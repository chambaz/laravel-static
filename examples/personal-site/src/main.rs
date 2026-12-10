use laravel::{Application, prelude::*, view::View};
use laravel_static::{MarkdownCollection, StaticSiteConfig, StaticSiteServiceProvider};
fn main() -> std::process::ExitCode {
    Application::configure()
        .with_providers(|p| {
            p.add(StaticSiteServiceProvider);
        })
        .with_config(|c, _| {
            c.section_mut::<StaticSiteConfig>()
                .route("/")
                .route("/about")
                .route("/projects/rust")
                .collection(
                    MarkdownCollection::new("blog")
                        .template("post")
                        .index("/blog/", "blog")
                        .feed("/rss.xml"),
                );
        })
        .with_routing(|r, _| {
            r.routes(|route| {
                route.get("/", home);
                route.get("/about", about);
                route.get("/projects/{slug}", project);
            });
        })
        .run()
}
async fn home() -> View {
    view("home", ())
}
async fn about() -> View {
    view("about", ())
}
async fn project(Params(slug): Params<String>) -> View {
    view("project", data! {slug})
}
