//! The build service: plan, render, write and publish.
use crate::{
    BuildError, ContentRepository, ExportSource, ExportTarget, Result, StaticSiteConfig,
    export::{self, Rendered},
    feed,
    links::{self, Linker},
    paths::ensure_relative,
    plan::{OutputPaths, Plan},
    publish::{self, GENERATOR, MANIFEST, SCHEMA_VERSION},
    site::SiteUrl,
};
use laravel::Application;
use serde::Serialize;
use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// Options for one build.
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct BuildOptions {
    /// Includes drafts and future-dated entries, and writes to the drafts output directory.
    pub drafts: bool,
}

impl BuildOptions {
    pub fn with_drafts(mut self, drafts: bool) -> Self {
        self.drafts = drafts;
        self
    }
}

/// The result of a successful build or check.
#[derive(Debug, Clone, Serialize)]
#[non_exhaustive]
pub struct BuildReport {
    /// Every exported page and file, sorted by URL path.
    pub targets: Vec<ExportTarget>,
    /// The number of copied asset files.
    pub assets: usize,
    pub collections: usize,
    /// Links in exported pages to site paths that the output does not have.
    pub broken_links: Vec<BrokenLink>,
    pub elapsed: Duration,
    /// The absolute output directory.
    pub output: PathBuf,
}

/// A link to a path of the site that is not in the output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct BrokenLink {
    /// The URL path that the link points to, without the deployment prefix.
    pub path: String,
    /// The URL path of the first page that has the link.
    pub linked_from: String,
}

/// The point in a build at which a [`BuildTask`] runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildStage {
    /// Before the first page is rendered. The staging directory is empty.
    BeforeRender,
    /// After all pages, redirect pages and feeds are written, before the assets and the sitemap.
    AfterRender,
    /// After all generated files are written, before the manifest.
    BeforePublish,
}

/// A custom step of the build, registered with `StaticSiteConfig::build_task`.
pub trait BuildTask: Send + Sync {
    fn name(&self) -> &str;
    fn stage(&self) -> BuildStage;
    fn run(&self, context: &BuildContext<'_>) -> Result<()>;
}

/// The state of the build that a [`BuildTask`] can read.
#[non_exhaustive]
pub struct BuildContext<'a> {
    pub config: &'a StaticSiteConfig,
    pub content: &'a ContentRepository,
    /// The export targets. Before the render stage, pages that a crawl finds are not included.
    pub plan: &'a [ExportTarget],
    /// The directory that becomes the output. A task writes its files here.
    pub staging: &'a Path,
    /// The base directory of the application. Resolve the paths of a task from here, not from
    /// the working directory.
    pub base: &'a Path,
    /// True for `russet:build`, false for `russet:check` and `russet:list`, which discard the output.
    pub publishing: bool,
}

impl BuildContext<'_> {
    fn run(&self, stage: BuildStage) -> Result<()> {
        for task in self.config.tasks.iter().filter(|t| t.stage() == stage) {
            task.run(self).map_err(|error| BuildError::Task {
                name: task.name().to_owned(),
                error: Box::new(error),
            })?;
        }
        Ok(())
    }
}

/// Builds the static site. Resolve it from the container or use it directly.
#[derive(Debug, Clone, Copy, Default)]
pub struct BuildService;

impl BuildService {
    /// Runs a full build in a temporary directory and discards the result.
    ///
    /// Every page is rendered and every build task runs, so the report is the same as the report
    /// of a build. The output directory is not changed.
    pub async fn check(&self, app: &Application, options: &BuildOptions) -> Result<BuildReport> {
        run(app, options, false).await
    }

    /// Builds the site and replaces the output directory.
    ///
    /// If the build fails, the previous output is not changed.
    pub async fn build(&self, app: &Application, options: &BuildOptions) -> Result<BuildReport> {
        run(app, options, true).await
    }
}

async fn run(app: &Application, options: &BuildOptions, publish: bool) -> Result<BuildReport> {
    let started = Instant::now();
    let Plan {
        targets,
        content,
        assets,
        site,
        output,
        mut outputs,
    } = Plan::create(app, options).await?;
    let config = app.config().section::<StaticSiteConfig>();
    let base = app.config().app.base_path.as_path();
    let (_lock, stage) = if publish {
        let lock = publish::lock(&output)?;
        publish::ensure_managed(&output)?;
        (Some(lock), publish::stage(&output)?)
    } else {
        (None, publish::scratch()?)
    };
    let staging = stage.path();
    let run_tasks = |stage, targets: &[ExportTarget]| {
        let context = BuildContext {
            config,
            content: &content,
            plan: targets,
            staging,
            base,
            publishing: publish,
        };
        context.run(stage)
    };

    run_tasks(BuildStage::BeforeRender, &targets)?;
    // Collection handlers and injected repositories read this snapshot during the requests.
    let rendering = render_pages(app, config, &site, targets, &mut outputs, staging);
    let (targets, links) = crate::provider::with_snapshot(content.clone(), rendering).await?;
    let broken_fragments = links.broken_fragments();
    run_tasks(BuildStage::AfterRender, &targets)?;

    for asset in &assets {
        publish::copy_new(staging, &asset.output_path, &asset.source)?;
    }
    if config.sitemap {
        let sitemap = feed::sitemap(&site, &targets, &content);
        publish::write_new(staging, Path::new("sitemap.xml"), sitemap.as_bytes())?;
    }
    run_tasks(BuildStage::BeforePublish, &targets)?;

    let mut broken_links: Vec<BrokenLink> = links
        .paths
        .into_iter()
        .filter(|(path, _)| !published_file_exists(staging, path))
        .map(|(path, linked_from)| BrokenLink { path, linked_from })
        .collect();
    broken_links.extend(broken_fragments);
    let manifest = serde_json::json!({
        "schema_version": SCHEMA_VERSION,
        "generator": GENERATOR,
        "version": env!("CARGO_PKG_VERSION"),
        "site_url": site.as_str(),
        "pages": targets,
    });
    let manifest =
        serde_json::to_vec_pretty(&manifest).map_err(|e| BuildError::Publish(e.to_string()))?;
    publish::write_new(staging, Path::new(MANIFEST), &manifest)?;
    if publish && config.fail_on_broken_links && !broken_links.is_empty() {
        return Err(BuildError::BrokenLinks(broken_links));
    }
    if publish {
        publish::publish(stage, &output)?;
    }

    Ok(BuildReport {
        targets,
        assets: assets.len(),
        collections: config.collections.len(),
        broken_links,
        elapsed: started.elapsed(),
        output,
    })
}

