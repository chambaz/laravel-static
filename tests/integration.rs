use laravel::{Application, prelude::*, testing::MakesHttpRequests, view::Html};
use russet::{
    BuildError, BuildOptions, BuildService, ContentRepository, Feed, Highlighting,
    MarkdownCollection, RussetConfig, RussetServiceProvider, Taxonomy,
};
use std::{fs, path::Path};
fn application(base: &Path, routes: &[&str], blog: bool) -> Application {
    let routes = routes.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    Application::configure()
        .for_testing(base)
        .with_env("APP_URL", "https://example.com")
        .with_providers(|p| {
            p.add(RussetServiceProvider);
        })
        .with_config(move |c, _| {
            let c = c.section_mut::<RussetConfig>();
            for route in routes {
                c.route(route);
            }
            if blog {
                c.collection(
                    MarkdownCollection::new("blog")
                        .index("/blog/", "russet::collection")
                        .feed("/rss.xml"),
                );
            }
        })
        .with_routing(|r, _| {
            r.routes(|r| {
                r.get("/", || async { Html::raw("<h1>Home</h1>") });
                r.get("/about", || async { Html::raw("<h1>About</h1>") });
                r.get("/json", || async { Json("no") });
                r.get("/count", |repo: Inject<ContentRepository>| async move {
                    Html::raw(format!("<p>Entries: {}</p>", repo.entries("blog").len()))
                });
                r.get("/redirect", || async { Redirect::to("/about") });
                r.get("/failure", || async { laravel::abort(500) });
            });
        })
        .create()
}
#[tokio::test]
async fn hybrid_build_and_rollback() {
    let temp = tempfile::tempdir().unwrap();
    let base = temp.path();
    fs::create_dir_all(base.join("content/blog")).unwrap();
    fs::create_dir_all(base.join("public/css")).unwrap();
    fs::write(base.join("public/css/site.css"), "body{}").unwrap();
    fs::write(
        base.join("content/blog/hello.md"),
        "+++\ntitle = \"Hello & goodbye\"\ndate = 2020-01-01\n+++\n# Markdown\n",
    )
    .unwrap();
    fs::write(
        base.join("content/blog/draft.md"),
        "---\ntitle: Draft\ndraft: true\n---\nSecret",
    )
    .unwrap();
    let app = application(base, &["/", "/about"], true);
    let report = app
        .scope(async || BuildService.build(&app, &BuildOptions::default()).await)
        .await
        .unwrap();
    let pages: Vec<_> = report
        .targets
        .iter()
        .map(|t| t.canonical_path.as_str())
        .collect();
    assert_eq!(
        pages,
        ["/", "/about/", "/blog/", "/blog/hello/", "/rss.xml"]
    );
    let root = base.join("_site");
    assert!(
        fs::read_to_string(root.join("index.html"))
            .unwrap()
            .contains("Home")
    );
    assert!(
        fs::read_to_string(root.join("blog/hello/index.html"))
            .unwrap()
            .contains(r#"<h1 id="markdown">Markdown</h1>"#)
    );
    assert!(!root.join("blog/draft").exists());
    assert!(root.join("css/site.css").exists());
    assert!(
        fs::read_to_string(root.join("rss.xml"))
            .unwrap()
            .contains("Hello &amp; goodbye")
    );
    assert!(
        fs::read_to_string(root.join("sitemap.xml"))
            .unwrap()
            .contains("https://example.com/blog/hello/")
    );
    let draft_app = application(base, &["/count"], true);
    // Initialize the dynamic repository before exporting drafts; the build must still use
    // its own snapshot for dependency-injected custom handlers.
    let dynamic = draft_app.resolve::<ContentRepository>().await;
    assert_eq!(dynamic.entries("blog").len(), 1);
    BuildService
        .build(&draft_app, &BuildOptions::default().with_drafts(true))
        .await
        .unwrap();
    assert!(base.join("_site-drafts/blog/draft/index.html").exists());
    assert!(
        fs::read_to_string(base.join("_site-drafts/count/index.html"))
            .unwrap()
            .contains("Entries: 2")
    );
    assert!(
        !fs::read_to_string(base.join("_site-drafts/sitemap.xml"))
            .unwrap()
            .contains("/draft/")
    );
    assert!(!root.join("blog/draft").exists());
    let broken = application(base, &["/json"], false);
    assert!(
        broken
            .scope(async || BuildService.build(&broken, &BuildOptions::default()).await)
            .await
            .is_err()
    );
    assert!(root.join("about/index.html").exists());
    let rebuild = application(base, &["/"], false);
    rebuild
        .scope(async || BuildService.build(&rebuild, &BuildOptions::default()).await)
        .await
        .unwrap();
    assert!(!root.join("about").exists());
}
#[tokio::test]
async fn collisions_and_unmanaged_output_are_rejected() {
    let temp = tempfile::tempdir().unwrap();
    let base = temp.path();
    let app = application(base, &["/about", "/about/"], false);
    assert!(
        BuildService
            .check(&app, &BuildOptions::default())
            .await
            .is_err()
    );
    fs::create_dir(base.join("_site")).unwrap();
    fs::write(base.join("_site/keep.txt"), "keep").unwrap();
    let app = application(base, &["/"], false);
    assert!(
        BuildService
            .build(&app, &BuildOptions::default())
            .await
            .is_err()
    );
    assert!(base.join("_site/keep.txt").exists());
}
#[tokio::test]
async fn unacceptable_responses_fail_with_context() {
    let t = tempfile::tempdir().unwrap();
    for (path, expected) in [
        ("/missing", "404"),
        ("/failure", "500"),
        ("/json", "text/html"),
    ] {
        let app = application(t.path(), &[path], false);
        let error = BuildService
            .build(&app, &BuildOptions::default())
            .await
            .unwrap_err()
            .to_string();
        assert!(error.contains(path) && error.contains(expected), "{error}");
        assert!(!t.path().join("_site").exists());
    }
}
#[laravel::http::middleware]
async fn verify_export_request(
    request: Request,
    next: laravel::http::Next,
) -> laravel::Result<Response> {
    if request.header("accept") != Some("text/html") || request.header("cookie").is_some() {
        return Err(laravel::abort(403));
    }
    Ok(next.run(request).await)
}

struct Projects;
#[async_trait::async_trait]
impl russet::RouteProvider for Projects {
    async fn paths(&self, _: &Application) -> russet::Result<Vec<String>> {
        Ok(vec!["/projects/rust".into()])
    }
}
struct AdditionalFile;
impl russet::BuildTask for AdditionalFile {
    fn name(&self) -> &str {
        "additional-file"
    }
    fn stage(&self) -> russet::BuildStage {
        russet::BuildStage::BeforePublish
    }
    fn run(&self, context: &russet::BuildContext<'_>) -> russet::Result<()> {
        assert!(context.base.join("Cargo.toml").exists() || context.base.is_dir());
        let name = if context.publishing {
            "extra.txt"
        } else {
            "checked.txt"
        };
        fs::write(context.staging.join(name), "extra")?;
        Ok(())
    }
}
#[tokio::test]
async fn native_middleware_injection_and_extensions() {
    struct Greeting(&'static str);
    let t = tempfile::tempdir().unwrap();
    let app = Application::configure()
        .for_testing(t.path())
        .with_env("APP_URL", "https://example.com/docs/")
        .with_providers(|p| {
            p.add(RussetServiceProvider);
        })
        .with_config(|c, _| {
            c.section_mut::<RussetConfig>()
                .route_provider(Projects)
                .build_task(AdditionalFile);
        })
        .with_services(|s| {
            s.instance(Greeting("Injected"));
        })
        .with_middleware(|m, _| {
            m.append(verify_export_request);
        })
        .with_routing(|r, _| {
            r.routes(|r| {
                r.get(
                    "/projects/{slug}",
                    |Params(slug): Params<String>, greeting: Inject<Greeting>| async move {
                        Html::raw(format!("<p>{} {slug}</p>", greeting.0))
                    },
                );
            });
        })
        .create();
    let report = BuildService
        .build(&app, &BuildOptions::default())
        .await
        .unwrap();
    assert_eq!(report.targets.len(), 1);
    assert!(
        fs::read_to_string(t.path().join("_site/projects/rust/index.html"))
            .unwrap()
            .contains("Injected rust")
    );
    assert!(t.path().join("_site/extra.txt").exists());
    assert!(
        fs::read_to_string(t.path().join("_site/sitemap.xml"))
            .unwrap()
            .contains("https://example.com/docs/projects/rust/")
    );
}

#[tokio::test]
async fn limits_apply_to_route_body_and_time() {
    let t = tempfile::tempdir().unwrap();
    let app = Application::configure()
        .for_testing(t.path())
        .with_env("APP_URL", "https://example.com")
        .with_providers(|p| {
            p.add(RussetServiceProvider);
        })
        .with_config(|c, _| {
            let c = c.section_mut::<RussetConfig>();
            c.route("/slow");
            c.timeout = std::time::Duration::from_millis(5);
        })
        .with_routing(|r, _| {
            r.routes(|r| {
                r.get("/slow", || async {
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                    Html::raw("Slow")
                });
            });
        })
        .create();
    assert!(
        BuildService
            .build(&app, &BuildOptions::default())
            .await
            .unwrap_err()
            .to_string()
            .contains("timeout")
    );
    let app = Application::configure()
        .for_testing(t.path())
        .with_env("APP_URL", "https://example.com")
        .with_providers(|p| {
            p.add(RussetServiceProvider);
        })
        .with_config(|c, _| {
            let c = c.section_mut::<RussetConfig>();
            c.route("/large");
            c.max_body = 4;
        })
        .with_routing(|r, _| {
            r.routes(|r| {
                r.get("/large", || async { Html::raw("larger than four bytes") });
            });
        })
        .create();
    assert!(
        BuildService
            .build(&app, &BuildOptions::default())
            .await
            .unwrap_err()
            .to_string()
            .contains("response body")
    );
}

#[tokio::test]
async fn locked_output_and_asset_conflicts_are_rejected() {
    let t = tempfile::tempdir().unwrap();
    let app = Application::configure()
        .for_testing(t.path())
        .with_env("APP_URL", "https://example.com")
        .with_providers(|p| {
            p.add(RussetServiceProvider);
        })
        .with_config(|c, _| {
            c.section_mut::<RussetConfig>().route("/slow");
        })
        .with_routing(|r, _| {
            r.routes(|r| {
                r.get("/slow", || async {
                    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                    Html::raw("Slow")
                });
            });
        })
        .create();
    // Two builds for the same output at the same time: one waits for nothing and fails.
    let options = BuildOptions::default();
    let (first, second) = tokio::join!(
        BuildService.build(&app, &options),
        BuildService.build(&app, &options),
    );
    let errors: Vec<String> = [first, second]
        .into_iter()
        .filter_map(|result| result.err().map(|e| e.to_string()))
        .collect();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("another build"), "{errors:?}");
    let leftovers: Vec<_> = fs::read_dir(t.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with(".russet"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
    let app = application(t.path(), &["/"], false);
    fs::create_dir(t.path().join("public")).unwrap();
    fs::write(t.path().join("public/index.html"), "collision").unwrap();
    assert!(
        BuildService
            .check(&app, &BuildOptions::default())
            .await
            .unwrap_err()
            .to_string()
            .contains("collision")
    );
    // The failed check leaves the output of the earlier build.
    assert!(t.path().join("_site/slow/index.html").exists());
    assert!(!t.path().join("_site/index.html").exists());
}

#[cfg(unix)]
#[tokio::test]
async fn symlinked_assets_are_rejected() {
    use std::os::unix::fs::symlink;
    let t = tempfile::tempdir().unwrap();
    fs::create_dir(t.path().join("public")).unwrap();
    fs::write(t.path().join("private.txt"), "private").unwrap();
    symlink(
        t.path().join("private.txt"),
        t.path().join("public/leak.txt"),
    )
    .unwrap();
    let app = application(t.path(), &["/"], false);
    assert!(
        BuildService
            .check(&app, &BuildOptions::default())
            .await
            .unwrap_err()
            .to_string()
            .contains("symlink")
    );
}

fn site(base: &Path, url: &str, configure: fn(&mut RussetConfig)) -> Application {
    Application::configure()
        .for_testing(base)
        .with_env("APP_URL", url)
        .with_providers(|p| {
            p.add(RussetServiceProvider);
        })
        .with_config(move |c, _| configure(c.section_mut::<RussetConfig>()))
        .with_routing(|r, _| {
            r.routes(|r| {
                r.get("/", || async {
                    Html::raw(
                        r#"<link rel="stylesheet" href="/css/site.css"><a href="/about">About</a> <a href="/old">Old</a> <a href="https://laravel.com/docs">External</a> <a href="/files/guide.pdf">Guide</a>"#,
                    )
                });
                r.get("/about", || async {
                    Html::raw(r##"<h2 id="intro">Intro</h2><a href="/">Home</a> <a href="../team">Team</a> <a href="/about?tab=2#top">Tab</a> <a href="#intro">Intro</a> <a href="/about#missing">Missing</a>"##)
                });
                r.get("/team", || async { Html::raw("<h1>Team</h1>") });
                r.get("/lonely", || async { Html::raw(r#"<a href="/nowhere">Nowhere</a>"#) });
                r.permanent_redirect("/old", "/about");
                r.get("/robots.txt", || async { "User-agent: *" });
                r.get("/feed.json", || async { Json(vec!["a", "b"]) });
            });
        })
        .create()
}

fn read(base: &Path, path: &str) -> String {
    fs::read_to_string(base.join(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
}

#[tokio::test]
async fn files_redirects_and_the_not_found_page_are_exported() {
    let t = tempfile::tempdir().unwrap();
    let app = site(t.path(), "https://example.com", |c| {
        c.route("/robots.txt")
            .route("/feed.json")
            .route("/old")
            .route("/404.html");
    });
    let report = BuildService
        .build(&app, &BuildOptions::default())
        .await
        .unwrap();
    assert_eq!(read(t.path(), "_site/robots.txt"), "User-agent: *");
    assert_eq!(read(t.path(), "_site/feed.json"), r#"["a","b"]"#);
    assert!(t.path().join("_site/404.html").is_file());
    let redirect = read(t.path(), "_site/old/index.html");
    assert!(
        redirect.contains(r#"content="0; url=/about/""#),
        "{redirect}"
    );
    let old = report
        .targets
        .iter()
        .find(|t| t.canonical_path == "/old/")
        .unwrap();
    assert_eq!(old.redirect.as_deref(), Some("/about/"));
    let sitemap = read(t.path(), "_site/sitemap.xml");
    assert!(!sitemap.contains("<loc>"), "no HTML pages: {sitemap}");
    assert!(read(t.path(), "_site/.russet-manifest.json").contains(r#""redirect""#));
}

#[tokio::test]
async fn links_are_rewritten_for_the_prefix_and_broken_links_are_reported() {
    let t = tempfile::tempdir().unwrap();
    fs::create_dir_all(t.path().join("public/css")).unwrap();
    fs::write(t.path().join("public/css/site.css"), "body{}").unwrap();
    let app = site(t.path(), "https://example.com/docs", |c| {
        c.route("/").route("/about");
    });
    let report = BuildService
        .build(&app, &BuildOptions::default())
        .await
        .unwrap();
    let home = read(t.path(), "_site/index.html");
    for expected in [
        r#"href="/docs/css/site.css""#,
        r#"href="/docs/about/""#,
        r#"href="https://laravel.com/docs""#,
    ] {
        assert!(home.contains(expected), "{expected}: {home}");
    }
    let about = read(t.path(), "_site/about/index.html");
    for expected in [
        r#"href="/docs/""#,
        r#"href="/docs/team/""#,
        r#"href="/docs/about/?tab=2#top""#,
    ] {
        assert!(about.contains(expected), "{expected}: {about}");
    }
    let broken: Vec<_> = report
        .broken_links
        .iter()
        .map(|link| (link.path.as_str(), link.linked_from.as_str()))
        .collect();
    assert_eq!(
        broken,
        [
            ("/files/guide.pdf", "/"),
            ("/old/", "/"),
            ("/team/", "/about/"),
            ("/about/#missing", "/about/"),
        ]
    );
}

#[tokio::test]
async fn a_crawl_exports_linked_pages_and_fails_on_a_broken_link() {
    let t = tempfile::tempdir().unwrap();
    fs::create_dir_all(t.path().join("public/files")).unwrap();
    fs::write(t.path().join("public/files/guide.pdf"), "pdf").unwrap();
    fs::create_dir_all(t.path().join("public/css")).unwrap();
    fs::write(t.path().join("public/css/site.css"), "body{}").unwrap();
    let app = site(t.path(), "https://example.com", |c| {
        c.route("/").crawl(true);
    });
    let report = BuildService
        .check(&app, &BuildOptions::default())
        .await
        .unwrap();
    assert!(!t.path().join("_site").exists(), "a check does not publish");
    let pages: Vec<_> = report
        .targets
        .iter()
        .map(|t| (t.canonical_path.as_str(), t.source.to_string()))
        .collect();
    assert_eq!(
        pages,
        [
            ("/", "route".to_owned()),
            ("/about/", "crawled".to_owned()),
            ("/old/", "crawled".to_owned()),
            ("/team/", "crawled".to_owned()),
        ]
    );
    let broken: Vec<_> = report
        .broken_links
        .iter()
        .map(|l| l.path.as_str())
        .collect();
    assert_eq!(broken, ["/about/#missing"], "only the missing heading");

    let app = site(t.path(), "https://example.com", |c| {
        c.route("/lonely").crawl(true);
    });
    let error = BuildService
        .build(&app, &BuildOptions::default())
        .await
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("/nowhere (linked from /lonely/)") && error.contains("404"),
        "{error}"
    );
    assert!(!t.path().join("_site").exists());
}

fn blog(base: &Path, files: &[(&str, &str)]) -> Application {
    for (path, content) in files {
        let path = base.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
    fs::create_dir_all(base.join("resources/views")).unwrap();
    fs::write(
        base.join("resources/views/list.html"),
        "{% for post in posts %}<a href=\"{{ post.permalink }}\">{{ post.title }}</a>{% endfor %}\
         <p>{{ pagination.page }}/{{ pagination.pages }} of {{ pagination.total }}</p>\
         {% if pagination.previous %}<a rel=\"prev\" href=\"{{ pagination.previous }}\">Newer</a>{% endif %}\
         {% if pagination.next %}<a rel=\"next\" href=\"{{ pagination.next }}\">Older</a>{% endif %}",
    )
    .unwrap();
    fs::write(
        base.join("resources/views/post.html"),
        "<link rel=\"canonical\" href=\"{{ site.url }}{{ page.permalink }}\"><h1>{{ page.title }}</h1><p>{{ page.data.author }}, {{ page.reading_time }} min</p>\
         {% for h in page.toc %}<a href=\"#{{ h.id }}\">{{ h.title }}</a>{% endfor %}{{ content }}\
         <footer>{{ \"Made with **care**\" | markdown(inline=true) }}</footer>",
    )
    .unwrap();
    Application::configure()
        .for_testing(base)
        .with_env("APP_URL", "https://example.com/site")
        .with_env("APP_NAME", "Example")
        .with_providers(|p| {
            p.add(RussetServiceProvider);
        })
        .with_config(|c, _| {
            c.section_mut::<RussetConfig>()
                .syntax_highlighting(Highlighting::light_dark("github-light", "github-dark"))
                .collection(
                    MarkdownCollection::new("writing")
                        .front_matter::<Post>()
                        .template("post")
                        .index("/writing/", "list")
                        .paginate(2)
                        .feed(Feed::atom("/writing/atom.xml").title("Writing"))
                        .feed("/rss.xml"),
                );
        })
        .create()
}

#[derive(serde::Deserialize, serde::Serialize)]
struct Post {
    author: String,
}

fn post(day: u32) -> String {
    format!(
        "---\ntitle: Post {day}\ndate: 2020-01-{day:02}\nauthor: Adam\n---\n## Part one\n\nText.\n"
    )
}

#[tokio::test]
async fn collections_paginate_bundle_files_highlight_code_and_publish_feeds() {
    let t = tempfile::tempdir().unwrap();
    let essay = "---\ntitle: Essay\ndate: 2020-02-01\nauthor: Adam\n---\n## Setup\n\n![Chart](chart.png)\n\n```rust\nfn main() {}\n```\n";
    let app = blog(
        t.path(),
        &[
            ("content/writing/one.md", &post(1)),
            ("content/writing/two.md", &post(2)),
            ("content/writing/three.md", &post(3)),
            ("content/writing/essay/index.md", essay),
            ("content/writing/essay/chart.png", "png"),
        ],
    );
    let report = BuildService
        .build(&app, &BuildOptions::default())
        .await
        .unwrap();
    let paths: Vec<_> = report
        .targets
        .iter()
        .map(|t| (t.canonical_path.as_str(), t.source.to_string()))
        .collect();
    assert_eq!(
        paths,
        [
            ("/rss.xml", "feed:writing".to_owned()),
            ("/writing/", "collection:writing".to_owned()),
            ("/writing/atom.xml", "feed:writing".to_owned()),
            ("/writing/essay/", "markdown:writing".to_owned()),
            ("/writing/essay/chart.png", "file:writing".to_owned()),
            ("/writing/one/", "markdown:writing".to_owned()),
            ("/writing/page/1/", "collection:writing".to_owned()),
            ("/writing/page/2/", "collection:writing".to_owned()),
            ("/writing/three/", "markdown:writing".to_owned()),
            ("/writing/two/", "markdown:writing".to_owned()),
        ]
    );
    assert!(report.broken_links.is_empty(), "{:?}", report.broken_links);

    let first = read(t.path(), "_site/writing/index.html");
    assert!(first.contains(r#"<a href="/site/writing/essay/">Essay</a><a href="/site/writing/three/">Post 3</a><p>1/2 of 4</p>"#), "{first}");
    assert!(
        first.contains(r#"<a rel="next" href="/site/writing/page/2/">"#),
        "{first}"
    );
    let second = read(t.path(), "_site/writing/page/2/index.html");
    assert!(second.contains("Post 2") && second.contains("Post 1") && second.contains("2/2"));
    assert!(
        second.contains(r#"<a rel="prev" href="/site/writing/">"#),
        "{second}"
    );

    let essay = read(t.path(), "_site/writing/essay/index.html");
    for expected in [
        r#"<link rel="canonical" href="https://example.com/site/writing/essay/">"#,
        "<p>Adam, 1 min</p>",
        r##"<a href="#setup">Setup</a>"##,
        r#"<h2 id="setup">"#,
        r#"<img src="/site/writing/essay/chart.png" alt="Chart" />"#,
        "light-dark(",
        "<footer>Made with <strong>care</strong></footer>",
    ] {
        assert!(essay.contains(expected), "{expected}\n{essay}");
    }
    assert_eq!(read(t.path(), "_site/writing/essay/chart.png"), "png");

    let atom = read(t.path(), "_site/writing/atom.xml");
    assert!(atom.contains("<title>Writing</title>"), "{atom}");
    assert!(
        atom.contains("<id>https://example.com/site/writing/essay/</id>"),
        "{atom}"
    );
    assert!(
        atom.contains("src=&quot;https://example.com/site/writing/essay/chart.png&quot;"),
        "{atom}"
    );
    let first = report
        .targets
        .iter()
        .find(|t| t.canonical_path == "/writing/page/1/")
        .unwrap();
    assert_eq!(first.redirect.as_deref(), Some("/site/writing/"));
    assert!(read(t.path(), "_site/rss.xml").contains("<title>Post 3</title>"));
    let sitemap = read(t.path(), "_site/sitemap.xml");
    assert!(sitemap.contains("/site/writing/page/2/") && !sitemap.contains("atom.xml"));
}

#[tokio::test]
async fn collection_routes_serve_the_same_content_without_a_build() {
    let t = tempfile::tempdir().unwrap();
    let app = blog(
        t.path(),
        &[
            ("content/writing/one.md", &post(1)),
            (
                "content/writing/essay/index.md",
                "---\ntitle: Essay\nauthor: A\n---\n",
            ),
            ("content/writing/essay/chart.png", "png"),
        ],
    );
    app.get("/writing/").await.assert_ok();
    app.get("/writing/page/2").await.assert_status(404);
    app.get("/writing/page/1").await.assert_status(301);
    let file = app.get("/writing/essay/chart.png").await;
    file.assert_ok().assert_header("content-type", "image/png");
    app.get("/writing/essay/missing.png")
        .await
        .assert_status(404);
    let feed = app.get("/writing/atom.xml").await;
    feed.assert_ok()
        .assert_header("content-type", "application/atom+xml; charset=utf-8");
    assert!(feed.text().contains("Post 1"));
}

#[tokio::test]
async fn a_file_that_does_not_match_the_front_matter_type_fails_the_build() {
    let t = tempfile::tempdir().unwrap();
    let app = blog(
        t.path(),
        &[("content/writing/bad.md", "---\ntitle: Bad\n---\n")],
    );
    let error = BuildService
        .check(&app, &BuildOptions::default())
        .await
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("bad.md") && error.contains("missing field `author`"),
        "{error}"
    );
}

fn dev_site(base: &Path, env: &[(&str, &str)]) -> Application {
    let mut builder = Application::configure()
        .for_testing(base)
        .with_env("APP_URL", "https://example.com")
        .with_providers(|p| {
            p.add(RussetServiceProvider);
        })
        .with_config(|c, _| {
            c.section_mut::<RussetConfig>()
                .collection(MarkdownCollection::new("blog").index("/blog/", "russet::collection"));
        });
    for (key, value) in env {
        builder = builder.with_env(*key, *value);
    }
    builder.create()
}

fn write_post(base: &Path, name: &str, front_matter: &str) {
    let path = base.join("content/blog").join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, format!("---\n{front_matter}\n---\nBody\n")).unwrap();
}

#[tokio::test]
async fn in_debug_mode_the_server_reloads_content_and_pages() {
    let t = tempfile::tempdir().unwrap();
    write_post(t.path(), "one.md", "title: First");
    let app = dev_site(t.path(), &[("APP_DEBUG", "true")]);

    let page = app.get("/blog/").await;
    page.assert_ok();
    assert!(page.text().contains("First") && page.text().contains("/_static/version"));
    let version = app.get("/_static/version").await.text();
    assert_eq!(app.get("/_static/version").await.text(), version);

    write_post(t.path(), "one.md", "title: Changed");
    write_post(t.path(), "two.md", "title: Second");
    let page = app.get("/blog/").await.text();
    assert!(
        page.contains("Changed") && page.contains("Second"),
        "{page}"
    );
    assert_ne!(app.get("/_static/version").await.text(), version);

    write_post(t.path(), "bad.md", "date: 2020-01-01");
    app.get("/blog/").await.assert_status(500);
    fs::remove_file(t.path().join("content/blog/bad.md")).unwrap();
    app.get("/blog/").await.assert_ok();

    BuildService
        .build(&app, &BuildOptions::default())
        .await
        .unwrap();
    let built = read(t.path(), "_site/blog/index.html");
    assert!(
        !built.contains("_static"),
        "a build has no live reload: {built}"
    );
}

#[tokio::test]
async fn outside_debug_mode_the_content_is_read_once() {
    let t = tempfile::tempdir().unwrap();
    write_post(t.path(), "one.md", "title: First");
    let app = dev_site(t.path(), &[("APP_DEBUG", "false")]);
    let page = app.get("/blog/").await.text();
    assert!(
        page.contains("First") && !page.contains("_static"),
        "{page}"
    );
    app.get("/_static/version").await.assert_status(404);
    write_post(t.path(), "one.md", "title: Changed");
    assert!(app.get("/blog/").await.text().contains("First"));
}

#[tokio::test]
async fn russet_drafts_shows_drafts_in_the_server_only() {
    let t = tempfile::tempdir().unwrap();
    write_post(t.path(), "draft.md", "title: Draft\ndraft: true");
    let hidden = dev_site(t.path(), &[]);
    hidden.get("/blog/draft/").await.assert_status(404);
    let shown = dev_site(t.path(), &[("RUSSET_DRAFTS", "true")]);
    shown.get("/blog/draft/").await.assert_ok();
    let report = BuildService
        .build(&shown, &BuildOptions::default())
        .await
        .unwrap();
    assert!(
        report
            .targets
            .iter()
            .all(|t| t.canonical_path != "/blog/draft/")
    );
}

#[tokio::test]
async fn path_collections_serve_nested_pages_and_bundle_files() {
    let t = tempfile::tempdir().unwrap();
    for (path, content) in [
        (
            "content/docs/cli/install.md",
            "---\ntitle: Install\n---\nSee [the map](/docs/guides/map/).",
        ),
        (
            "content/docs/guides/map/index.md",
            "---\ntitle: Map\n---\n![Map](map.png)",
        ),
        ("content/docs/guides/map/map.png", "png"),
    ] {
        let path = t.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
    let app = Application::configure()
        .for_testing(t.path())
        .with_env("APP_URL", "https://example.com")
        .with_providers(|p| {
            p.add(RussetServiceProvider);
        })
        .with_config(|c, _| {
            c.section_mut::<RussetConfig>().collection(
                MarkdownCollection::new("docs")
                    .permalink("/docs/{path}/")
                    .index("/docs/", "russet::collection"),
            );
        })
        .create();
    app.get("/docs/cli/install/").await.assert_ok();
    app.get("/docs/cli/install").await.assert_ok();
    app.get("/docs/guides/map/map.png")
        .await
        .assert_ok()
        .assert_header("content-type", "image/png");
    app.get("/docs/guides/missing/").await.assert_status(404);
    app.get("/docs/").await.assert_ok();

    let report = BuildService
        .build(&app, &BuildOptions::default())
        .await
        .unwrap();
    let paths: Vec<_> = report
        .targets
        .iter()
        .map(|t| t.canonical_path.as_str())
        .collect();
    assert_eq!(
        paths,
        [
            "/docs/",
            "/docs/cli/install/",
            "/docs/guides/map/",
            "/docs/guides/map/map.png"
        ]
    );
    assert!(report.broken_links.is_empty(), "{:?}", report.broken_links);
    assert!(
        read(t.path(), "_site/docs/guides/map/index.html")
            .contains(r#"src="/docs/guides/map/map.png""#)
    );
}

#[tokio::test]
async fn links_to_files_relative_redirects_and_base_urls_resolve_like_a_browser() {
    let t = tempfile::tempdir().unwrap();
    for (path, content) in [
        ("public/LICENSE", "MIT"),
        ("public/manual/diagram.svg", "<svg/>"),
        ("public/files/My Photo.png", "png"),
    ] {
        let path = t.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
    let app = Application::configure()
        .for_testing(t.path())
        .with_env("APP_URL", "https://example.com")
        .with_providers(|p| {
            p.add(RussetServiceProvider);
        })
        .with_config(|c, _| {
            c.section_mut::<RussetConfig>()
                .route("/")
                .route("/about")
                .route("/section/old");
        })
        .with_routing(|r, _| {
            r.routes(|r| {
                r.get("/", || async {
                    Html::raw(r#"<a href="/LICENSE">License</a> <img src="/files/My%20Photo.png"> <img src="/files/Missing%20Photo.png">"#)
                });
                r.get("/about", || async {
                    Html::raw(r#"<head><base href="/manual/"></head><img src="diagram.svg">"#)
                });
                r.get("/section/old", || async {
                    ([(laravel::http::header::LOCATION, "new")], laravel::http::StatusCode::FOUND)
                });
            });
        })
        .create();
    let report = BuildService
        .build(&app, &BuildOptions::default())
        .await
        .unwrap();
    let home = read(t.path(), "_site/index.html");
    assert!(home.contains(r#"<a href="/LICENSE">"#), "{home}");
    let broken: Vec<_> = report
        .broken_links
        .iter()
        .map(|l| l.path.as_str())
        .collect();
    // The redirect target is not exported, so the report includes it.
    assert_eq!(broken, ["/files/Missing%20Photo.png", "/section/new/"]);
    assert!(
        read(t.path(), "_site/about/index.html").contains(r#"<img src="/manual/diagram.svg">"#)
    );
    let old = report
        .targets
        .iter()
        .find(|t| t.request_path == "/section/old")
        .unwrap();
    assert_eq!(old.redirect.as_deref(), Some("/section/new/"));
}

#[tokio::test]
async fn bundle_files_can_have_any_safe_name() {
    let t = tempfile::tempdir().unwrap();
    for (path, content) in [
        (
            "content/blog/trip/index.md",
            "---\ntitle: Trip\n---\n![Photo](My%20Photo@2x.png)",
        ),
        ("content/blog/trip/My Photo@2x.png", "png"),
    ] {
        let path = t.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
    let app = application(t.path(), &[], true);
    app.get("/blog/trip/My%20Photo%402x.png").await.assert_ok();
    let report = BuildService
        .build(&app, &BuildOptions::default())
        .await
        .unwrap();
    assert_eq!(read(t.path(), "_site/blog/trip/My Photo@2x.png"), "png");
    assert!(report.broken_links.is_empty(), "{:?}", report.broken_links);
    assert!(
        report
            .targets
            .iter()
            .any(|t| t.canonical_path == "/blog/trip/My%20Photo%402x.png")
    );
}

#[tokio::test]
async fn a_root_index_publishes_the_start_of_a_path_collection() {
    let t = tempfile::tempdir().unwrap();
    for (path, content) in [
        (
            "content/docs/index.md",
            "---\ntitle: Welcome\n---\nSee [install](/docs/install/).",
        ),
        ("content/docs/install.md", "---\ntitle: Install\n---\n"),
    ] {
        let path = t.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
    let app = Application::configure()
        .for_testing(t.path())
        .with_env("APP_URL", "https://example.com")
        .with_providers(|p| {
            p.add(RussetServiceProvider);
        })
        .with_config(|c, _| {
            c.section_mut::<RussetConfig>()
                .collection(MarkdownCollection::new("docs").permalink("/docs/{path}/"));
        })
        .create();
    assert!(app.get("/docs/").await.text().contains("Welcome"));
    let report = BuildService
        .build(&app, &BuildOptions::default())
        .await
        .unwrap();
    assert!(read(t.path(), "_site/docs/index.html").contains("Welcome"));
    assert!(report.broken_links.is_empty(), "{:?}", report.broken_links);
}

#[tokio::test]
async fn a_build_can_fail_on_broken_links_without_changing_the_output() {
    let t = tempfile::tempdir().unwrap();
    let app = site(t.path(), "https://example.com", |c| {
        c.route("/team");
    });
    BuildService
        .build(&app, &BuildOptions::default())
        .await
        .unwrap();
    let app = site(t.path(), "https://example.com", |c| {
        c.route("/about").fail_on_broken_links(true);
    });
    let error = BuildService
        .build(&app, &BuildOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(&error, BuildError::BrokenLinks(links) if links.iter().any(|l| l.path == "/about/#missing")),
        "{error}"
    );
    assert!(t.path().join("_site/team/index.html").exists());
    assert!(!t.path().join("_site/about").exists());
}

#[tokio::test]
async fn export_routes_publishes_every_route_without_parameters() {
    let t = tempfile::tempdir().unwrap();
    let app = site(t.path(), "https://example.com", |c| {
        c.export_routes(true).route("/about");
    });
    let report = BuildService
        .check(&app, &BuildOptions::default())
        .await
        .unwrap();
    let pages: Vec<_> = report
        .targets
        .iter()
        .map(|t| (t.canonical_path.as_str(), t.source.to_string()))
        .collect();
    assert_eq!(
        pages,
        [
            ("/", "registered".to_owned()),
            ("/about/", "route".to_owned()),
            ("/feed.json", "registered".to_owned()),
            ("/lonely/", "registered".to_owned()),
            ("/old/", "registered".to_owned()),
            ("/robots.txt", "registered".to_owned()),
            ("/team/", "registered".to_owned()),
        ]
    );
    let old = report
        .targets
        .iter()
        .find(|t| t.canonical_path == "/old/")
        .unwrap();
    assert_eq!(old.redirect.as_deref(), Some("/about/"));
}

#[tokio::test]
async fn export_routes_does_not_repeat_collection_pages() {
    let t = tempfile::tempdir().unwrap();
    write_post(t.path(), "one.md", "title: One");
    let app = Application::configure()
        .for_testing(t.path())
        .with_env("APP_URL", "https://example.com")
        .with_providers(|p| {
            p.add(RussetServiceProvider);
        })
        .with_config(|c, _| {
            c.section_mut::<RussetConfig>()
                .export_routes(true)
                .collection(
                    MarkdownCollection::new("blog")
                        .index("/blog/", "russet::collection")
                        .feed("/blog/rss.xml"),
                );
        })
        .create();
    let report = BuildService
        .check(&app, &BuildOptions::default())
        .await
        .unwrap();
    let pages: Vec<_> = report
        .targets
        .iter()
        .map(|t| t.canonical_path.as_str())
        .collect();
    assert_eq!(pages, ["/blog/", "/blog/one/", "/blog/rss.xml"]);
}

/// Writes `files` below `base`, with their directories.
fn write_files(base: &Path, files: &[(&str, &str)]) {
    for (path, content) in files {
        let path = base.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
}

/// An application with one `{path}` collection at `/docs/`.
fn docs(base: &Path, export_routes: bool) -> Application {
    Application::configure()
        .for_testing(base)
        .with_env("APP_URL", "https://example.com")
        .with_providers(|p| {
            p.add(RussetServiceProvider);
        })
        .with_config(move |c, _| {
            c.section_mut::<RussetConfig>()
                .export_routes(export_routes)
                .collection(MarkdownCollection::new("docs").permalink("/docs/{path}/"));
        })
        .create()
}

#[tokio::test]
async fn export_routes_publishes_reserved_characters_and_fails_on_an_unsafe_route() {
    let t = tempfile::tempdir().unwrap();
    let with_route = |path: &'static str| {
        Application::configure()
            .for_testing(t.path())
            .with_env("APP_URL", "https://example.com")
            .with_providers(|p| {
                p.add(RussetServiceProvider);
            })
            .with_config(|c, _| {
                c.section_mut::<RussetConfig>().export_routes(true);
            })
            .with_routing(move |r, _| {
                r.routes(move |r| {
                    r.get(path, || async { Html::raw("<h1>Profile</h1>") });
                });
            })
            .create()
    };
    let app = with_route("/@adam");
    let report = BuildService
        .build(&app, &BuildOptions::default())
        .await
        .unwrap();
    assert!(
        report.targets.iter().any(|t| t.canonical_path == "/@adam/"),
        "{:?}",
        report.targets
    );
    assert!(read(t.path(), "_site/@adam/index.html").contains("Profile"));

    // A route that the build cannot publish fails the check, and names the route.
    let app = with_route("/a\"b");
    let error = BuildService
        .check(&app, &BuildOptions::default())
        .await
        .unwrap_err();
    assert!(error.to_string().contains("/a\"b"), "{error}");
}

#[tokio::test]
async fn the_root_entry_of_a_path_collection_publishes_its_files() {
    let t = tempfile::tempdir().unwrap();
    write_files(
        t.path(),
        &[
            (
                "content/docs/index.md",
                "---\ntitle: Welcome\n---\n![Diagram](diagram.png)",
            ),
            ("content/docs/diagram.png", "png"),
        ],
    );
    let app = docs(t.path(), false);
    app.get("/docs/diagram.png")
        .await
        .assert_ok()
        .assert_header("content-type", "image/png");
    let report = BuildService
        .build(&app, &BuildOptions::default())
        .await
        .unwrap();
    assert_eq!(read(t.path(), "_site/docs/diagram.png"), "png");
    assert!(report.broken_links.is_empty(), "{:?}", report.broken_links);
}

#[tokio::test]
async fn a_draft_root_entry_is_left_out_with_export_routes() {
    let t = tempfile::tempdir().unwrap();
    write_files(
        t.path(),
        &[
            (
                "content/docs/index.md",
                "---\ntitle: Welcome\ndraft: true\n---\n",
            ),
            ("content/docs/install.md", "---\ntitle: Install\n---\n"),
        ],
    );
    let report = BuildService
        .build(&docs(t.path(), true), &BuildOptions::default())
        .await
        .unwrap();
    let pages: Vec<_> = report
        .targets
        .iter()
        .map(|t| t.canonical_path.as_str())
        .collect();
    assert_eq!(pages, ["/docs/install/"]);
    let drafts = BuildOptions::default().with_drafts(true);
    let report = BuildService
        .check(&docs(t.path(), true), &drafts)
        .await
        .unwrap();
    assert!(report.targets.iter().any(|t| t.canonical_path == "/docs/"));
}

#[tokio::test]
async fn files_without_an_extension_stay_files_in_bundles_crawls_and_feeds() {
    let t = tempfile::tempdir().unwrap();
    write_files(
        t.path(),
        &[
            ("public/LICENSE", "MIT"),
            (
                "content/blog/tools/index.md",
                "+++\ntitle = \"Tools\"\ndate = 2020-01-01\n+++\nSee [the Makefile](Makefile) and [the license](/LICENSE).",
            ),
            ("content/blog/tools/Makefile", "all:"),
        ],
    );
    let app = Application::configure()
        .for_testing(t.path())
        .with_env("APP_URL", "https://example.com")
        .with_providers(|p| {
            p.add(RussetServiceProvider);
        })
        .with_config(|c, _| {
            c.section_mut::<RussetConfig>().crawl(true).collection(
                MarkdownCollection::new("blog")
                    .index("/blog/", "russet::collection")
                    .feed("/rss.xml"),
            );
        })
        .create();
    let report = BuildService
        .build(&app, &BuildOptions::default())
        .await
        .unwrap();
    assert!(report.broken_links.is_empty(), "{:?}", report.broken_links);
    assert_eq!(read(t.path(), "_site/blog/tools/Makefile"), "all:");
    assert_eq!(read(t.path(), "_site/LICENSE"), "MIT");
    let page = read(t.path(), "_site/blog/tools/index.html");
    assert!(page.contains(r#"href="/blog/tools/Makefile""#), "{page}");
    assert!(page.contains(r#"href="/LICENSE""#), "{page}");
    let feed = read(t.path(), "_site/rss.xml");
    assert!(feed.contains("https://example.com/LICENSE&quot;"), "{feed}");
    assert!(
        feed.contains("https://example.com/blog/tools/Makefile&quot;"),
        "{feed}"
    );
}

#[tokio::test]
async fn an_atom_feed_names_the_site_as_its_author() {
    let t = tempfile::tempdir().unwrap();
    write_post(t.path(), "one.md", "title: One\ndate: 2020-01-01");
    let app = Application::configure()
        .for_testing(t.path())
        .with_env("APP_URL", "https://example.com")
        .with_env("APP_NAME", "Adam")
        .with_providers(|p| {
            p.add(RussetServiceProvider);
        })
        .with_config(|c, _| {
            c.section_mut::<RussetConfig>().collection(
                MarkdownCollection::new("blog")
                    .feed(Feed::atom("/blog/atom.xml").title("Adam - Writing"))
                    .feed(Feed::atom("/team.xml").author("The team")),
            );
        })
        .create();
    let blog = app.get("/blog/atom.xml").await.text();
    assert!(blog.contains("<title>Adam - Writing</title>"), "{blog}");
    assert!(
        blog.contains("<author><name>Adam</name></author>"),
        "{blog}"
    );
    let team = app.get("/team.xml").await.text();
    assert!(
        team.contains("<author><name>The team</name></author>"),
        "{team}"
    );
}

#[tokio::test]
async fn export_routes_keeps_an_application_route_at_the_root_of_a_path_collection() {
    let t = tempfile::tempdir().unwrap();
    write_files(
        t.path(),
        &[("content/docs/install.md", "---\ntitle: Install\n---\n")],
    );
    let app = Application::configure()
        .for_testing(t.path())
        .with_env("APP_URL", "https://example.com")
        .with_providers(|p| {
            p.add(RussetServiceProvider);
        })
        .with_config(|c, _| {
            c.section_mut::<RussetConfig>()
                .export_routes(true)
                .collection(MarkdownCollection::new("docs").permalink("/docs/{path}/"));
        })
        .with_routing(|r, _| {
            r.routes(|r| {
                r.permanent_redirect("/docs/", "/docs/install/");
            });
        })
        .create();
    let report = BuildService
        .check(&app, &BuildOptions::default())
        .await
        .unwrap();
    let docs = report
        .targets
        .iter()
        .find(|t| t.canonical_path == "/docs/")
        .expect("the redirect at /docs/ is exported");
    assert_eq!(docs.redirect.as_deref(), Some("/docs/install/"));
}

/// A blog with tags, and categories at `/topics/` with their own views.
fn tagged_blog(base: &Path, per_page: usize) -> Application {
    write_files(
        base,
        &[
            (
                "resources/views/topics.html",
                "{% for term in terms %}<a href=\"{{ term.permalink }}\">{{ term.name }} ({{ term.count }})</a>{% endfor %}",
            ),
            (
                "resources/views/tagged-post.html",
                "{% for tag in page.terms.tags %}<a href=\"{{ tag.permalink }}\">{{ tag.name }}</a>{% endfor %}",
            ),
            (
                "resources/views/topic.html",
                "<h1>{{ taxonomy }}: {{ term.name }}</h1>{% for post in posts %}<a href=\"{{ post.permalink }}\">{{ post.title }}</a>{% endfor %}",
            ),
        ],
    );
    Application::configure()
        .for_testing(base)
        .with_env("APP_URL", "https://example.com")
        .with_providers(|p| {
            p.add(RussetServiceProvider);
        })
        .with_config(move |c, _| {
            c.section_mut::<RussetConfig>().collection(
                MarkdownCollection::new("blog")
                    .template("tagged-post")
                    .index("/blog/", "russet::collection")
                    .paginate(per_page)
                    .taxonomy("tags")
                    .taxonomy(
                        Taxonomy::new("categories")
                            .path("/topics/")
                            .views("topics", "topic"),
                    ),
            );
        })
        .create()
}

#[tokio::test]
async fn taxonomies_publish_a_list_of_terms_and_a_page_for_each_term() {
    let t = tempfile::tempdir().unwrap();
    write_post(
        t.path(),
        "one.md",
        "title: One\ndate: 2020-01-01\ntags: [Rust, Laravel Rust]\ncategories: [Notes]",
    );
    write_post(
        t.path(),
        "two.md",
        "title: Two\ndate: 2020-01-02\ntags: [Rust, Café]",
    );
    write_post(
        t.path(),
        "draft.md",
        "title: Draft\ndate: 2020-01-03\ndraft: true\ntags: [Secret]",
    );
    let app = tagged_blog(t.path(), 1);

    // The server serves the same pages.
    let tags = app.get("/tags/").await.assert_ok().text();
    assert!(
        tags.contains("Laravel Rust") && tags.contains("Rust"),
        "{tags}"
    );
    assert!(!tags.contains("Secret"), "{tags}");
    let rust = app.get("/tags/rust/").await.assert_ok().text();
    assert!(rust.contains("Two") && !rust.contains(">One<"), "{rust}");
    let topics = app.get("/topics/").await.assert_ok().text();
    assert!(
        topics.contains(r#"<a href="/topics/notes/">Notes (1)</a>"#),
        "{topics}"
    );
    let notes = app.get("/topics/notes/").await.assert_ok().text();
    assert!(notes.contains("<h1>categories: Notes</h1>"), "{notes}");
    app.get("/tags/secret/").await.assert_status(404);
    let one = app.get("/blog/one/").await.assert_ok().text();
    assert!(
        one.contains(
            r#"<a href="/tags/rust/">Rust</a><a href="/tags/laravel-rust/">Laravel Rust</a>"#
        ),
        "{one}"
    );
    app.get("/tags/missing/").await.assert_status(404);

    let report = BuildService
        .build(&app, &BuildOptions::default())
        .await
        .unwrap();
    assert!(report.broken_links.is_empty(), "{:?}", report.broken_links);
    let pages: Vec<_> = report
        .targets
        .iter()
        .filter(|t| t.source.to_string().starts_with("taxonomy"))
        .map(|t| (t.canonical_path.as_str(), t.redirect.as_deref()))
        .collect();
    assert_eq!(
        pages,
        [
            ("/tags/", None),
            ("/tags/caf%C3%A9/", None),
            ("/tags/caf%C3%A9/page/1/", Some("/tags/caf%C3%A9/")),
            ("/tags/laravel-rust/", None),
            ("/tags/laravel-rust/page/1/", Some("/tags/laravel-rust/")),
            ("/tags/rust/", None),
            ("/tags/rust/page/1/", Some("/tags/rust/")),
            ("/tags/rust/page/2/", None),
            ("/topics/", None),
            ("/topics/notes/", None),
            ("/topics/notes/page/1/", Some("/topics/notes/")),
        ]
    );
    assert!(read(t.path(), "_site/tags/rust/page/2/index.html").contains("One"));
    assert!(read(t.path(), "_site/tags/café/index.html").contains("Two"));
    assert!(read(t.path(), "_site/sitemap.xml").contains("https://example.com/tags/rust/"));
}

#[tokio::test]
async fn a_taxonomy_field_that_is_not_a_list_of_strings_fails_the_build() {
    let t = tempfile::tempdir().unwrap();
    write_post(t.path(), "one.md", "title: One\ncategories: Notes");
    let error = BuildService
        .check(&tagged_blog(t.path(), 10), &BuildOptions::default())
        .await
        .unwrap_err();
    let message = error.to_string();
    assert!(
        message.contains("one.md") && message.contains("categories"),
        "{message}"
    );
}

#[tokio::test]
async fn two_spellings_of_one_term_fail_the_build() {
    let t = tempfile::tempdir().unwrap();
    write_post(t.path(), "one.md", "title: One\ntags: [Rust]");
    write_post(t.path(), "two.md", "title: Two\ntags: [rust]");
    let error = BuildService
        .check(&tagged_blog(t.path(), 10), &BuildOptions::default())
        .await
        .unwrap_err();
    let message = error.to_string();
    assert!(
        message.contains("\"Rust\"")
            && message.contains("\"rust\"")
            && message.contains("/tags/rust/"),
        "{message}"
    );
}
