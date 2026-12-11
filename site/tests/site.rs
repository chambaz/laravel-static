use laravel::testing::MakesHttpRequests;

/// The site at a deployment prefix, such as `https://example.com/project`.
fn site_below(url: &str) -> laravel::Application {
    app::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_env("APP_URL", url)
        .create()
}

#[tokio::test]
async fn text_files_link_to_the_full_site_url() {
    let app = site_below("https://example.com/project");
    let llms = app.get("/llms.txt").await.assert_ok().text();
    assert!(
        llms.contains("(https://example.com/project/docs/installation/)"),
        "{llms}"
    );
    assert!(
        llms.contains("(https://example.com/project/llms-full.txt)"),
        "{llms}"
    );
    let robots = app.get("/robots.txt").await.assert_ok().text();
    assert!(
        robots.contains("Sitemap: https://example.com/project/sitemap.xml"),
        "{robots}"
    );
}
