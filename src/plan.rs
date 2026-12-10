//! The export plan: every page and asset of a build, validated before rendering starts.
use crate::{
    BuildError, BuildOptions, ContentRepository, Result, StaticSiteConfig,
    paths::{ensure_no_symlink, ensure_relative, output_path},
    publish::MANIFEST,
    site::SiteUrl,
};
use laravel::Application;
use serde::{Serialize, Serializer};
use std::{
    collections::HashMap,
    fmt,
    path::{Path, PathBuf},
};
use walkdir::WalkDir;

/// Hidden asset directories that are safe to publish.
const PUBLIC_HIDDEN: [&str; 2] = [".well-known", ".vite"];

/// One page to render and publish.
#[derive(Debug, Clone, Serialize)]
#[non_exhaustive]
pub struct ExportTarget {
    /// The path that is requested from the application, such as `/about`.
    pub request_path: String,
    /// The published URL path without the deployment prefix, such as `/about/`.
    pub canonical_path: String,
    /// The output file relative to the output directory, such as `about/index.html`.
    pub output_path: PathBuf,
    pub source: ExportSource,
}

/// Where an export target comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ExportSource {
    /// A path from `route` or `routes_from`.
    Route,
    /// A path from a [`RouteProvider`].
    Programmatic,
    /// The listing page of a collection.
    CollectionIndex { collection: String },
    /// One entry of a collection.
    CollectionEntry { collection: String, slug: String },
}

impl fmt::Display for ExportSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Route => f.write_str("route"),
            Self::Programmatic => f.write_str("programmatic"),
            Self::CollectionIndex { collection } => write!(f, "collection:{collection}"),
            Self::CollectionEntry { collection, .. } => write!(f, "markdown:{collection}"),
        }
    }
}

