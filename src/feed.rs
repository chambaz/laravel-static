//! The sitemap and the RSS and Atom feeds.
use crate::{
    ContentEntry, ContentRepository, ExportTarget, MarkdownCollection, Result,
    export::NOT_FOUND_PAGE,
    links::Linker,
    paths::{is_page, output_path},
    site::SiteUrl,
};
use jiff::{ZonedDateTime, civil::Date};
use std::{collections::HashMap, fmt::Write};

/// The maximum number of entries in one feed.
const FEED_ENTRIES: usize = 20;

/// A feed of the newest entries of a collection.
///
/// The `id` of an Atom feed is its own URL, so a feed reader keeps its entries when the listing
/// page moves.
///
/// Each item has the title, the description and the full content of an entry. Entries without a
/// date are left out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Feed {
    pub(crate) path: String,
    format: Format,
    title: Option<String>,
    description: Option<String>,
    author: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Format {
    Rss,
    Atom,
}

impl Feed {
    /// An RSS 2.0 feed at `path`, such as `/rss.xml`.
    pub fn rss(path: impl Into<String>) -> Self {
        Self::new(path.into(), Format::Rss)
    }

    /// An Atom feed at `path`, such as `/atom.xml`.
    pub fn atom(path: impl Into<String>) -> Self {
        Self::new(path.into(), Format::Atom)
    }

    fn new(path: String, format: Format) -> Self {
        Self {
            path,
            format,
            title: None,
            description: None,
            author: None,
        }
    }

    /// Sets the title of the feed. The default is `APP_NAME`.
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Sets the description of the feed. The default is the title.
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Sets the author of an Atom feed. The default is `APP_NAME`.
    pub fn author(mut self, author: impl Into<String>) -> Self {
        self.author = Some(author.into());
        self
    }

    pub(crate) fn content_type(&self) -> &'static str {
        match self.format {
            Format::Rss => "application/rss+xml; charset=utf-8",
            Format::Atom => "application/atom+xml; charset=utf-8",
        }
    }

    /// Builds the feed of a collection. `is_file` tells links to files, such as `LICENSE`, from
    /// links to pages, as [`Linker`] does.
    pub(crate) fn render(
        &self,
        site: &SiteUrl,
        app_name: &str,
        collection: &MarkdownCollection,
        content: &ContentRepository,
        is_file: &(dyn Fn(&str) -> bool + Sync),
    ) -> Result<String> {
        let linker = Linker::new(site, is_file);
        let title = self.title.as_deref().unwrap_or(app_name);
        let author = self.author.as_deref().unwrap_or(app_name);
        let description = self.description.as_deref().unwrap_or(title);
        let home = collection
            .index
            .as_ref()
            .and_then(|(path, _)| output_path(path).ok())
            .map_or_else(|| "/".to_owned(), |(canonical, _)| canonical);
        let entries: Vec<_> = content
            .entries(&collection.name)
            .into_iter()
            .filter(|entry| !entry.draft)
            .filter_map(|entry| Some((entry, entry.date?)))
            .take(FEED_ENTRIES)
            .collect();
        let feed = FeedInfo {
            title: &escape(title),
            description: &escape(description),
            author: &escape(author),
            home: &escape(&site.absolute(&home)),
            url: &escape(&site.absolute(&self.path)),
        };
        let mut xml = String::new();
        match self.format {
            Format::Rss => {
                rss_header(&mut xml, &feed);
                for (entry, date) in entries {
                    rss_item(&mut xml, site, &linker, entry, date)?;
                }
                xml.push_str("</channel></rss>");
            }
            Format::Atom => {
                let updated = entries
                    .iter()
                    .map(|(entry, date)| entry.updated.unwrap_or(*date))
                    .max()
                    .unwrap_or_else(|| ZonedDateTime::now().date());
                atom_header(&mut xml, &feed, updated);
                for (entry, date) in entries {
                    atom_entry(&mut xml, site, &linker, entry, date)?;
                }
                xml.push_str("</feed>");
            }
        }
        Ok(xml)
    }
}

