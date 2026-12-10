use crate::{ContentRepository, Result, StaticSiteConfig, err};
use axum::{
    body::{Body, to_bytes},
    extract::ConnectInfo,
    http::{Request, StatusCode, header},
};
use fs2::FileExt;
use laravel::Application;
use serde::Serialize;
use std::{
    collections::BTreeMap,
    fs,
    net::SocketAddr,
    path::{Component, Path, PathBuf},
};
use tower::ServiceExt;
use url::Url;
use walkdir::WalkDir;

#[derive(Debug, Clone, Default)]
pub struct BuildOptions {
    pub drafts: bool,
}
#[derive(Debug, Clone, Serialize)]
pub struct ExportTarget {
    pub request_path: String,
    pub canonical_path: String,
    pub output_path: PathBuf,
    pub source: String,
}
#[derive(Debug, Clone, Serialize)]
pub struct BuildReport {
    pub pages: usize,
    pub assets: usize,
    pub collections: usize,
    pub elapsed_ms: u128,
    pub output: PathBuf,
}
#[async_trait::async_trait]
pub trait RouteProvider: Send + Sync {
    async fn paths(&self, app: &Application) -> Result<Vec<String>>;
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildStage {
    BeforeRender,
    AfterRender,
    BeforePublish,
}
pub trait BuildTask: Send + Sync {
    fn name(&self) -> &str;
    fn stage(&self) -> BuildStage;
    fn run(&self, context: &BuildContext<'_>) -> Result<()>;
}
pub struct BuildContext<'a> {
    pub config: &'a StaticSiteConfig,
    pub content: &'a ContentRepository,
    pub plan: &'a [ExportTarget],
    pub staging: &'a Path,
}
#[derive(Default)]
pub struct BuildService;
const MANIFEST: &str = ".laravel-static-manifest.json";

pub(crate) fn site_url(app: &Application) -> Result<Url> {
    let mut url =
        Url::parse(&app.config().app.url).map_err(|e| err(format!("invalid APP_URL: {e}")))?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || url.query().is_some()
        || url.fragment().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(err(
            "APP_URL must be an absolute HTTP(S) site URL without credentials, query or fragment",
        ));
    }
    let path = format!("{}/", url.path().trim_end_matches('/'));
    url.set_path(&path);
    Ok(url)
}
pub(crate) fn prefix(url: &Url) -> &str {
    url.path().trim_end_matches('/')
}
pub(crate) fn valid_path(path: &str) -> Result<()> {
    if !path.starts_with('/')
        || path.starts_with("//")
        || path.contains("//")
        || path.contains(['?', '#', '%', '\\', '{', '}'])
        || path.trim_matches('/').split('/').any(|s| {
            s == "."
                || s == ".."
                || (!s.is_empty()
                    && !s
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.')))
        })
    {
        return Err(err(format!("invalid export path: {path}")));
    }
    Ok(())
}
pub fn output_path(path: &str) -> Result<(String, PathBuf)> {
    valid_path(path)?;
    if path == "/" {
        return Ok(("/".into(), "index.html".into()));
    }
    let trimmed = path.trim_matches('/');
    if trimmed.ends_with(".html") && !path.ends_with('/') {
        return Ok((format!("/{trimmed}"), trimmed.into()));
    }
    Ok((
        format!("/{trimmed}/"),
        PathBuf::from(trimmed).join("index.html"),
    ))
}
fn relative(path: &Path) -> Result<()> {
    if path.as_os_str().is_empty()
        || path
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
    {
        return Err(err(format!(
            "expected safe relative path: {}",
            path.display()
        )));
    }
    Ok(())
}
pub(crate) fn config_validate(c: &StaticSiteConfig) -> Result<()> {
    if c.invalid_expansion {
        return Err(err("invalid routes_from pattern or slug"));
    }
    relative(&c.output)?;
    if c.output.components().next().is_some_and(|p| {
        matches!(
            p.as_os_str().to_str(),
            Some(
                "src"
                    | "resources"
                    | "target"
                    | ".git"
                    | ".env"
                    | "storage"
                    | "config"
                    | "content"
                    | "public"
            )
        )
    }) {
        return Err(err("output must not replace an application directory"));
    }
    let mut names = std::collections::BTreeSet::new();
    for collection in &c.collections {
        relative(&collection.directory)?;
        if !crate::content::valid_slug(&collection.name) || !names.insert(&collection.name) {
            return Err(err(format!(
                "invalid or duplicate collection {}",
                collection.name
            )));
        }
        if collection.permalink.matches("{slug}").count() != 1
            || !collection
                .permalink
                .split('/')
                .any(|segment| segment == "{slug}")
        {
            return Err(err("collection permalink requires exactly one {slug}"));
        }
        valid_path(&collection.permalink.replace("{slug}", "example"))?;
        if let Some((path, _)) = &collection.index {
            valid_path(path)?;
        }
        if let Some(path) = &collection.feed {
            valid_path(path)?;
            if !path.ends_with(".xml") {
                return Err(err("feed path must end in .xml"));
            }
        }
    }
    for asset in &c.assets {
        relative(asset)?;
        if asset.components().any(|p| {
            matches!(
                p.as_os_str().to_str(),
                Some("src" | "storage" | ".git" | ".env" | "target")
            )
        }) {
            return Err(err("asset root must be a public directory"));
        }
    }
    for p in c
        .assets
        .iter()
        .chain(c.collections.iter().map(|c| &c.directory))
    {
        if p.starts_with(&c.output) || c.output.starts_with(p) {
            return Err(err("output overlaps source directory"));
        }
    }
    Ok(())
}
fn insert_path(paths: &mut BTreeMap<PathBuf, String>, path: PathBuf, source: String) -> Result<()> {
    relative(&path)?;
    let key = PathBuf::from(path.to_string_lossy().to_ascii_lowercase());
    if let Some((p, s)) = paths
        .iter()
        .find(|(p, _)| p.starts_with(&key) || key.starts_with(p))
    {
        return Err(err(format!(
            "output collision: {} ({source}) with {} ({s})",
            path.display(),
            p.display()
        )));
    }
    paths.insert(key, source);
    Ok(())
}
fn no_symlink(base: &Path, path: &Path) -> Result<()> {
    let mut current = base.to_owned();
    for item in path.components() {
        current.push(item);
        if fs::symlink_metadata(&current).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(err(format!("symlink not allowed: {}", current.display())));
        }
    }
    Ok(())
}
type Assets = Vec<(PathBuf, PathBuf)>;
struct Plan {
    targets: Vec<ExportTarget>,
    content: ContentRepository,
    assets: Assets,
    url: Url,
    output: PathBuf,
}
impl BuildService {
    async fn plan(&self, app: &Application, options: &BuildOptions) -> Result<Plan> {
        app.boot().await.map_err(|e| err(e.to_string()))?;
        let c = app.config().section::<StaticSiteConfig>();
        config_validate(c)?;
        let base = &app.config().app.base_path;
        let url = site_url(app)?;
        let output_rel = if options.drafts {
            let mut p = c.output.clone();
            let name = format!("{}-drafts", p.file_name().unwrap().to_string_lossy());
            p.set_file_name(name);
            p
        } else {
            c.output.clone()
        };
        for p in c
            .assets
            .iter()
            .chain(c.collections.iter().map(|c| &c.directory))
        {
            if p.starts_with(&output_rel) || output_rel.starts_with(p) {
                return Err(err("output overlaps source directory"));
            }
            no_symlink(base, p)?;
        }
        no_symlink(base, &output_rel)?;
        let content = ContentRepository::discover(base, c, prefix(&url), options.drafts)?;
        let mut candidates: Vec<(String, String)> = c
            .routes
            .iter()
            .map(|p| (p.clone(), "route".into()))
            .collect();
        app.scope(async || {
            crate::provider::with_snapshot(content.clone(), async {
                for provider in &c.providers {
                    for route in provider.paths(app).await? {
                        candidates.push((route, "programmatic".into()));
                    }
                }
                Ok::<(), crate::BuildError>(())
            })
            .await
        })
        .await?;
        for collection in &c.collections {
            if let Some((path, _)) = &collection.index {
                candidates.push((path.clone(), format!("collection:{}", collection.name)));
            }
            for entry in content.entries(&collection.name) {
                candidates.push((
                    collection.permalink.replace("{slug}", &entry.slug),
                    format!("markdown:{}", collection.name),
                ));
            }
        }
        let mut paths = BTreeMap::new();
        let mut targets = vec![];
        for (request_path, source) in candidates {
            let (canonical_path, output_path) = output_path(&request_path)?;
            let request_path = if request_path == "/" {
                request_path
            } else {
                request_path.trim_end_matches('/').to_owned()
            };
            insert_path(
                &mut paths,
                output_path.clone(),
                format!("{request_path} ({source})"),
            )?;
            targets.push(ExportTarget {
                request_path,
                canonical_path,
                output_path,
                source,
            });
        }
        targets.sort_by(|a, b| a.canonical_path.cmp(&b.canonical_path));
        insert_path(&mut paths, MANIFEST.into(), "manifest".into())?;
        if c.sitemap {
            insert_path(&mut paths, "sitemap.xml".into(), "sitemap".into())?;
        }
        for collection in &c.collections {
            if let Some(feed) = &collection.feed {
                insert_path(
                    &mut paths,
                    feed.trim_start_matches('/').into(),
                    "RSS".into(),
                )?;
            }
        }
        let mut assets = vec![];
        for dir in &c.assets {
            let root = base.join(dir);
            if !root.exists() {
                continue;
            }
            for entry in WalkDir::new(&root).sort_by_file_name() {
                let entry = entry.map_err(|e| err(e.to_string()))?;
                if entry.file_type().is_symlink() {
                    return Err(err(format!(
                        "symlink in assets: {}",
                        entry.path().display()
                    )));
                }
                if !entry.file_type().is_file() {
                    continue;
                }
                let rel = entry.path().strip_prefix(&root).unwrap().to_owned();
                if rel.components().any(|c| {
                    c.as_os_str().to_string_lossy().starts_with(".")
                        && c.as_os_str() != ".well-known"
                        && c.as_os_str() != ".vite"
                }) {
                    return Err(err(format!("hidden asset not allowed: {}", rel.display())));
                }
                insert_path(&mut paths, rel.clone(), format!("asset {}", rel.display()))?;
                assets.push((entry.path().to_owned(), rel));
            }
        }
        Ok(Plan {
            targets,
            content,
            assets,
            url,
            output: base.join(output_rel),
        })
    }
    pub async fn check(
        &self,
        app: &Application,
        options: &BuildOptions,
    ) -> Result<Vec<ExportTarget>> {
        Ok(self.plan(app, options).await?.targets)
    }
    pub async fn build(&self, app: &Application, options: &BuildOptions) -> Result<BuildReport> {
        let started = std::time::Instant::now();
        let plan = self.plan(app, options).await?;
        let c = app.config().section::<StaticSiteConfig>();
        let parent = plan
            .output
            .parent()
            .ok_or_else(|| err("output has no parent"))?;
        fs::create_dir_all(parent)?;
        let lock_name = format!(
            ".laravel-static-{}.lock",
            plan.output.file_name().unwrap().to_string_lossy()
        );
        let lock_path = parent.join(lock_name);
        if fs::symlink_metadata(&lock_path).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(err("unsafe lock symlink"));
        }
        let lock = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(lock_path)?;
        lock.try_lock_exclusive()
            .map_err(|e| err(format!("another build may be running: {e}")))?;
        verify_managed(&plan.output)?;
        let stage = tempfile::Builder::new()
            .prefix(".laravel-static-staging-")
            .tempdir_in(parent)?;
        let context = BuildContext {
            config: c,
            content: &plan.content,
            plan: &plan.targets,
            staging: stage.path(),
        };
        run_tasks(c, BuildStage::BeforeRender, &context)?;
        // Task-local snapshot is shared by built-in content handlers during in-process requests.
        crate::provider::with_snapshot(plan.content.clone(), async {
            for target in &plan.targets {
                let html = export(app, &plan.url, &target.request_path, c).await?;
                write_new(stage.path(), &target.output_path, html.as_bytes())?;
            }
            Ok::<(), crate::BuildError>(())
        })
        .await?;
        run_tasks(c, BuildStage::AfterRender, &context)?;
        for (source, dest) in &plan.assets {
            write_new(stage.path(), dest, &fs::read(source)?)?;
        }
        if c.sitemap {
            write_new(
                stage.path(),
                Path::new("sitemap.xml"),
                sitemap(&plan).as_bytes(),
            )?;
        }
        for collection in &c.collections {
            if let Some(feed) = &collection.feed {
                write_new(
                    stage.path(),
                    Path::new(feed.trim_start_matches('/')),
                    rss(&plan, collection).as_bytes(),
                )?;
            }
        }
        run_tasks(c, BuildStage::BeforePublish, &context)?;
        let manifest = serde_json::json!({"schema_version":1,"generator":"laravel-static","version":env!("CARGO_PKG_VERSION"),"site_url":plan.url.as_str(),"pages":plan.targets});
        write_new(
            stage.path(),
            Path::new(MANIFEST),
            serde_json::to_string_pretty(&manifest)
                .map_err(|e| err(e.to_string()))?
                .as_bytes(),
        )?;
        publish(stage, &plan.output)?;
        Ok(BuildReport {
            pages: plan.targets.len(),
            assets: plan.assets.len(),
            collections: c.collections.len(),
            elapsed_ms: started.elapsed().as_millis(),
            output: plan.output,
        })
    }
}
fn run_tasks(c: &StaticSiteConfig, stage: BuildStage, context: &BuildContext<'_>) -> Result<()> {
    for task in &c.tasks {
        if task.stage() == stage {
            task.run(context)
                .map_err(|e| err(format!("task {}: {e}", task.name())))?;
        }
    }
    Ok(())
}
async fn export(app: &Application, url: &Url, path: &str, c: &StaticSiteConfig) -> Result<String> {
    let origin = url.origin().ascii_serialization();
    let uri = format!("{origin}{path}");
    let request = Request::builder()
        .method("GET")
        .uri(uri)
        .header(header::ACCEPT, "text/html")
        .header(
            header::HOST,
            &url[url::Position::BeforeHost..url::Position::AfterPort],
        )
        .extension(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 0))))
        .body(Body::empty())
        .map_err(|e| err(e.to_string()))?;
    let result = tokio::time::timeout(c.timeout, async {
        let response = app
            .clone()
            .into_router()
            .oneshot(request)
            .await
            .unwrap_or_else(|never| match never {});
        if response.status() != StatusCode::OK {
            return Err(err(format!("HTTP {}", response.status())));
        }
        let content_type = response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if !content_type
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .eq_ignore_ascii_case("text/html")
        {
            return Err(err(format!("expected text/html, received {content_type}")));
        }
        let body = to_bytes(response.into_body(), c.max_body)
            .await
            .map_err(|e| err(format!("response body: {e}")))?;
        String::from_utf8(body.to_vec()).map_err(|e| err(format!("invalid UTF-8: {e}")))
    })
    .await
    .map_err(|_| err(format!("{path}: request timeout")))?;
    result.map_err(|e| err(format!("render {path}: {e}")))
}
fn write_new(root: &Path, path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    relative(path)?;
    no_symlink(root, path)?;
    let dest = root.join(path);
    fs::create_dir_all(dest.parent().unwrap())?;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&dest)
        .map_err(|e| err(format!("{}: {e}", path.display())))?;
    file.write_all(bytes)?;
    Ok(())
}
fn verify_managed(output: &Path) -> Result<()> {
    if !output.exists() {
        return Ok(());
    }
    if !output.is_dir() {
        return Err(err("output is not a directory"));
    }
    if fs::read_dir(output)?.next().is_none() {
        return Ok(());
    }
    let manifest: serde_json::Value = serde_json::from_slice(
        &fs::read(output.join(MANIFEST))
            .map_err(|_| err("refusing to replace unmanaged output directory"))?,
    )
    .map_err(|_| err("invalid output manifest"))?;
    if manifest["generator"] != "laravel-static" || manifest["schema_version"] != 1 {
        return Err(err("refusing to replace unmanaged output directory"));
    }
    Ok(())
}
fn publish(stage: tempfile::TempDir, output: &Path) -> Result<()> {
    verify_managed(output)?;
    for item in WalkDir::new(stage.path()) {
        let item = item.map_err(|e| err(e.to_string()))?;
        if item.file_type().is_symlink() {
            return Err(err("staging contains symlink"));
        }
    }
    let backup = tempfile::Builder::new()
        .prefix(".laravel-static-backup-")
        .tempdir_in(output.parent().unwrap())?;
    let previous = backup.path().join("previous");
    let had_output = output.exists();
    if had_output {
        fs::rename(output, &previous)?;
    }
    if let Err(e) = fs::rename(stage.path(), output) {
        if had_output && let Err(restore) = fs::rename(&previous, output) {
            let saved = backup.keep();
            return Err(err(format!(
                "publication failed: {e}; restore failed: {restore}; backup at {}",
                saved.display()
            )));
        }
        return Err(e.into());
    }
    Ok(())
}
fn xml(s: &str) -> String {
    s.chars().filter(|&c| matches!(c, '\t'|'\n'|'\r'|'\u{20}'..='\u{d7ff}'|'\u{e000}'..='\u{fffd}'|'\u{10000}'..='\u{10ffff}')).collect::<String>().replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}
