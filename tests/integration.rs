use laravel::{Application, prelude::*, view::Html};
use laravel_static::{
    BuildOptions, BuildService, ContentRepository, MarkdownCollection, StaticSiteConfig,
    StaticSiteServiceProvider, output_path,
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
    assert_eq!(report.pages, 4);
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
        .build(&draft_app, &BuildOptions { drafts: true })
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
#[test]
fn url_paths() {
    assert_eq!(output_path("/").unwrap().1, Path::new("index.html"));
    assert_eq!(
        output_path("/about/").unwrap().1,
        Path::new("about/index.html")
    );
    assert_eq!(output_path("/404.html").unwrap().1, Path::new("404.html"));
    for path in [
        "/../x",
        "/foo/%2e%2e",
        "//example.com",
        "/foo?x=1",
        "/foo\\bar",
    ] {
        assert!(output_path(path).is_err(), "{path}");
    }
}

#[tokio::test]
async fn unacceptable_responses_fail_with_context() {
    let t = tempfile::tempdir().unwrap();
    for (path, expected) in [
        ("/missing", "404"),
        ("/redirect", "302"),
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
#[test]
fn front_matter_drafts_and_markdown() {
    let t = tempfile::tempdir().unwrap();
    let dir = t.path().join("content/blog");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("hello.md"), "---\ntitle: Hello\ndate: 2020-01-01\ntags: [rust]\ncustom: yes\n---\n**Bold** <script>bad</script> [link](javascript:alert(1))").unwrap();
    fs::write(
        dir.join("future.md"),
        "+++\ntitle = \"Future\"\ndate = 2999-01-01\n+++\nLater",
    )
    .unwrap();
    fs::write(dir.join("_index.md"), "ignored").unwrap();
    let mut c = StaticSiteConfig::default();
    c.collection(MarkdownCollection::new("blog"));
    let repo = ContentRepository::discover(t.path(), &c, "/prefix", false).unwrap();
    assert_eq!(repo.all().len(), 1);
    let entry = repo.find("blog", "hello").unwrap();
    assert_eq!(entry.permalink, "/prefix/blog/hello/");
    assert!(entry.metadata.contains_key("custom"));
    assert!(entry.body_html.contains("<strong>Bold</strong>"));
    assert!(!entry.body_html.contains("<script>"));
    assert!(!entry.body_html.contains("href=\"javascript:"));
    assert_eq!(repo.tagged("blog", "rust").len(), 1);
    assert_eq!(
        ContentRepository::discover(t.path(), &c, "", true)
            .unwrap()
            .all()
            .len(),
        2
    );
    fs::write(dir.join("bad.md"), "---\ndate: 2020-01-01\n---\nNo title").unwrap();
    assert!(
        ContentRepository::discover(t.path(), &c, "", false)
            .unwrap_err()
            .to_string()
            .contains("bad.md")
    );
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
    assert_eq!(report.pages, 1);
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
