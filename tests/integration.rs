use laravel::{Application, prelude::*, view::Html};
use laravel_static::{
    BuildOptions, BuildService, ContentRepository, MarkdownCollection, StaticSiteConfig,
    StaticSiteServiceProvider,
};
use std::{fs, path::Path};
fn application(base: &Path, routes: &[&str], blog: bool) -> Application {
    let routes = routes.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    Application::configure()
        .for_testing(base)
        .with_env("APP_URL", "https://example.com")
        .with_providers(|p| {
            p.add(StaticSiteServiceProvider);
        })
        .with_config(move |c, _| {
            let c = c.section_mut::<StaticSiteConfig>();
            for route in routes {
                c.route(route);
            }
            if blog {
                c.collection(
                    MarkdownCollection::new("blog")
                        .index("/blog/", "static::collection")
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
    assert_eq!(report.targets.len(), 4);
    let root = base.join("_site");
    assert!(
        fs::read_to_string(root.join("index.html"))
            .unwrap()
            .contains("Home")
    );
    assert!(
        fs::read_to_string(root.join("blog/hello/index.html"))
            .unwrap()
            .contains("<h1>Markdown</h1>")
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
impl laravel_static::RouteProvider for Projects {
    async fn paths(&self, _: &Application) -> laravel_static::Result<Vec<String>> {
        Ok(vec!["/projects/rust".into()])
    }
}
struct AdditionalFile;
impl laravel_static::BuildTask for AdditionalFile {
    fn name(&self) -> &str {
        "additional-file"
    }
    fn stage(&self) -> laravel_static::BuildStage {
        laravel_static::BuildStage::BeforePublish
    }
    fn run(&self, context: &laravel_static::BuildContext<'_>) -> laravel_static::Result<()> {
        fs::write(context.staging.join("extra.txt"), "extra")?;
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
            p.add(StaticSiteServiceProvider);
        })
        .with_config(|c, _| {
            c.section_mut::<StaticSiteConfig>()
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
            p.add(StaticSiteServiceProvider);
        })
        .with_config(|c, _| {
            let c = c.section_mut::<StaticSiteConfig>();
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
            p.add(StaticSiteServiceProvider);
        })
        .with_config(|c, _| {
            let c = c.section_mut::<StaticSiteConfig>();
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
    let app = application(t.path(), &["/"], false);
    let lock = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(t.path().join(".laravel-static-_site.lock"))
        .unwrap();
    fs2::FileExt::lock_exclusive(&lock).unwrap();
    let result = BuildService.build(&app, &BuildOptions::default()).await;
    assert!(result.unwrap_err().to_string().contains("another build"));
    drop(lock);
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
    assert!(!t.path().join("_site").exists());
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

fn site(base: &Path, url: &str, configure: fn(&mut StaticSiteConfig)) -> Application {
    Application::configure()
        .for_testing(base)
        .with_env("APP_URL", url)
        .with_providers(|p| {
            p.add(StaticSiteServiceProvider);
        })
        .with_config(move |c, _| configure(c.section_mut::<StaticSiteConfig>()))
        .with_routing(|r, _| {
            r.routes(|r| {
                r.get("/", || async {
                    Html::raw(
                        r#"<link rel="stylesheet" href="/css/site.css"><a href="/about">About</a> <a href="/old">Old</a> <a href="https://laravel.com/docs">External</a> <a href="/files/guide.pdf">Guide</a>"#,
                    )
                });
                r.get("/about", || async {
                    Html::raw(r#"<a href="/">Home</a> <a href="team">Team</a> <a href="/about?tab=2#top">Tab</a>"#)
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
    assert!(read(t.path(), "_site/.laravel-static-manifest.json").contains(r#""redirect""#));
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
            ("/team/", "/about/")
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
    assert!(report.broken_links.is_empty(), "{:?}", report.broken_links);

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