impl Serialize for ExportSource {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

/// Supplies URL paths that are known only at build time, such as one path for each database row.
#[async_trait::async_trait]
pub trait RouteProvider: Send + Sync {
    /// Returns concrete URL paths to export, such as `/projects/rust`.
    async fn paths(&self, app: &Application) -> Result<Vec<String>>;
}

/// An asset file to copy: its source and its path relative to the output directory.
pub(crate) struct Asset {
    pub source: PathBuf,
    pub output_path: PathBuf,
}

pub(crate) struct Plan {
    pub targets: Vec<ExportTarget>,
    pub content: ContentRepository,
    pub assets: Vec<Asset>,
    pub site: SiteUrl,
    /// The absolute output directory.
    pub output: PathBuf,
}

impl Plan {
    /// Boots the application, reads the content, and validates every output of the build.
    ///
    /// This does not render pages and does not write files.
    pub(crate) async fn create(app: &Application, options: &BuildOptions) -> Result<Self> {
        app.boot()
            .await
            .map_err(|e| BuildError::Application(e.to_string()))?;
        let config = app.config().section::<StaticSiteConfig>();
        config.validate()?;
        let base = &app.config().app.base_path;
        let site = SiteUrl::parse(&app.config().app.url)?;
        let output = config.output_for(options.drafts);
        config.ensure_output_is_separate(&output)?;
        let sources = config
            .assets
            .iter()
            .chain(config.collections.iter().map(|c| &c.directory));
        for path in sources.chain([&output]) {
            ensure_no_symlink(base, path)?;
        }
        let content = ContentRepository::discover(base, config, site.prefix(), options.drafts)?;

        let mut candidates: Vec<(String, ExportSource)> = config
            .routes
            .iter()
            .map(|path| (path.clone(), ExportSource::Route))
            .collect();
        app.scope(async || {
            crate::provider::with_snapshot(content.clone(), async {
                for provider in &config.providers {
                    for path in provider.paths(app).await? {
                        candidates.push((path, ExportSource::Programmatic));
                    }
                }
                Ok::<(), BuildError>(())
            })
            .await
        })
        .await?;
        for collection in &config.collections {
            let name = &collection.name;
            if let Some((path, _)) = &collection.index {
                let source = ExportSource::CollectionIndex {
                    collection: name.clone(),
                };
                candidates.push((path.clone(), source));
            }
            for entry in content.entries(name) {
                let source = ExportSource::CollectionEntry {
                    collection: name.clone(),
                    slug: entry.slug.clone(),
                };
                candidates.push((collection.permalink.replace("{slug}", &entry.slug), source));
            }
        }

        let mut outputs = OutputPaths::default();
        let mut targets = Vec::with_capacity(candidates.len());
        for (path, source) in candidates {
            let (canonical_path, output_path) = output_path(&path)?;
            let request_path = match path.trim_end_matches('/') {
                "" => "/".to_owned(),
                trimmed => trimmed.to_owned(),
            };
            outputs.insert(&output_path, format!("{request_path} ({source})"))?;
            targets.push(ExportTarget {
                request_path,
                canonical_path,
                output_path,
                source,
            });
        }
        targets.sort_by(|a, b| a.canonical_path.cmp(&b.canonical_path));

        outputs.insert(Path::new(MANIFEST), "manifest")?;
        if config.sitemap {
            outputs.insert(Path::new("sitemap.xml"), "sitemap")?;
        }
        for collection in &config.collections {
            if let Some(feed) = &collection.feed {
                outputs.insert(Path::new(feed.trim_start_matches('/')), "RSS")?;
            }
        }
        let assets = discover_assets(base, &config.assets, &mut outputs)?;
        Ok(Self {
            targets,
            content,
            assets,
            site,
            output: base.join(output),
        })
    }
}

fn discover_assets(
    base: &Path,
    directories: &[PathBuf],
    outputs: &mut OutputPaths,
) -> Result<Vec<Asset>> {
    let mut assets = vec![];
    for directory in directories {
        let root = base.join(directory);
        if !root.exists() {
            continue;
        }
        for entry in WalkDir::new(&root).sort_by_file_name() {
            let entry = entry.map_err(|e| BuildError::content(&root, e))?;
            if entry.file_type().is_symlink() {
                return Err(BuildError::Symlink(entry.into_path()));
            }
            if !entry.file_type().is_file() {
                continue;
            }
            let Ok(relative) = entry.path().strip_prefix(&root) else {
                continue;
            };
            let hidden = relative.components().any(|c| {
                let name = c.as_os_str().to_string_lossy();
                name.starts_with('.') && !PUBLIC_HIDDEN.contains(&name.as_ref())
            });
            if hidden {
                return Err(BuildError::HiddenAsset(relative.to_owned()));
            }
            outputs.insert(relative, format!("asset {}", relative.display()))?;
            assets.push(Asset {
                output_path: relative.to_owned(),
                source: entry.into_path(),
            });
        }
    }
    Ok(assets)
}

/// The set of output files of a build.
///
/// Paths are compared without ASCII case, because some filesystems ignore case. A file cannot
/// have the same path as another file or as a directory of another file.
#[derive(Default)]
struct OutputPaths {
    /// Each file and where it comes from.
    files: HashMap<PathBuf, String>,
    /// Each directory and one file below it.
    directories: HashMap<PathBuf, PathBuf>,
}

impl OutputPaths {
    fn insert(&mut self, path: &Path, origin: impl Into<String>) -> Result<()> {
        ensure_relative(path)?;
        let key = PathBuf::from(path.to_string_lossy().to_ascii_lowercase());
        let existing = if self.files.contains_key(&key) {
            Some(key.as_path())
        } else if let Some(file) = self.directories.get(&key) {
            Some(file.as_path())
        } else {
            key.ancestors()
                .skip(1)
                .find(|ancestor| self.files.contains_key(*ancestor))
        };
        if let Some(existing) = existing {
            return Err(BuildError::Collision {
                path: path.to_owned(),
                origin: origin.into(),
                existing_path: existing.to_owned(),
                existing_origin: self.files[existing].clone(),
            });
        }
        for ancestor in key.ancestors().skip(1) {
            if !ancestor.as_os_str().is_empty() {
                self.directories
                    .entry(ancestor.to_owned())
                    .or_insert_with(|| key.clone());
            }
        }
        self.files.insert(key, origin.into());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outputs(paths: &[&str]) -> OutputPaths {
        let mut outputs = OutputPaths::default();
        for path in paths {
            outputs.insert(Path::new(path), *path).unwrap();
        }
        outputs
    }

    #[test]
    fn separate_files_do_not_collide() {
        outputs(&[
            "index.html",
            "about/index.html",
            "about/team/index.html",
            "a.txt",
        ]);
    }

    #[test]
    fn the_same_file_collides_without_case() {
        let error = outputs(&["about/index.html"])
            .insert(Path::new("About/Index.html"), "asset")
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("About/Index.html (asset)")
                && error.contains("about/index.html (about/index.html)"),
            "{error}"
        );
    }

    #[test]
    fn a_file_collides_with_a_directory_of_the_same_name() {
        let mut existing = outputs(&["feed/index.html", "404.html"]);
        assert!(existing.insert(Path::new("feed"), "asset").is_err());
        assert!(
            existing
                .insert(Path::new("404.html/index.html"), "page")
                .is_err()
        );
    }

    #[test]
    fn unsafe_paths_are_rejected() {
        let mut outputs = OutputPaths::default();
        assert!(outputs.insert(Path::new("../escape"), "asset").is_err());
    }

    #[test]
    fn sources_keep_their_manifest_names() {
        let entry = ExportSource::CollectionEntry {
            collection: "blog".into(),
            slug: "hello".into(),
        };
        assert_eq!(entry.to_string(), "markdown:blog");
        assert_eq!(serde_json::to_value(&entry).unwrap(), "markdown:blog");
        assert_eq!(serde_json::to_value(ExportSource::Route).unwrap(), "route");
    }
}
