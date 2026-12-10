//! Markdown collections and the content repository.
mod front_matter;
mod markdown;

use crate::{
    BuildError, MarkdownCollection, Result, StaticSiteConfig,
    paths::{output_path, valid_slug},
};
use chrono::{NaiveDate, Utc};
use laravel::str::Str;
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::Arc,
};
use walkdir::WalkDir;

/// One Markdown file of a collection.
#[derive(Debug, Clone, Serialize)]
#[non_exhaustive]
pub struct ContentEntry {
    pub collection: String,
    pub slug: String,
    pub title: String,
    pub description: Option<String>,
    /// The URL path of the entry, with the deployment prefix.
    pub permalink: String,
    pub date: Option<NaiveDate>,
    pub updated: Option<NaiveDate>,
    /// True if the entry is marked as a draft or has a date in the future.
    pub draft: bool,
    pub tags: Vec<String>,
    /// The `extra` table and all front matter fields that Laravel Static does not use.
    pub metadata: BTreeMap<String, serde_json::Value>,
    pub template: String,
    #[serde(skip_serializing)]
    pub body_html: String,
    #[serde(skip_serializing)]
    pub source_path: PathBuf,
}

/// A read-only snapshot of all collections, sorted newest first.
///
/// Inject it into a handler with `Inject<ContentRepository>`.
#[derive(Debug, Clone, Default)]
pub struct ContentRepository {
    entries: Arc<Vec<ContentEntry>>,
    names: Arc<BTreeSet<String>>,
}

impl ContentRepository {
    /// Reads all configured collections below `base`.
    ///
    /// `prefix` is the deployment prefix of the site. Drafts and future-dated entries are
    /// included only if `drafts` is true.
    pub(crate) fn discover(
        base: &Path,
        config: &StaticSiteConfig,
        prefix: &str,
        drafts: bool,
    ) -> Result<Self> {
        let today = Utc::now().date_naive();
        let mut entries = Vec::new();
        for collection in &config.collections {
            let mut slugs = BTreeSet::new();
            let root = base.join(&collection.directory);
            for file in WalkDir::new(&root).sort_by_file_name() {
                let file = file.map_err(|e| BuildError::content(&root, e))?;
                if file.file_type().is_symlink() {
                    return Err(BuildError::Symlink(file.into_path()));
                }
                if !file.file_type().is_file()
                    || file.path().extension().and_then(|s| s.to_str()) != Some("md")
                    || file.file_name() == "_index.md"
                {
                    continue;
                }
                let entry = read_entry(file.path(), collection, prefix, today)?;
                if !slugs.insert(entry.slug.clone()) {
                    return Err(BuildError::content(
                        file.path(),
                        format!("duplicate slug {}", entry.slug),
                    ));
                }
                if drafts || !entry.draft {
                    entries.push(entry);
                }
            }
        }
        entries.sort_by(|a, b| {
            b.date
                .cmp(&a.date)
                .then_with(|| a.collection.cmp(&b.collection))
                .then_with(|| a.slug.cmp(&b.slug))
        });
        Ok(Self {
            entries: entries.into(),
            names: Arc::new(config.collections.iter().map(|c| c.name.clone()).collect()),
        })
    }

    /// The names of all configured collections.
    pub fn collections(&self) -> BTreeSet<&str> {
        self.names.iter().map(String::as_str).collect()
    }

    /// The entries of one collection, newest first.
    pub fn entries(&self, collection: &str) -> Vec<&ContentEntry> {
        self.entries
            .iter()
            .filter(|e| e.collection == collection)
            .collect()
    }

    pub fn find(&self, collection: &str, slug: &str) -> Option<&ContentEntry> {
        self.entries
            .iter()
            .find(|e| e.collection == collection && e.slug == slug)
    }

    /// The entries of one collection that have the tag, newest first.
    pub fn tagged(&self, collection: &str, tag: &str) -> Vec<&ContentEntry> {
        self.entries(collection)
            .into_iter()
            .filter(|e| e.tags.iter().any(|t| t == tag))
            .collect()
    }

    /// The entries of all collections, newest first.
    pub fn all(&self) -> &[ContentEntry] {
        &self.entries
    }
}