impl From<&str> for Feed {
    /// An RSS feed at the path.
    fn from(path: &str) -> Self {
        Self::rss(path)
    }
}

impl From<String> for Feed {
    /// An RSS feed at the path.
    fn from(path: String) -> Self {
        Self::rss(path)
    }
}

/// The escaped values of the feed header.
struct FeedInfo<'a> {
    title: &'a str,
    description: &'a str,
    author: &'a str,
    home: &'a str,
    url: &'a str,
}

/// The escaped values of one entry.
struct Item {
    title: String,
    description: String,
    link: String,
    content: String,
}

impl Item {
    /// The content has absolute links, because a feed reader shows it outside the site.
    fn new(site: &SiteUrl, linker: &Linker<'_>, entry: &ContentEntry) -> Result<Self> {
        let content = linker.absolutize(&entry.permalink, &entry.body_html)?;
        Ok(Self {
            title: escape(&entry.title),
            description: escape(entry.description.as_deref().unwrap_or("")),
            link: escape(&site.absolute(&entry.permalink)),
            content: escape(&content),
        })
    }
}

fn rss_header(xml: &mut String, feed: &FeedInfo<'_>) {
    let _ = write!(
        xml,
        r#"<?xml version="1.0" encoding="UTF-8"?><rss version="2.0" xmlns:atom="http://www.w3.org/2005/Atom" xmlns:content="http://purl.org/rss/1.0/modules/content/"><channel><title>{}</title><link>{}</link><description>{}</description><atom:link href="{}" rel="self" type="application/rss+xml"/>"#,
        feed.title, feed.home, feed.description, feed.url
    );
}

fn rss_item(
    xml: &mut String,
    site: &SiteUrl,
    linker: &Linker<'_>,
    entry: &ContentEntry,
    date: Date,
) -> Result<()> {
    let item = Item::new(site, linker, entry)?;
    // RFC 2822, at midnight UTC: `Wed, 1 Jan 2020 00:00:00 +0000`.
    let date = date.strftime("%a, %-d %b %Y 00:00:00 +0000");
    let _ = write!(
        xml,
        "<item><title>{}</title><link>{}</link><guid>{}</guid><description>{}</description><content:encoded>{}</content:encoded><pubDate>{date}</pubDate></item>",
        item.title, item.link, item.link, item.description, item.content
    );
    Ok(())
}

fn atom_header(xml: &mut String, feed: &FeedInfo<'_>, updated: Date) {
    let _ = write!(
        xml,
        r#"<?xml version="1.0" encoding="UTF-8"?><feed xmlns="http://www.w3.org/2005/Atom"><title>{}</title><subtitle>{}</subtitle><link href="{}"/><link href="{}" rel="self" type="application/atom+xml"/><id>{}</id><updated>{}</updated><author><name>{}</name></author>"#,
        feed.title,
        feed.description,
        feed.home,
        feed.url,
        feed.url,
        timestamp(updated),
        feed.author
    );
}

fn atom_entry(
    xml: &mut String,
    site: &SiteUrl,
    linker: &Linker<'_>,
    entry: &ContentEntry,
    date: Date,
) -> Result<()> {
    let item = Item::new(site, linker, entry)?;
    let _ = write!(
        xml,
        r#"<entry><title>{}</title><link href="{}"/><id>{}</id><published>{}</published><updated>{}</updated>"#,
        item.title,
        item.link,
        item.link,
        timestamp(date),
        timestamp(entry.updated.unwrap_or(date)),
    );
    if !item.description.is_empty() {
        let _ = write!(xml, "<summary>{}</summary>", item.description);
    }
    let _ = write!(
        xml,
        r#"<content type="html">{}</content></entry>"#,
        item.content
    );
    Ok(())
}

/// An RFC 3339 timestamp at midnight UTC.
fn timestamp(date: Date) -> String {
    format!("{date}T00:00:00Z")
}

