//! Markdown collections and the content repository.
mod front_matter;
mod highlight;
mod markdown;

pub use highlight::Highlighting;
pub use markdown::Heading;
pub(crate) use markdown::Markdown;

pub(crate) use front_matter::DataType;
use front_matter::EntryData;
pub use front_matter::Metadata;

use crate::{
    BuildError, MarkdownCollection, Result, RussetConfig,
    paths::{output_path, valid_slug},
    taxonomy::{Term, TermLink, spellings},
};
use jiff::{ZonedDateTime, civil::Date};
use laravel::str::Str;
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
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
    /// The URL path of the entry in the application, such as `/blog/hello/`.
    pub permalink: String,
    pub date: Option<Date>,
    pub updated: Option<Date>,
    /// True if the entry is marked as a draft or has a date in the future.
    pub draft: bool,
    pub tags: Vec<String>,
    pub template: String,
    /// The front matter fields that Russet does not read. Read it with [`Self::data`].
    data: EntryData,
    /// The headings of the body, for a table of contents.
    pub toc: Vec<Heading>,
    /// The number of words in the body, without code blocks.
    pub word_count: usize,
    /// The reading time of the body in minutes, rounded up.
    pub reading_time: usize,
    #[serde(skip_serializing)]
    pub body_html: String,
    /// The Markdown source of the body, without the front matter.
    #[serde(skip_serializing)]
    pub markdown: String,
    #[serde(skip_serializing)]
    pub source_path: PathBuf,
    /// The files next to `index.md` in a page bundle, such as images.
    #[serde(skip_serializing)]
    pub(crate) assets: Vec<PathBuf>,
    /// The terms of each taxonomy of the collection, by taxonomy name, with the URLs of their
    /// pages. Views read them as `page.terms`, such as `page.terms.tags`.
    pub terms: BTreeMap<String, Vec<TermLink>>,
}

impl ContentEntry {
    /// Returns the source of the bundle file `name`, such as `photo.jpg` next to `index.md`.
    pub(crate) fn asset(&self, name: &str) -> Option<&Path> {
        self.assets
            .iter()
            .map(PathBuf::as_path)
            .find(|path| path.file_name().is_some_and(|file| file == name))
    }

    /// The front matter fields that Russet does not read, as the type of the collection.
    ///
    /// The type is set with [`MarkdownCollection::front_matter`], and is [`Metadata`] by
    /// default. Returns `None` if `T` is not the type of the collection.
    pub fn data<T: 'static>(&self) -> Option<&T> {
        self.data.get()
    }
}

/// A read-only snapshot of all collections, sorted newest first.
///
/// Inject it into a handler with `Inject<ContentRepository>`.
#[derive(Debug, Clone, Default)]
pub struct ContentRepository {
    entries: Arc<Vec<ContentEntry>>,
    names: Arc<BTreeSet<String>>,
    /// The terms of each taxonomy, by collection and taxonomy name, sorted by name.
    terms: Arc<BTreeMap<(String, String), Vec<Term>>>,
}

