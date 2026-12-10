use crate::{Result, StaticSiteConfig, err};
use chrono::{NaiveDate, Utc};
use pulldown_cmark::{Event, Options, Parser, html};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};
use walkdir::WalkDir;

#[derive(Debug, Clone, Serialize)]
pub struct ContentEntry {
    pub collection: String,
    pub slug: String,
    pub title: String,
    pub description: Option<String>,
    pub permalink: String,
    pub date: Option<NaiveDate>,
    pub updated: Option<NaiveDate>,
    pub draft: bool,
    pub tags: Vec<String>,
    pub metadata: BTreeMap<String, serde_json::Value>,
    pub template: String,
    #[serde(skip_serializing)]
    pub body_html: String,
    #[serde(skip_serializing)]
    pub source_path: PathBuf,
}
#[derive(Deserialize)]
struct Matter {
    title: String,
    description: Option<String>,
    date: Option<NaiveDate>,
    updated: Option<NaiveDate>,
    slug: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    tags: Vec<String>,
    template: Option<String>,
    #[serde(default)]
    extra: BTreeMap<String, serde_json::Value>,
    #[serde(flatten)]
    rest: BTreeMap<String, serde_json::Value>,
}
#[derive(Debug, Clone, Default)]
pub struct ContentRepository {
    entries: std::sync::Arc<Vec<ContentEntry>>,
    names: std::sync::Arc<BTreeSet<String>>,
}
impl ContentRepository {
    pub fn discover(
        base: &Path,
        config: &StaticSiteConfig,
        prefix: &str,
        drafts: bool,
    ) -> Result<Self> {
        let mut entries = Vec::new();
        let mut keys = BTreeSet::new();
        let today = Utc::now().date_naive();
        for c in &config.collections {
            let root = base.join(&c.directory);
            for file in WalkDir::new(&root).sort_by_file_name() {
                let file = file.map_err(|e| err(format!("{}: {e}", root.display())))?;
                if file.file_type().is_symlink() {
                    return Err(err(format!(
                        "symlink in content: {}",
                        file.path().display()
                    )));
                }
                if !file.file_type().is_file()
                    || file.path().extension().and_then(|s| s.to_str()) != Some("md")
                    || file.file_name() == "_index.md"
                {
                    continue;
                }
                let path = file.path();
                let source = std::fs::read_to_string(path)?;
                let (matter, body) =
                    parse(&source).map_err(|e| err(format!("{}: {e}", path.display())))?;
                let slug = matter.slug.unwrap_or_else(|| {
                    slugify(path.file_stem().unwrap().to_string_lossy().as_ref())
                });
                if !valid_slug(&slug) {
                    return Err(err(format!("{}: invalid slug {slug}", path.display())));
                }
                if matter.title.trim().is_empty() {
                    return Err(err(format!("{}: empty title", path.display())));
                }
                if !keys.insert((c.name.clone(), slug.clone())) {
                    return Err(err(format!("{}: duplicate slug {slug}", path.display())));
                }
                let published = !matter.draft && matter.date.is_none_or(|date| date <= today);
                if !drafts && !published {
                    continue;
                }
                let options = Options::ENABLE_TABLES
                    | Options::ENABLE_STRIKETHROUGH
                    | Options::ENABLE_TASKLISTS
                    | Options::ENABLE_FOOTNOTES;
                let parser = Parser::new_ext(body, options).map(|event| match event {
                    Event::Html(text) | Event::InlineHtml(text) if !c.raw_html => Event::Text(text),
                    Event::Start(pulldown_cmark::Tag::Link {
                        link_type,
                        dest_url,
                        title,
                        id,
                    }) if !safe_link(&dest_url) => Event::Start(pulldown_cmark::Tag::Link {
                        link_type,
                        dest_url: "#".into(),
                        title,
                        id,
                    }),
                    Event::Start(pulldown_cmark::Tag::Image {
                        link_type,
                        dest_url,
                        title,
                        id,
                    }) if !safe_link(&dest_url) => Event::Start(pulldown_cmark::Tag::Image {
                        link_type,
                        dest_url: "#".into(),
                        title,
                        id,
                    }),
                    other => other,
                });
                let mut body_html = String::new();
                html::push_html(&mut body_html, parser);
                let mut metadata = matter.rest;
                metadata.extend(matter.extra);
                entries.push(ContentEntry {
                    collection: c.name.clone(),
                    permalink: format!(
                        "{prefix}{}",
                        crate::output_path(&c.permalink.replace("{slug}", &slug))?.0
                    ),
                    slug,
                    title: matter.title,
                    description: matter.description,
                    date: matter.date,
                    updated: matter.updated,
                    draft: !published,
                    tags: matter.tags,
                    metadata,
                    template: matter.template.unwrap_or_else(|| c.template.clone()),
                    body_html,
                    source_path: path.to_owned(),
                });
            }
        }
        entries.sort_by(|a, b| {
            b.date
                .cmp(&a.date)
                .then(a.collection.cmp(&b.collection))
                .then(a.slug.cmp(&b.slug))
        });
        Ok(Self {
            entries: entries.into(),
            names: config
                .collections
                .iter()
                .map(|c| c.name.clone())
                .collect::<BTreeSet<_>>()
                .into(),
        })
    }
    pub fn collections(&self) -> BTreeSet<&str> {
        self.names.iter().map(String::as_str).collect()
    }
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
    pub fn tagged(&self, collection: &str, tag: &str) -> Vec<&ContentEntry> {
        self.entries(collection)
            .into_iter()
            .filter(|e| e.tags.iter().any(|t| t == tag))
            .collect()
    }
    pub fn all(&self) -> &[ContentEntry] {
        &self.entries
    }
}
fn safe_link(link: &str) -> bool {
    let cleaned: String = link
        .chars()
        .filter(|c| !c.is_ascii_control() && !c.is_whitespace())
        .collect();
    !cleaned.split_once(':').is_some_and(|(scheme, _)| {
        !scheme.contains('/')
            && !matches!(
                scheme.to_ascii_lowercase().as_str(),
                "http" | "https" | "mailto"
            )
    })
}
pub(crate) fn valid_slug(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
fn slugify(s: &str) -> String {
    use laravel::str::Str;
    s.slug()
}

fn parse(source: &str) -> Result<(Matter, &str)> {
    let mut lines = source.split_inclusive('\n');
    let first = lines.next().unwrap_or("").trim();
    if first != "+++" && first != "---" {
        return Err(err("expected TOML (+++) or YAML (---) front matter"));
    }
    let start = source.len() - lines.clone().map(str::len).sum::<usize>();
    let mut end = start;
    for line in lines {
        if line.trim() == first {
            let raw = &source[start..end];
            let matter = if first == "+++" {
                // Convert TOML native date values to strings for Serde's date representation.
                let data: toml::Value = toml::from_str(raw).map_err(|e| err(e.to_string()))?;
                let mut data = data;
                if let Some(table) = data.as_table_mut() {
                    for key in ["date", "updated"] {
                        if let Some(toml::Value::Datetime(date)) = table.get(key) {
                            table.insert(key.into(), toml::Value::String(date.to_string()));
                        }
                    }
                }
                data.try_into()
                    .map_err(|e: toml::de::Error| err(e.to_string()))?
            } else {
                serde_yaml_ng::from_str(raw).map_err(|e| err(e.to_string()))?
            };
            return Ok((matter, &source[end + line.len()..]));
        }
        end += line.len();
    }
    Err(err("unclosed front matter"))
}