/// Escapes text for XML and removes characters that XML 1.0 does not allow.
fn escape(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => output.push_str("&amp;"),
            '<' => output.push_str("&lt;"),
            '>' => output.push_str("&gt;"),
            '"' => output.push_str("&quot;"),
            '\'' => output.push_str("&apos;"),
            '\t'
            | '\n'
            | '\r'
            | '\u{20}'..='\u{d7ff}'
            | '\u{e000}'..='\u{fffd}'
            | '\u{10000}'.. => {
                output.push(c);
            }
            _ => {}
        }
    }
    output
}

/// Builds `sitemap.xml` from the exported pages.
///
/// Drafts, redirects, pages marked `noindex`, `/404.html` and files that are not HTML pages are
/// left out.
pub(crate) fn sitemap(
    site: &SiteUrl,
    targets: &[ExportTarget],
    content: &ContentRepository,
) -> String {
    let entries: HashMap<&str, &ContentEntry> = content
        .all()
        .iter()
        .map(|entry| (entry.permalink.as_str(), entry))
        .collect();
    let mut xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?><urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">"#,
    );
    for target in targets {
        if target.request_path == NOT_FOUND_PAGE
            || target.redirect.is_some()
            || target.noindex
            || !is_page(&target.output_path)
        {
            continue;
        }
        let entry = entries.get(target.canonical_path.as_str());
        if entry.is_some_and(|e| e.draft) {
            continue;
        }
        let location = escape(&site.absolute(&target.canonical_path));
        let _ = write!(xml, "<url><loc>{location}</loc>");
        if let Some(date) = entry.and_then(|e| e.updated.or(e.date)) {
            let _ = write!(xml, "<lastmod>{date}</lastmod>");
        }
        xml.push_str("</url>");
    }
    xml.push_str("</urlset>");
    xml
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ExportSource, RussetConfig};
    use std::fs;

    fn fixture() -> (RussetConfig, ContentRepository, SiteUrl) {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("content/blog");
        fs::create_dir_all(&dir).unwrap();
        for (file, content) in [
            (
                "old.md",
                "---\ntitle: Old & <new>\ndescription: It's \"old\"\ndate: 2020-01-01\nupdated: 2020-06-01\n---\nSee [the new post](/blog/new) and ![a photo](photo.jpg).",
            ),
            ("new.md", "---\ntitle: New\ndate: 2021-02-03\n---\n"),
            ("undated.md", "---\ntitle: Undated\n---\n"),
            (
                "draft.md",
                "---\ntitle: Draft\ndate: 2022-01-01\ndraft: true\n---\n",
            ),
        ] {
            fs::write(dir.join(file), content).unwrap();
        }
        let mut config = RussetConfig::default();
        config.collection(MarkdownCollection::new("blog").index("/blog", "blog"));
        let site = SiteUrl::parse("https://example.com/docs").unwrap();
        let content = ContentRepository::discover(temp.path(), &config, true).unwrap();
        (config, content, site)
    }

    fn target(path: &str) -> ExportTarget {
        ExportTarget::new(path, ExportSource::Route).unwrap()
    }

    #[test]
    fn escapes_markup_and_drops_invalid_characters() {
        assert_eq!(
            escape("a&b<c>d\"e'f\u{0}\u{b}g\u{fffe}\n"),
            "a&amp;b&lt;c&gt;d&quot;e&apos;fg\n"
        );
        assert_eq!(escape("caf\u{e9} \u{1f600}"), "caf\u{e9} \u{1f600}");
    }

    #[test]
    fn sitemap_lists_published_pages_with_known_dates() {
        let (_, content, site) = fixture();
        let mut redirect = target("/moved");
        redirect.redirect = Some("/about/".into());
        let mut hidden = target("/hidden");
        hidden.noindex = true;
        let targets = [
            target("/about"),
            target("/404.html"),
            target("/feed.json"),
            redirect,
            hidden,
            target("/blog/old/"),
            target("/blog/new/"),
            target("/blog/draft/"),
        ];
        let xml = sitemap(&site, &targets, &content);
        assert!(xml.contains("<url><loc>https://example.com/docs/about/</loc></url>"));
        assert!(xml.contains(
            "<loc>https://example.com/docs/blog/old/</loc><lastmod>2020-06-01</lastmod>"
        ));
        assert!(xml.contains(
            "<loc>https://example.com/docs/blog/new/</loc><lastmod>2021-02-03</lastmod>"
        ));
        for excluded in ["404", "draft", "feed.json", "moved", "hidden"] {
            assert!(!xml.contains(excluded), "{excluded}: {xml}");
        }
        assert!(xml.ends_with("</urlset>"));
    }

    #[test]
    fn rss_lists_dated_published_entries_newest_first_with_content() {
        let (config, content, site) = fixture();
        let feed = Feed::rss("/rss.xml").title("Blog");
        let xml = feed
            .render(&site, "App", &config.collections[0], &content, &|_| false)
            .unwrap();
        assert!(xml.contains("<title>Blog</title><link>https://example.com/docs/blog/</link><description>Blog</description>"), "{xml}");
        assert!(xml.contains(r#"<atom:link href="https://example.com/docs/rss.xml" rel="self""#));
        let new = xml.find("<title>New</title>").unwrap();
        let old = xml.find("<title>Old &amp; &lt;new&gt;</title>").unwrap();
        assert!(new < old);
        assert!(xml.contains("<guid>https://example.com/docs/blog/old/</guid>"));
        assert!(xml.contains("<description>It&apos;s &quot;old&quot;</description>"));
        assert!(xml.contains("<pubDate>Wed, 1 Jan 2020 00:00:00 +0000</pubDate>"));
        assert!(
            xml.contains("href=&quot;https://example.com/docs/blog/new/&quot;"),
            "{xml}"
        );
        assert!(
            xml.contains("src=&quot;https://example.com/docs/blog/old/photo.jpg&quot;"),
            "{xml}"
        );
        assert!(!xml.contains("Undated") && !xml.contains("Draft"), "{xml}");
    }

    #[test]
    fn atom_has_the_required_elements() {
        let (config, content, site) = fixture();
        let feed = Feed::atom("/blog/atom.xml").description("Notes");
        let xml = feed
            .render(&site, "App", &config.collections[0], &content, &|_| false)
            .unwrap();
        for expected in [
            r#"<feed xmlns="http://www.w3.org/2005/Atom"><title>App</title><subtitle>Notes</subtitle>"#,
            r#"<link href="https://example.com/docs/blog/atom.xml" rel="self" type="application/atom+xml"/>"#,
            "<id>https://example.com/docs/blog/atom.xml</id><updated>2021-02-03T00:00:00Z</updated>",
            "<author><name>App</name></author>",
            "<published>2020-01-01T00:00:00Z</published><updated>2020-06-01T00:00:00Z</updated><summary>",
            r#"<content type="html">"#,
        ] {
            assert!(xml.contains(expected), "{expected}\n{xml}");
        }
        assert_eq!(feed.content_type(), "application/atom+xml; charset=utf-8");
    }

    #[test]
    fn feeds_have_at_most_twenty_entries_and_link_to_the_root_without_an_index() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("content/blog");
        fs::create_dir_all(&dir).unwrap();
        for day in 1..=25 {
            let post = format!("---\ntitle: Post {day}\ndate: 2020-01-{day:02}\n---\n");
            fs::write(dir.join(format!("post-{day}.md")), post).unwrap();
        }
        let mut config = RussetConfig::default();
        config.collection(MarkdownCollection::new("blog"));
        let site = SiteUrl::parse("https://example.com").unwrap();
        let content = ContentRepository::discover(temp.path(), &config, false).unwrap();
        let xml = Feed::from("/rss.xml")
            .render(&site, "App", &config.collections[0], &content, &|_| false)
            .unwrap();
        assert_eq!(xml.matches("<item>").count(), 20);
        assert!(xml.contains("<title>Post 25</title>") && !xml.contains("<title>Post 5</title>"));
        assert!(xml.contains("<channel><title>App</title><link>https://example.com/</link>"));
    }
}