impl ContentRepository {
    /// Reads all configured collections below `base`.
    ///
    /// Drafts and future-dated entries are included only if `drafts` is true.
    pub(crate) fn discover(base: &Path, config: &RussetConfig, drafts: bool) -> Result<Self> {
        let today = ZonedDateTime::now().date();
        let markdown = |collection: &MarkdownCollection| Markdown {
            raw_html: collection.raw_html,
            smart_punctuation: config.smart_punctuation,
            highlighting: config.highlighting.as_ref(),
        };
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
                let entry =
                    read_entry(&root, file.path(), collection, markdown(collection), today)?;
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
        let terms = collect_terms(config, &entries)?;
        Ok(Self {
            entries: entries.into(),
            names: Arc::new(config.collections.iter().map(|c| c.name.clone()).collect()),
            terms: Arc::new(terms),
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

    /// The terms of a taxonomy of a collection, sorted by name. Terms come only from entries
    /// in the build, so a draft adds no term.
    pub fn terms(&self, collection: &str, taxonomy: &str) -> &[Term] {
        self.terms
            .get(&(collection.to_owned(), taxonomy.to_owned()))
            .map_or(&[], Vec::as_slice)
    }

    /// The entries of a collection with the term whose URL segment is `slug`, such as
    /// `laravel-rust`, newest first.
    pub fn term_entries(&self, collection: &str, taxonomy: &str, slug: &str) -> Vec<&ContentEntry> {
        self.entries(collection)
            .into_iter()
            .filter(|entry| {
                entry
                    .terms
                    .get(taxonomy)
                    .is_some_and(|terms| terms.iter().any(|term| term.slug == slug))
            })
            .collect()
    }

    /// The entries of all collections, newest first.
    pub fn all(&self) -> &[ContentEntry] {
        &self.entries
    }

    /// Returns true if `path`, a decoded site path without the leading slash such as
    /// `blog/trip/map.png`, is a bundle file of an entry.
    pub(crate) fn has_bundle_file(&self, path: &str) -> bool {
        self.entries.iter().any(|entry| {
            path.strip_prefix(entry.permalink.trim_start_matches('/'))
                .is_some_and(|name| entry.asset(name).is_some())
        })
    }
}

/// Reads one Markdown file of the collection directory `root`.
///
/// A file named `index.md` is a page bundle: its slug is the name of its directory, and the other
/// files in the directory are its assets.
fn read_entry(
    root: &Path,
    path: &Path,
    collection: &MarkdownCollection,
    markdown: Markdown<'_>,
    today: Date,
) -> Result<ContentEntry> {
    let source = std::fs::read_to_string(path).map_err(|e| BuildError::file(path, e))?;
    let (matter, body) = front_matter::parse(&source).map_err(|e| BuildError::content(path, e))?;
    if matter.title.trim().is_empty() {
        return Err(BuildError::content(path, "empty title"));
    }
    let bundle = path.file_name().is_some_and(|name| name == "index.md");
    // The path of the page in the collection: `guides/install.md` and `guides/install/index.md`
    // are both `guides/install`.
    let page = if bundle {
        path.parent().map(Path::to_path_buf)
    } else {
        Some(path.with_extension(""))
    };
    let page = page
        .as_deref()
        .and_then(|page| page.strip_prefix(root).ok())
        .map(Path::to_path_buf)
        .unwrap_or_default();
    let segments: Vec<String> = page
        .components()
        .map(|segment| segment.as_os_str().to_string_lossy().slug())
        .collect();
    let slug = match matter.slug {
        Some(slug) => slug,
        None if collection.uses_path() => segments.join("/"),
        None => segments.last().cloned().unwrap_or_default(),
    };
    let valid = match collection.uses_path() {
        // An empty path is the root `index.md` of the collection.
        true => slug.is_empty() || slug.split('/').all(valid_slug),
        false => valid_slug(&slug),
    };
    if !valid {
        return Err(BuildError::content(path, format!("invalid slug {slug:?}")));
    }
    let (permalink, _) = output_path(&collection.entry_path(&slug))?;
    let terms = collection
        .taxonomies
        .iter()
        .map(|taxonomy| {
            let names = entry_terms(&taxonomy.name, &matter.tags, &matter.data)
                .map_err(|e| BuildError::content(path, e))?;
            let links = taxonomy
                .links(&names)
                .map_err(|e| BuildError::content(path, e))?;
            Ok((taxonomy.name.clone(), links))
        })
        .collect::<Result<_>>()?;
    let data =
        (collection.data_type.parse)(matter.data).map_err(|e| BuildError::content(path, e))?;
    let assets = if bundle { bundle_assets(path)? } else { vec![] };
    if !assets.is_empty() && !collection.has_entry_directories() {
        return Err(BuildError::content(
            path,
            "a page bundle with files needs a permalink that ends in {slug}/ or {path}/",
        ));
    }
    let document = markdown.render(body)?;
    Ok(ContentEntry {
        collection: collection.name.clone(),
        permalink,
        slug,
        title: matter.title,
        description: matter.description,
        date: matter.date,
        updated: matter.updated,
        draft: matter.draft || matter.date.is_some_and(|date| date > today),
        tags: matter.tags,
        data,
        template: matter
            .template
            .unwrap_or_else(|| collection.template.clone()),
        reading_time: document.reading_time(),
        word_count: document.words,
        toc: document.headings,
        body_html: document.html,
        markdown: body.to_owned(),
        source_path: path.to_owned(),
        assets,
        terms,
    })
}

/// The terms of the taxonomy `name` in the front matter of an entry: the tags for `tags`, or the
/// field `name` of the data, which must be a list of strings. A missing field has no terms.
fn entry_terms(
    name: &str,
    tags: &[String],
    data: &serde_json::Map<String, serde_json::Value>,
) -> std::result::Result<Vec<String>, String> {
    use serde_json::Value;
    if name == "tags" {
        return Ok(tags.to_vec());
    }
    let invalid = || format!("the taxonomy field {name} must be a list of strings");
    match data.get(name) {
        None | Some(Value::Null) => Ok(vec![]),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| item.as_str().map(str::to_owned).ok_or_else(invalid))
            .collect(),
        Some(_) => Err(invalid()),
    }
}

/// The terms of every taxonomy, from the entries in the build, sorted by name.
///
/// Two spellings of a term with the same URL segment in different files, such as `Rust` and
/// `rust`, fail with the file of the second spelling.
fn collect_terms(
    config: &RussetConfig,
    entries: &[ContentEntry],
) -> Result<BTreeMap<(String, String), Vec<Term>>> {
    let mut all = BTreeMap::new();
    for collection in &config.collections {
        for taxonomy in &collection.taxonomies {
            let mut terms: BTreeMap<&str, Term> = BTreeMap::new();
            let tagged = entries.iter().filter(|e| e.collection == collection.name);
            for entry in tagged {
                for link in entry.terms.get(&taxonomy.name).into_iter().flatten() {
                    let term = terms.entry(&link.slug).or_insert_with(|| Term {
                        name: link.name.clone(),
                        slug: link.slug.clone(),
                        permalink: link.permalink.clone(),
                        count: 0,
                    });
                    if term.name != link.name {
                        let error = spellings(taxonomy, &term.name, &link.name, &term.permalink);
                        return Err(BuildError::content(&entry.source_path, error));
                    }
                    term.count += 1;
                }
            }
            let mut terms: Vec<Term> = terms.into_values().collect();
            terms.sort_by(|a, b| {
                (a.name.to_lowercase(), &a.name).cmp(&(b.name.to_lowercase(), &b.name))
            });
            all.insert((collection.name.clone(), taxonomy.name.clone()), terms);
        }
    }
    Ok(all)
}

/// Returns the files next to the `index.md` of a page bundle, except Markdown and hidden files.
fn bundle_assets(index: &Path) -> Result<Vec<PathBuf>> {
    let Some(directory) = index.parent() else {
        return Ok(vec![]);
    };
    let mut assets = vec![];
    for entry in fs::read_dir(directory).map_err(|e| BuildError::file(directory, e))? {
        let entry = entry.map_err(|e| BuildError::file(directory, e))?;
        let path = entry.path();
        let file_type = entry.file_type().map_err(|e| BuildError::file(&path, e))?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if file_type.is_file()
            && !name.starts_with('.')
            && path.extension().is_none_or(|extension| extension != "md")
        {
            assets.push(path);
        }
    }
    assets.sort();
    Ok(assets)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site(files: &[(&str, &str)]) -> (tempfile::TempDir, RussetConfig) {
        let temp = tempfile::tempdir().unwrap();
        for (path, content) in files {
            let path = temp.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, content).unwrap();
        }
        let mut config = RussetConfig::default();
        config.collection(MarkdownCollection::new("blog"));
        (temp, config)
    }

    fn discover(files: &[(&str, &str)], drafts: bool) -> Result<ContentRepository> {
        let (temp, config) = site(files);
        ContentRepository::discover(temp.path(), &config, drafts)
    }

    #[test]
    fn reads_entries_with_metadata_and_permalinks() {
        let (temp, config) = site(&[
            (
                "content/blog/Hello World.md",
                "---\ntitle: Hello\ndate: 2020-01-01\ntags: [rust]\ncustom: yes\nextra:\n  author: Adam\n---\n**Bold**",
            ),
            ("content/blog/_index.md", "ignored"),
            ("content/blog/notes.txt", "ignored"),
        ]);
        let repo = ContentRepository::discover(temp.path(), &config, false).unwrap();
        assert_eq!(repo.all().len(), 1);
        assert_eq!(repo.collections(), BTreeSet::from(["blog"]));
        let entry = repo.find("blog", "hello-world").unwrap();
        assert_eq!(entry.permalink, "/blog/hello-world/");
        assert_eq!(entry.template, "russet::post");
        let data: &Metadata = entry.data().unwrap();
        assert_eq!(data["custom"], "yes");
        assert_eq!(data["extra"]["author"], "Adam");
        let page = serde_json::to_value(entry).unwrap();
        assert_eq!(page["data"]["extra"]["author"], "Adam");
        assert!(page.get("body_html").is_none());
        assert!(entry.body_html.contains("<strong>Bold</strong>"));
        assert_eq!(repo.tagged("blog", "rust").len(), 1);
        assert!(repo.tagged("blog", "php").is_empty());
        assert!(repo.find("blog", "missing").is_none());
    }

    #[derive(Debug, serde::Deserialize, Serialize)]
    struct Post {
        author: String,
    }

    #[test]
    fn typed_collections_check_every_file() {
        let (temp, mut config) = site(&[
            (
                "content/blog/good.md",
                "---\ntitle: Good\nauthor: Adam\n---\n",
            ),
            ("content/blog/bad.md", "---\ntitle: Bad\n---\n"),
        ]);
        config.collections[0] = MarkdownCollection::new("blog").front_matter::<Post>();
        let error = ContentRepository::discover(temp.path(), &config, false)
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("bad.md") && error.contains("missing field `author`"),
            "{error}"
        );
        fs::remove_file(temp.path().join("content/blog/bad.md")).unwrap();
        let repo = ContentRepository::discover(temp.path(), &config, false).unwrap();
        let entry = repo.find("blog", "good").unwrap();
        assert_eq!(entry.data::<Post>().unwrap().author, "Adam");
        assert!(entry.data::<Metadata>().is_none());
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
    fn a_page_bundle_takes_its_slug_and_files_from_its_directory() {
        let repo = discover(
            &[
                (
                    "content/blog/My Essay/index.md",
                    "---\ntitle: Essay\n---\n# Intro\n\nSome words here.\n\n![Photo](photo.jpg)",
                ),
                ("content/blog/My Essay/photo.jpg", "jpg"),
                ("content/blog/My Essay/.DS_Store", "hidden"),
                ("content/blog/My Essay/notes.md", "---\ntitle: Notes\n---\n"),
            ],
            false,
        )
        .unwrap();
        let essay = repo.find("blog", "my-essay").unwrap();
        assert_eq!(essay.permalink, "/blog/my-essay/");
        assert_eq!(essay.assets.len(), 1);
        assert!(essay.asset("photo.jpg").is_some());
        assert!(essay.asset("notes.md").is_none());
        assert_eq!(essay.toc[0].id, "intro");
        assert_eq!(essay.word_count, 5, "with the image text");
        assert_eq!(essay.reading_time, 1);
        assert!(repo.find("blog", "notes").is_some());
    }

    #[test]
    fn path_collections_take_the_url_from_the_directory() {
        let (temp, mut config) = site(&[
            ("content/docs/intro.md", "---\ntitle: Intro\n---\nHello"),
            (
                "content/docs/CLI/Install Guide.md",
                "---\ntitle: Install\n---\n",
            ),
            (
                "content/docs/contracts/reference/index.md",
                "---\ntitle: Reference\n---\n",
            ),
            (
                "content/docs/contracts/storage.md",
                "---\ntitle: Storage\nslug: contracts/state\n---\n",
            ),
        ]);
        config.collections[0] = MarkdownCollection::new("docs").permalink("/docs/{path}/");
        let repo = ContentRepository::discover(temp.path(), &config, false).unwrap();
        let mut permalinks: Vec<_> = repo.all().iter().map(|e| e.permalink.as_str()).collect();
        permalinks.sort_unstable();
        assert_eq!(
            permalinks,
            [
                "/docs/cli/install-guide/",
                "/docs/contracts/reference/",
                "/docs/contracts/state/",
                "/docs/intro/",
            ]
        );
        assert_eq!(repo.find("docs", "intro").unwrap().markdown, "Hello");
        assert!(repo.find("docs", "contracts/reference").is_some());
    }

    #[test]
    fn a_root_index_is_the_start_of_a_path_collection() {
        let (temp, mut config) = site(&[("content/docs/index.md", "---\ntitle: Home\n---\n")]);
        config.collections[0] = MarkdownCollection::new("docs").permalink("/docs/{path}/");
        let repo = ContentRepository::discover(temp.path(), &config, false).unwrap();
        assert_eq!(repo.find("docs", "").unwrap().permalink, "/docs/");
    }

    #[test]
    fn terms_are_sorted_by_name_and_count_each_entry_once() {
        let (temp, mut config) = site(&[
            (
                "content/blog/a.md",
                "---\ntitle: A\ndate: 2020-01-01\ntags: [rust, Rust Tips, rust]\n---\n",
            ),
            (
                "content/blog/b.md",
                "---\ntitle: B\ndate: 2020-01-02\ntags: [axum, rust]\n---\n",
            ),
        ]);
        config.collections[0] = MarkdownCollection::new("blog").taxonomy("tags");
        let repo = ContentRepository::discover(temp.path(), &config, false).unwrap();
        let terms: Vec<_> = repo
            .terms("blog", "tags")
            .iter()
            .map(|term| (term.name.as_str(), term.permalink.as_str(), term.count))
            .collect();
        assert_eq!(
            terms,
            [
                ("axum", "/tags/axum/", 1),
                ("rust", "/tags/rust/", 2),
                ("Rust Tips", "/tags/rust-tips/", 1),
            ]
        );
        let rust: Vec<_> = repo
            .term_entries("blog", "tags", "rust")
            .iter()
            .map(|entry| entry.slug.as_str())
            .collect();
        assert_eq!(rust, ["b", "a"]);
        assert!(repo.terms("blog", "categories").is_empty());
    }

    #[test]
    fn bundle_files_need_a_directory_permalink() {
        let (temp, mut config) = site(&[
            ("content/blog/post/index.md", "---\ntitle: Post\n---\n"),
            ("content/blog/post/photo.jpg", "jpg"),
        ]);
        config.collections[0] = MarkdownCollection::new("blog").permalink("/blog/{slug}.html");
        let error = ContentRepository::discover(temp.path(), &config, false)
            .unwrap_err()
            .to_string();
        assert!(error.contains("{slug}/"), "{error}");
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
            ContentRepository::discover(temp.path(), &config, false),
            Err(BuildError::Symlink(_))
        ));
    }
}