fn absolute(url: &Url, path: &str) -> String {
    url.join(path.trim_start_matches('/'))
        .expect("validated path")
        .to_string()
}
fn sitemap(plan: &Plan) -> String {
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">",
    );
    for t in &plan.targets {
        if t.request_path == "/404.html" {
            continue;
        }
        let entry = plan
            .content
            .all()
            .iter()
            .find(|e| e.permalink == format!("{}{}", prefix(&plan.url), t.canonical_path));
        if entry.is_some_and(|e| e.draft) {
            continue;
        }
        out.push_str(&format!(
            "<url><loc>{}</loc>",
            xml(&absolute(&plan.url, &t.canonical_path))
        ));
        if let Some(d) = entry.and_then(|e| e.updated.or(e.date)) {
            out.push_str(&format!("<lastmod>{d}</lastmod>"));
        }
        out.push_str("</url>");
    }
    out.push_str("</urlset>");
    out
}
fn rss(plan: &Plan, c: &crate::MarkdownCollection) -> String {
    let link = absolute(
        &plan.url,
        &c.index
            .as_ref()
            .and_then(|(p, _)| output_path(p).ok().map(|(canonical, _)| canonical))
            .unwrap_or_else(|| "/".into()),
    );
    let mut out = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><rss version=\"2.0\"><channel><title>{}</title><link>{}</link><description>{}</description>",
        xml(&c.name),
        xml(&link),
        xml(&c.name)
    );
    for e in plan
        .content
        .entries(&c.name)
        .into_iter()
        .filter(|e| !e.draft && e.date.is_some())
        .take(20)
    {
        let path = e
            .permalink
            .strip_prefix(prefix(&plan.url))
            .unwrap_or(&e.permalink);
        let link = xml(&absolute(&plan.url, path));
        let date = e
            .date
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .to_rfc2822();
        out.push_str(&format!("<item><title>{}</title><link>{link}</link><guid>{link}</guid><description>{}</description><pubDate>{date}</pubDate></item>",xml(&e.title),xml(e.description.as_deref().unwrap_or(""))));
    }
    out.push_str("</channel></rss>");
    out
}