fn read_entry(
    path: &Path,
    collection: &MarkdownCollection,
    prefix: &str,
    today: NaiveDate,
) -> Result<ContentEntry> {
    let source = std::fs::read_to_string(path).map_err(|e| BuildError::file(path, e))?;
    let (matter, body) = front_matter::parse(&source).map_err(|e| BuildError::content(path, e))?;
    if matter.title.trim().is_empty() {
        return Err(BuildError::content(path, "empty title"));
    }
    let slug = match matter.slug {
        Some(slug) => slug,
        None => path
            .file_stem()
            .map(|stem| stem.to_string_lossy().slug())
            .unwrap_or_default(),
    };
    if !valid_slug(&slug) {
        return Err(BuildError::content(path, format!("invalid slug {slug:?}")));
    }
    let (permalink, _) = output_path(&collection.permalink.replace("{slug}", &slug))?;
    let mut metadata = matter.rest;
    metadata.extend(matter.extra);
    Ok(ContentEntry {
        collection: collection.name.clone(),
        permalink: format!("{prefix}{permalink}"),
        slug,
        title: matter.title,
        description: matter.description,
        date: matter.date,
        updated: matter.updated,
        draft: matter.draft || matter.date.is_some_and(|date| date > today),
        tags: matter.tags,
        metadata,
        template: matter
            .template
            .unwrap_or_else(|| collection.template.clone()),
        body_html: markdown::render(body, collection.raw_html),
        source_path: path.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn site(files: &[(&str, &str)]) -> (tempfile::TempDir, StaticSiteConfig) {
        let temp = tempfile::tempdir().unwrap();
        for (path, content) in files {
            let path = temp.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, content).unwrap();
        }
        let mut config = StaticSiteConfig::default();
        config.collection(MarkdownCollection::new("blog"));
        (temp, config)
    }

    fn discover(files: &[(&str, &str)], drafts: bool) -> Result<ContentRepository> {
        let (temp, config) = site(files);
        ContentRepository::discover(temp.path(), &config, "", drafts)
    }

    #[test]
    fn reads_entries_with_metadata_and_prefixed_permalinks() {
        let (temp, config) = site(&[
            (
                "content/blog/Hello World.md",
                "---\ntitle: Hello\ndate: 2020-01-01\ntags: [rust]\ncustom: yes\nextra:\n  author: Adam\n---\n**Bold**",
            ),
            ("content/blog/_index.md", "ignored"),
            ("content/blog/notes.txt", "ignored"),
        ]);
        let repo = ContentRepository::discover(temp.path(), &config, "/prefix", false).unwrap();
        assert_eq!(repo.all().len(), 1);
        assert_eq!(repo.collections(), BTreeSet::from(["blog"]));
        let entry = repo.find("blog", "hello-world").unwrap();
        assert_eq!(entry.permalink, "/prefix/blog/hello-world/");
        assert_eq!(entry.template, "static::post");
        assert!(entry.metadata.contains_key("custom"));
        assert_eq!(entry.metadata["author"], "Adam");
        assert!(entry.body_html.contains("<strong>Bold</strong>"));
        assert_eq!(repo.tagged("blog", "rust").len(), 1);
        assert!(repo.tagged("blog", "php").is_empty());
        assert!(repo.find("blog", "missing").is_none());
    }

    #[test]
    fn excludes_drafts_and_future_entries_unless_requested() {
        let files = [
            ("content/blog/live.md", "---\ntitle: Live\n---\n"),
            (
                "content/blog/draft.md",
                "---\ntitle: Draft\ndraft: true\n---\n",
            ),
            (
                "content/blog/future.md",
                "+++\ntitle = \"Future\"\ndate = 2999-01-01\n+++\n",
            ),
        ];
        let published = discover(&files, false).unwrap();
        assert_eq!(published.all().len(), 1);
        assert!(!published.all()[0].draft);
        let all = discover(&files, true).unwrap();
        assert_eq!(all.all().len(), 3);
        assert!(all.find("blog", "draft").unwrap().draft);
        assert!(all.find("blog", "future").unwrap().draft);
    }

    #[test]
    fn sorts_newest_first_then_by_slug_with_undated_last() {
        let repo = discover(
            &[
                (
                    "content/blog/b.md",
                    "---\ntitle: B\ndate: 2020-01-01\n---\n",
                ),
                (
                    "content/blog/a.md",
                    "---\ntitle: A\ndate: 2020-01-01\n---\n",
                ),
                (
                    "content/blog/new.md",
                    "---\ntitle: N\ndate: 2021-01-01\n---\n",
                ),
                ("content/blog/undated.md", "---\ntitle: U\n---\n"),
            ],
            false,
        )
        .unwrap();
        let slugs: Vec<_> = repo.all().iter().map(|e| e.slug.as_str()).collect();
        assert_eq!(slugs, ["new", "a", "b", "undated"]);
    }

    #[test]
    fn nested_files_share_one_slug_namespace() {
        let error = discover(
            &[
                ("content/blog/2020/post.md", "---\ntitle: A\n---\n"),
                ("content/blog/2021/post.md", "---\ntitle: B\n---\n"),
            ],
            false,
        )
        .unwrap_err()
        .to_string();
        assert!(
            error.contains("duplicate slug post") && error.contains("2021"),
            "{error}"
        );
    }

    #[test]
    fn a_duplicate_slug_is_an_error_even_if_one_entry_is_a_draft() {
        let files = [
            ("content/blog/a.md", "---\ntitle: A\nslug: same\n---\n"),
            (
                "content/blog/b.md",
                "---\ntitle: B\nslug: same\ndraft: true\n---\n",
            ),
        ];
        assert!(discover(&files, false).is_err());
    }

    #[test]
    fn invalid_files_fail_with_the_file_name() {
        for (content, expected) in [
            ("---\ndate: 2020-01-01\n---\nNo title", "title"),
            ("---\ntitle: \"  \"\n---\n", "empty title"),
            ("---\ntitle: A\nslug: a/b\n---\n", "invalid slug"),
            ("No front matter", "front matter"),
        ] {
            let error = discover(&[("content/blog/bad.md", content)], false)
                .unwrap_err()
                .to_string();
            assert!(
                error.contains("bad.md") && error.contains(expected),
                "{error}"
            );
        }
    }

    #[test]
    fn a_missing_collection_directory_is_an_error() {
        let error = discover(&[], false).unwrap_err().to_string();
        assert!(error.contains("blog"), "{error}");
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_content_is_rejected() {
        let (temp, config) = site(&[("content/blog/a.md", "---\ntitle: A\n---\n")]);
        std::os::unix::fs::symlink(
            temp.path().join("content/blog/a.md"),
            temp.path().join("content/blog/b.md"),
        )
        .unwrap();
        assert!(matches!(
            ContentRepository::discover(temp.path(), &config, "", false),
            Err(BuildError::Symlink(_))
        ));
    }
}
