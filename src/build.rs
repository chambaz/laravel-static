//! The build service: plan, render, write and publish.
use crate::{
    BuildError, ContentRepository, ExportTarget, Result, StaticSiteConfig, export, feed,
    plan::Plan,
    publish::{self, GENERATOR, MANIFEST, SCHEMA_VERSION},
};
use laravel::Application;
use serde::Serialize;
use std::{
    fs,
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

/// The result of a successful build.
#[derive(Debug, Clone, Serialize)]
#[non_exhaustive]
pub struct BuildReport {
    pub pages: usize,
    pub assets: usize,
    pub collections: usize,
    pub elapsed: Duration,
    /// The absolute output directory.
    pub output: PathBuf,
}

/// The point in a build at which a [`BuildTask`] runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildStage {
    /// Before the first page is rendered. The staging directory is empty.
    BeforeRender,
    /// After all pages are written, before assets, the sitemap and feeds.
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
    pub plan: &'a [ExportTarget],
    /// The directory that becomes the output. A task writes its files here.
    pub staging: &'a Path,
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
    /// Validates the configuration, content and output paths, and returns the export plan.
    ///
    /// This does not render pages and does not write files.
    pub async fn check(
        &self,
        app: &Application,
        options: &BuildOptions,
    ) -> Result<Vec<ExportTarget>> {
        Ok(Plan::create(app, options).await?.targets)
    }

    /// Builds the site and replaces the output directory.
    ///
    /// If the build fails, the previous output is not changed.
    pub async fn build(&self, app: &Application, options: &BuildOptions) -> Result<BuildReport> {
        let started = Instant::now();
        let plan = Plan::create(app, options).await?;
        let config = app.config().section::<StaticSiteConfig>();
        let _lock = publish::lock(&plan.output)?;
        publish::ensure_managed(&plan.output)?;
        let stage = publish::stage(&plan.output)?;
        let staging = stage.path();
        let context = BuildContext {
            config,
            content: &plan.content,
            plan: &plan.targets,
            staging,
        };

        context.run(BuildStage::BeforeRender)?;
        // Collection handlers and injected repositories read this snapshot during the requests.
        crate::provider::with_snapshot(plan.content.clone(), async {
            for target in &plan.targets {
                let html = export::render(app, &plan.site, &target.request_path, config).await?;
                publish::write_new(staging, &target.output_path, html.as_bytes())?;
            }
            Ok::<(), BuildError>(())
        })
        .await?;
        context.run(BuildStage::AfterRender)?;

        for asset in &plan.assets {
            let bytes = fs::read(&asset.source).map_err(|e| BuildError::file(&asset.source, e))?;
            publish::write_new(staging, &asset.output_path, &bytes)?;
        }
        if config.sitemap {
            let sitemap = feed::sitemap(&plan.site, &plan.targets, &plan.content);
            publish::write_new(staging, Path::new("sitemap.xml"), sitemap.as_bytes())?;
        }
        for collection in &config.collections {
            if let Some(path) = &collection.feed {
                let rss = feed::rss(&plan.site, collection, &plan.content);
                let path = Path::new(path.trim_start_matches('/'));
                publish::write_new(staging, path, rss.as_bytes())?;
            }
        }
        context.run(BuildStage::BeforePublish)?;

        let manifest = serde_json::json!({
            "schema_version": SCHEMA_VERSION,
            "generator": GENERATOR,
            "version": env!("CARGO_PKG_VERSION"),
            "site_url": plan.site.as_str(),
            "pages": plan.targets,
        });
        let manifest =
            serde_json::to_vec_pretty(&manifest).map_err(|e| BuildError::Publish(e.to_string()))?;
        publish::write_new(staging, Path::new(MANIFEST), &manifest)?;
        publish::publish(stage, &plan.output)?;

        Ok(BuildReport {
            pages: plan.targets.len(),
            assets: plan.assets.len(),
            collections: config.collections.len(),
            elapsed: started.elapsed(),
            output: plan.output,
        })
    }
}