/// Returns true if the output has the published site path `path`: the file, or for a path that
/// ends in `/`, its `index.html`. The path can be percent-encoded, such as `/My%20Photo.png`.
fn published_file_exists(root: &Path, path: &str) -> bool {
    let decoded = links::decode(path);
    let relative = Path::new(decoded.trim_start_matches('/'));
    if relative.as_os_str().is_empty() {
        return root.join("index.html").is_file();
    }
    if ensure_relative(relative).is_err() {
        return false;
    }
    let file = root.join(relative);
    match decoded.ends_with('/') {
        true => file.join("index.html").is_file(),
        false => file.is_file(),
    }
}

/// The links of all exported pages.
#[derive(Default)]
struct SiteLinks {
    /// Each site path that a page links to, and the first page that links to it.
    paths: BTreeMap<String, String>,
    /// Each site path and fragment that a page links to, and the first page that links to it.
    fragments: BTreeMap<(String, String), String>,
    /// The ids of each HTML page, by its published path.
    ids: HashMap<String, HashSet<String>>,
}

impl SiteLinks {
    /// Links to an HTML page of the site whose fragment is not an id of that page.
    ///
    /// `#top` needs no id: browsers go to the top of the page.
    fn broken_fragments(&self) -> Vec<BrokenLink> {
        self.fragments
            .iter()
            .filter(|((path, fragment), _)| {
                !fragment.eq_ignore_ascii_case("top")
                    && self
                        .ids
                        .get(path)
                        .is_some_and(|ids| !ids.contains(fragment))
            })
            .map(|((path, fragment), linked_from)| BrokenLink {
                path: format!("{path}#{fragment}"),
                linked_from: linked_from.clone(),
            })
            .collect()
    }
}

/// Renders every target of the plan, and every page that a crawl finds, into `staging`.
///
/// Returns the rendered targets, sorted by URL path, and the site links of all pages.
async fn render_pages(
    app: &Application,
    config: &StaticSiteConfig,
    site: &SiteUrl,
    planned: Vec<ExportTarget>,
    outputs: &mut OutputPaths,
    staging: &Path,
) -> Result<(Vec<ExportTarget>, SiteLinks)> {
    let files = outputs.files();
    let is_file = |path: &str| files.contains(Path::new(&path.to_ascii_lowercase()));
    let linker = Linker::new(site, &is_file);
    let mut targets = Vec::with_capacity(planned.len());
    let mut queue = VecDeque::from(planned);
    let mut site_links = SiteLinks::default();
    while let Some(mut target) = queue.pop_front() {
        let rendered = export::render(app, site, &target, config)
            .await
            .map_err(|reason| BuildError::Render {
                path: target.request_path.clone(),
                linked_from: match &target.source {
                    ExportSource::Crawled { from } => Some(from.clone()),
                    _ => None,
                },
                reason,
            })?;
        let (bytes, anchors, resources) = match rendered {
            Rendered::File(bytes) => (bytes, vec![], vec![]),
            Rendered::Page(html) => {
                let (html, links) = linker.rewrite(&target.canonical_path, &html)?;
                for (path, fragment) in links.fragments {
                    site_links
                        .fragments
                        .entry((path, fragment))
                        .or_insert_with(|| target.canonical_path.clone());
                }
                site_links
                    .ids
                    .insert(target.canonical_path.clone(), links.ids);
                target.noindex = links.noindex;
                (html.into_bytes(), links.anchors, links.resources)
            }
            Rendered::Redirect(location) => {
                // A relative location resolves from the URL that was requested.
                let link = linker.resolve(&target.request_path, &location);
                let (published, anchors) = match link {
                    Some(link) => (link.published, vec![link.path]),
                    None => (location, vec![]),
                };
                let page = links::redirect_page(&published);
                target.redirect = Some(published);
                (page.into_bytes(), anchors, vec![])
            }
        };
        publish::write_new(staging, &target.output_path, &bytes)?;
        if config.crawl {
            for path in &anchors {
                let source = ExportSource::Crawled {
                    from: target.canonical_path.clone(),
                };
                // A link with a path that cannot be exported is left to the broken link report.
                if !linker.is_file(path)
                    && let Ok(found) = ExportTarget::new(path, source)
                    && !outputs.contains(&found.output_path)
                {
                    outputs.insert_target(&found)?;
                    queue.push_back(found);
                }
            }
        }
        for path in anchors.into_iter().chain(resources) {
            site_links
                .paths
                .entry(path)
                .or_insert_with(|| target.canonical_path.clone());
        }
        targets.push(target);
    }
    targets.sort_by(|a, b| a.canonical_path.cmp(&b.canonical_path));
    Ok((targets, site_links))
}
