//! The sitemap and the RSS feeds.
use crate::{
    ContentEntry, ContentRepository, ExportTarget, MarkdownCollection,
    export::NOT_FOUND_PAGE,
    paths::{is_page, output_path},
    site::SiteUrl,
};
use std::{collections::HashMap, fmt::Write};

/// The maximum number of items in one RSS feed.
const FEED_ITEMS: usize = 20;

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
/// Drafts, redirects, `/404.html` and files that are not HTML pages are left out.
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

/// Builds the RSS 2.0 feed of a collection from its newest dated entries.
pub(crate) fn rss(
    site: &SiteUrl,
    collection: &MarkdownCollection,
    content: &ContentRepository,
) -> String {
    let index = collection
        .index
        .as_ref()
        .and_then(|(path, _)| output_path(path).ok())
        .map_or_else(|| "/".to_owned(), |(canonical, _)| canonical);
    let name = escape(&collection.name);
    let mut xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><rss version="2.0"><channel><title>{name}</title><link>{}</link><description>{name}</description>"#,
        escape(&site.absolute(&index)),
    );
    let dated = content
        .entries(&collection.name)
        .into_iter()
        .filter(|entry| !entry.draft)
        .filter_map(|entry| Some((entry, entry.date?.and_hms_opt(0, 0, 0)?)));
    for (entry, date) in dated.take(FEED_ITEMS) {
        let link = escape(&site.absolute(&entry.permalink));
        let _ = write!(
            xml,
            "<item><title>{}</title><link>{link}</link><guid>{link}</guid><description>{}</description><pubDate>{}</pubDate></item>",
            escape(&entry.title),
            escape(entry.description.as_deref().unwrap_or("")),
            date.and_utc().to_rfc2822(),
        );
    }
    xml.push_str("</channel></rss>");
    xml
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ExportSource, StaticSiteConfig};
    use std::fs;

    fn fixture() -> (StaticSiteConfig, ContentRepository, SiteUrl) {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("content/blog");
        fs::create_dir_all(&dir).unwrap();
        for (file, content) in [
            (
                "old.md",
                "---\ntitle: Old & <new>\ndescription: It's \"old\"\ndate: 2020-01-01\nupdated: 2020-06-01\n---\n",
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
        let mut config = StaticSiteConfig::default();
        config.collection(MarkdownCollection::new("blog").index("/blog", "blog"));
        let site = SiteUrl::parse("https://example.com/docs").unwrap();
        let content = ContentRepository::discover(temp.path(), &config, true).unwrap();
        (config, content, site)
    }

    fn target(path: &str) -> ExportTarget {
        let (canonical_path, output_path) = output_path(path).unwrap();
        ExportTarget {
            request_path: path.trim_end_matches('/').to_owned(),
            canonical_path,
            output_path,
            source: ExportSource::Route,
            redirect: None,
        }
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
        let targets = [
            target("/about"),
            target("/404.html"),
            target("/feed.json"),
            redirect,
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
        for excluded in ["404", "draft", "feed.json", "moved"] {
            assert!(!xml.contains(excluded), "{excluded}: {xml}");
        }
        assert!(xml.ends_with("</urlset>"));
    }

    #[test]
    fn rss_lists_dated_published_entries_newest_first() {
        let (config, content, site) = fixture();
        let xml = rss(&site, &config.collections[0], &content);
        assert!(xml.contains("<link>https://example.com/docs/blog/</link>"));
        let new = xml.find("<title>New</title>").unwrap();
        let old = xml.find("<title>Old &amp; &lt;new&gt;</title>").unwrap();
        assert!(new < old);
        assert!(xml.contains("<guid>https://example.com/docs/blog/old/</guid>"));
        assert!(xml.contains("<description>It&apos;s &quot;old&quot;</description>"));
        assert!(xml.contains("<pubDate>Wed, 1 Jan 2020 00:00:00 +0000</pubDate>"));
        assert!(!xml.contains("Undated") && !xml.contains("Draft"), "{xml}");
    }

    #[test]
    fn rss_has_at_most_twenty_items_and_links_to_the_root_without_an_index() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("content/blog");
        fs::create_dir_all(&dir).unwrap();
        for day in 1..=25 {
            let post = format!("---\ntitle: Post {day}\ndate: 2020-01-{day:02}\n---\n");
            fs::write(dir.join(format!("post-{day}.md")), post).unwrap();
        }
        let mut config = StaticSiteConfig::default();
        config.collection(MarkdownCollection::new("blog"));
        let site = SiteUrl::parse("https://example.com").unwrap();
        let content = ContentRepository::discover(temp.path(), &config, false).unwrap();
        let xml = rss(&site, &config.collections[0], &content);
        assert_eq!(xml.matches("<item>").count(), 20);
        assert!(xml.contains("<title>Post 25</title>") && !xml.contains("<title>Post 5</title>"));
        assert!(xml.contains("<channel><title>blog</title><link>https://example.com/</link>"));
    }
}
