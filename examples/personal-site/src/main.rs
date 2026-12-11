use laravel::{Application, prelude::*, view::View};
use russet::{MarkdownCollection, RussetConfig, RussetServiceProvider, Taxonomy};
fn main() -> std::process::ExitCode {
    Application::configure()
        .with_providers(|p| {
            p.add(RussetServiceProvider);
        })
        .with_config(|c, _| {
            c.section_mut::<RussetConfig>()
                .route("/")
                .route("/about")
                .route("/projects/rust")
                .collection(
                    MarkdownCollection::new("blog")
                        .template("post")
                        .index("/blog/", "blog")
                        .taxonomy(Taxonomy::new("tags").views("tags", "tag"))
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
