//! Links in exported HTML: rewriting them for the published site, and collecting them.
//!
//! An application writes links for its own router, such as `/about` or
//! `https://example.com/about`. The published site serves that page at `/about/`, below the
//! deployment prefix. Each link to the site is rewritten to the published URL.
use crate::{BuildError, Result, paths::published_path, site::SiteUrl};
use lol_html::{RewriteStrSettings, element, rewrite_str};
use std::{cell::RefCell, collections::HashSet};
use url::Url;

/// The attributes that hold one URL.
const URL_ATTRIBUTES: [&str; 4] = ["href", "src", "poster", "action"];

/// The links of one page to other paths of the site, and the ids that links can point to.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct PageLinks {
    /// Site paths from `<a href>`, such as `/about/`. These are pages that a crawl can export.
    pub anchors: Vec<String>,
    /// Site paths from all other links except form actions, such as `/css/site.css`.
    pub resources: Vec<String>,
    /// The site path and the decoded fragment of each `<a href>` with a fragment, such as
    /// `("/about/", "team")` for `/about#team`. A link such as `#team` has the path of the page.
    pub fragments: Vec<(String, String)>,
    /// The `id` attributes of the page, and the `name` attributes of its `<a>` elements.
    pub ids: HashSet<String>,
    /// True if the page has `<meta name="robots">` with `noindex`.
    pub noindex: bool,
}

#[derive(Clone, Copy)]
enum Kind {
    Anchor,
    Resource,
    /// A form action. It is rewritten but not collected, because a static site has no forms.
    Action,
}

/// A link to the site, resolved from the page that contains it.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct SiteLink {
    /// The published URL path without the deployment prefix, such as `/about/`.
    pub path: String,
    /// The value to write in the published page.
    pub published: String,
    /// The decoded fragment, such as `team` for `/about#team`.
    pub fragment: Option<String>,
}

/// The form of a rewritten link.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Form {
    /// An absolute link stays absolute, and a relative link becomes a path.
    Keep,
    /// Every link becomes an absolute URL.
    Absolute,
}

/// Rewrites links for the published site.
pub(crate) struct Linker<'a> {
    site: &'a SiteUrl,
    /// Returns true if a decoded site path, such as `LICENSE` for `/LICENSE`, is a file of the
    /// output. A link to such a file keeps its path, even without a file extension.
    is_file: &'a (dyn Fn(&str) -> bool + Sync),
}

impl<'a> Linker<'a> {
    pub(crate) fn new(site: &'a SiteUrl, is_file: &'a (dyn Fn(&str) -> bool + Sync)) -> Self {
        Self { site, is_file }
    }

    /// The URL of a page at the published path `page`, such as `/blog/post/`.
    fn page_url(&self, page: &str) -> Option<Url> {
        Url::parse(&format!("{}{page}", self.site.origin())).ok()
    }

    /// The published path of a path of the application: `/about` becomes `/about/`, and a file
    /// keeps its path.
    fn published_path(&self, path: &str) -> String {
        if self.is_file(path) {
            path.to_owned()
        } else {
            published_path(path)
        }
    }

    /// Returns true if the site path `path`, such as `/LICENSE`, is a file of the output.
    pub(crate) fn is_file(&self, path: &str) -> bool {
        let file = path.trim_start_matches('/');
        !path.ends_with('/') && !file.is_empty() && (self.is_file)(&decode(file))
    }

    /// Resolves `link` from the page at the published path `page`, such as `/blog/post/`.
    ///
    /// Returns `None` for a link to another site, for a link without a path, such as `#top`,
    /// and for a scheme such as `mailto:`.
    pub(crate) fn resolve(&self, page: &str, link: &str) -> Option<SiteLink> {
        self.resolve_from(&self.page_url(page)?, link, Form::Keep)
    }

    fn resolve_from(&self, base: &Url, link: &str, form: Form) -> Option<SiteLink> {
        let link = link.trim();
        if link.is_empty() || link.starts_with(['#', '?']) {
            return None;
        }
        let url = base.join(link).ok()?;
        if url.origin().ascii_serialization() != self.site.origin() {
            return None;
        }
        let path = self.published_path(url.path());
        let is_absolute = link.starts_with("//") || Url::parse(link).is_ok();
        let mut published = if is_absolute || form == Form::Absolute {
            self.site.origin()
        } else {
            String::new()
        };
        published.push_str(self.site.prefix());
        published.push_str(&path);
        if let Some(query) = url.query() {
            published.push('?');
            published.push_str(query);
        }
        if let Some(fragment) = url.fragment() {
            published.push('#');
            published.push_str(fragment);
        }
        let fragment = url.fragment().map(decode);
        Some(SiteLink {
            path,
            published,
            fragment,
        })
    }

    /// Rewrites the site links of the HTML page at the published path `page`, and returns the
    /// page with its links.
    ///
    /// The attributes `href`, `src`, `poster`, `action` and `srcset` of all elements are
    /// rewritten. The `content` of a `<meta>` element is rewritten if it is an absolute URL of
    /// the site. Relative links resolve from `<base href>` if the page has one.
    pub(crate) fn rewrite(&self, page: &str, html: &str) -> Result<(String, PageLinks)> {
        self.rewrite_as(page, html, Form::Keep)
    }

    /// Rewrites the site links of an HTML fragment to absolute URLs, for use outside the site.
    pub(crate) fn absolutize(&self, page: &str, html: &str) -> Result<String> {
        Ok(self.rewrite_as(page, html, Form::Absolute)?.0)
    }

    fn rewrite_as(&self, page: &str, html: &str, form: Form) -> Result<(String, PageLinks)> {
        let failed = |reason: String| BuildError::Render {
            path: page.to_owned(),
            linked_from: None,
            reason: crate::RenderFailure::Body(reason),
        };
        let page_url = self
            .page_url(page)
            .ok_or_else(|| failed(format!("{page} is not a valid path")))?;
        let links = RefCell::new(PageLinks::default());
        // Relative links resolve from the page, or from `<base href>` after it.
        let base = RefCell::new(page_url.clone());
        let publish = |link: &str, kind: Kind| {
            let resolved = self.resolve_from(&base.borrow(), link, form)?;
            let mut links = links.borrow_mut();
            match kind {
                Kind::Anchor => {
                    if let Some(fragment) = resolved.fragment {
                        links.fragments.push((resolved.path.clone(), fragment));
                    }
                    links.anchors.push(resolved.path);
                }
                Kind::Resource => links.resources.push(resolved.path),
                Kind::Action => {}
            }
            Some(resolved.published)
        };
        let handler = element!("*", |element| {
            let tag = element.tag_name();
            if tag == "base"
                && let Some(href) = element.get_attribute("href")
            {
                // The base resolves from the page URL, so publish it before it changes the base.
                if let Some(published) = publish(&href, Kind::Action) {
                    element.set_attribute("href", &published)?;
                }
                if let Ok(url) = page_url.join(href.trim()) {
                    *base.borrow_mut() = url;
                }
                return Ok(());
            }
            if let Some(id) = element.get_attribute("id") {
                links.borrow_mut().ids.insert(id);
            }
            if tag == "a" {
                if let Some(name) = element.get_attribute("name") {
                    links.borrow_mut().ids.insert(name);
                }
                if let Some(fragment) = element
                    .get_attribute("href")
                    .as_deref()
                    .and_then(|href| href.strip_prefix('#'))
                    && !fragment.is_empty()
                {
                    let path = self.published_path(base.borrow().path());
                    links.borrow_mut().fragments.push((path, decode(fragment)));
                }
            }
            for name in URL_ATTRIBUTES {
                let Some(value) = element.get_attribute(name) else {
                    continue;
                };
                let kind = match (tag.as_str(), name) {
                    ("a", "href") => Kind::Anchor,
                    (_, "action") => Kind::Action,
                    _ => Kind::Resource,
                };
                if let Some(published) = publish(&value, kind) {
                    element.set_attribute(name, &published)?;
                }
            }
            if let Some(value) = element.get_attribute("srcset")
                && !value.contains("data:")
            {
                let candidates: Vec<String> = value
                    .split(',')
                    .map(|candidate| {
                        let candidate = candidate.trim();
                        let (url, descriptor) = candidate
                            .split_once(char::is_whitespace)
                            .unwrap_or((candidate, ""));
                        let url = publish(url, Kind::Resource).unwrap_or_else(|| url.to_owned());
                        format!("{url} {descriptor}").trim().to_owned()
                    })
                    .collect();
                element.set_attribute("srcset", &candidates.join(", "))?;
            }
            if tag == "meta"
                && element
                    .get_attribute("name")
                    .is_some_and(|name| name.eq_ignore_ascii_case("robots"))
                && element
                    .get_attribute("content")
                    .is_some_and(|content| content.to_ascii_lowercase().contains("noindex"))
            {
                links.borrow_mut().noindex = true;
            }
            if tag == "meta"
                && let Some(value) = element.get_attribute("content")
                && Url::parse(value.trim()).is_ok()
                && let Some(published) = publish(&value, Kind::Resource)
            {
                element.set_attribute("content", &published)?;
            }
            Ok(())
        });
        let settings = RewriteStrSettings::new().append_element_content_handler(handler);
        let html = rewrite_str(html, settings)
            .map_err(|error| failed(format!("HTML could not be parsed: {error}")))?;
        Ok((html, links.into_inner()))
    }
}

/// Decodes a percent-encoded path or fragment, such as `My%20Photo.png`.
pub(crate) fn decode(text: &str) -> String {
    percent_encoding::percent_decode_str(text)
        .decode_utf8_lossy()
        .into_owned()
}

/// Builds the page that is published for a route that redirects to the published URL `location`.
///
/// A script keeps the query and the fragment of the old URL, unless `location` has its own.
/// Without JavaScript, a meta refresh redirects without them.
pub(crate) fn redirect_page(location: &str) -> String {
    let url = location
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let script_url = serde_json::to_string(location)
        .unwrap_or_default()
        .replace("</", "<\\/");
    format!(
        r#"<!doctype html><html lang="en"><head><meta charset="utf-8"><title>Redirecting</title><meta name="robots" content="noindex"><link rel="canonical" href="{url}"><noscript><meta http-equiv="refresh" content="0; url={url}"></noscript><script>const to = new URL({script_url}, location.href); if (!to.search) to.search = location.search; if (!to.hash) to.hash = location.hash; location.replace(to.href);</script></head><body><a href="{url}">{url}</a></body></html>"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site(url: &str) -> SiteUrl {
        SiteUrl::parse(url).unwrap()
    }

    fn no_files(_: &str) -> bool {
        false
    }

    fn published(site_url: &str, page: &str, link: &str) -> Option<String> {
        let site = site(site_url);
        Linker::new(&site, &no_files)
            .resolve(page, link)
            .map(|link| link.published)
    }

    fn rewrite(site: &SiteUrl, page: &str, html: &str) -> Result<(String, PageLinks)> {
        Linker::new(site, &no_files).rewrite(page, html)
    }

    #[test]
    fn site_links_get_the_prefix_and_keep_their_form() {
        let root = "https://example.com";
        let docs = "https://example.com/docs";
        for (site, link, expected) in [
            (root, "/about", "/about/"),
            (root, "/about?page=2#team", "/about/?page=2#team"),
            (
                root,
                "https://example.com/about",
                "https://example.com/about/",
            ),
            (docs, "/", "/docs/"),
            (docs, "/about", "/docs/about/"),
            (docs, "/css/site.css?id=1", "/docs/css/site.css?id=1"),
            (docs, "https://example.com", "https://example.com/docs/"),
            (
                docs,
                "//example.com/about",
                "https://example.com/docs/about/",
            ),
            (docs, "/docs/intro", "/docs/docs/intro/"),
        ] {
            assert_eq!(
                published(site, "/", link).as_deref(),
                Some(expected),
                "{link}"
            );
        }
    }

    #[test]
    fn relative_links_resolve_from_the_published_path() {
        let site = "https://example.com/docs";
        for (link, expected) in [
            ("other", "/docs/blog/post/other/"),
            ("../about", "/docs/blog/about/"),
            ("image.png", "/docs/blog/post/image.png"),
            ("./", "/docs/blog/post/"),
        ] {
            assert_eq!(
                published(site, "/blog/post/", link).as_deref(),
                Some(expected),
                "{link}"
            );
        }
    }

    #[test]
    fn absolutize_makes_every_site_link_absolute() {
        let html = r##"<a href="/about">A</a> <img src="photo.jpg"> <a href="#note">N</a> <a href="https://other.example/">O</a>"##;
        let site = site("https://example.com/docs");
        let output = Linker::new(&site, &no_files)
            .absolutize("/blog/post/", html)
            .unwrap();
        assert_eq!(
            output,
            r##"<a href="https://example.com/docs/about/">A</a> <img src="https://example.com/docs/blog/post/photo.jpg"> <a href="#note">N</a> <a href="https://other.example/">O</a>"##
        );
    }

    #[test]
    fn other_links_are_not_changed() {
        for link in [
            "",
            "#top",
            "?page=2",
            "https://other.example/about",
            "http://example.com/about",
            "https://example.com:8443/about",
            "mailto:me@example.com",
            "javascript:void(0)",
            "data:text/plain,hi",
            "tel:+123",
        ] {
            assert_eq!(published("https://example.com", "/", link), None, "{link}");
        }
    }

    #[test]
    fn rewrites_a_page_and_collects_its_links() {
        let html = r##"<html><head>
<link rel="stylesheet" href="/css/site.css">
<link rel="canonical" href="https://example.com/blog/post">
<meta property="og:url" content="https://example.com/blog/post">
<meta name="description" content="/not/a/link">
</head><body>
<a href="/about">About</a> <a href="#top">Top</a> <a href="https://laravel.com">Laravel</a>
<img src="/img/a.png" srcset="/img/a.png 1x, /img/a@2x.png 2x">
<video poster="/img/p.jpg"></video>
<form action="/search"></form>
</body></html>"##;
        let (output, links) =
            rewrite(&site("https://example.com/docs"), "/blog/post/", html).unwrap();
        for expected in [
            r#"href="/docs/css/site.css""#,
            r#"<link rel="canonical" href="https://example.com/docs/blog/post/">"#,
            r#"content="https://example.com/docs/blog/post/""#,
            r#"content="/not/a/link""#,
            r#"<a href="/docs/about/">"#,
            r##"<a href="#top">"##,
            r#"<a href="https://laravel.com">"#,
            r#"src="/docs/img/a.png""#,
            r#"srcset="/docs/img/a.png 1x, /docs/img/a@2x.png 2x""#,
            r#"poster="/docs/img/p.jpg""#,
            r#"action="/docs/search/""#,
        ] {
            assert!(output.contains(expected), "{expected}\n{output}");
        }
        assert_eq!(links.anchors, ["/about/"]);
        assert_eq!(
            links.fragments,
            [("/blog/post/".to_owned(), "top".to_owned())]
        );
        assert_eq!(
            links.resources,
            [
                "/css/site.css",
                "/blog/post/",
                "/blog/post/",
                "/img/a.png",
                "/img/a.png",
                "/img/a@2x.png",
                "/img/p.jpg",
            ]
        );
    }

    #[test]
    fn collects_ids_and_fragment_links() {
        let html = r##"<h2 id="intro">I</h2><a name="old"></a><a href="#intro">a</a> <a href="/guide#caf%C3%A9">b</a> <a href="#">c</a> <img id="pic" src="/x.png#y">"##;
        let (_, links) = rewrite(&site("https://example.com"), "/page/", html).unwrap();
        assert_eq!(
            links.ids,
            HashSet::from(["intro".to_owned(), "old".to_owned(), "pic".to_owned()])
        );
        assert_eq!(
            links.fragments,
            [
                ("/page/".to_owned(), "intro".to_owned()),
                ("/guide/".to_owned(), "caf\u{e9}".to_owned()),
            ]
        );
    }

    #[test]
    fn links_to_files_keep_their_path() {
        let site = site("https://example.com/docs");
        let is_file = |path: &str| matches!(path, "LICENSE" | "files/My Photo");
        let linker = Linker::new(&site, &is_file);
        let published = |link| linker.resolve("/", link).map(|link| link.published);
        assert_eq!(published("/LICENSE").as_deref(), Some("/docs/LICENSE"));
        assert_eq!(
            published("/files/My%20Photo").as_deref(),
            Some("/docs/files/My%20Photo")
        );
        assert_eq!(published("/about").as_deref(), Some("/docs/about/"));
    }

    #[test]
    fn a_relative_base_resolves_from_the_page_once() {
        let html = r##"<head><base href="sub/"></head><img src="a.png">"##;
        let (output, _) = rewrite(&site("https://example.com"), "/based/", html).unwrap();
        assert!(output.contains(r#"<base href="/based/sub/">"#), "{output}");
        assert!(
            output.contains(r#"<img src="/based/sub/a.png">"#),
            "{output}"
        );
    }

    #[test]
    fn relative_links_resolve_from_the_base_element() {
        let html = r##"<head><base href="/manual/"></head><img src="diagram.svg"><a href="#part">P</a><a href="intro">I</a>"##;
        let (output, links) = rewrite(&site("https://example.com/docs"), "/about/", html).unwrap();
        for expected in [
            r#"<base href="/docs/manual/">"#,
            r#"<img src="/docs/manual/diagram.svg">"#,
            r#"<a href="/docs/manual/intro/">"#,
        ] {
            assert!(output.contains(expected), "{expected}\n{output}");
        }
        assert_eq!(links.resources, ["/manual/diagram.svg"]);
        assert_eq!(
            links.fragments,
            [("/manual/".to_owned(), "part".to_owned())]
        );
    }

    #[test]
    fn a_root_site_only_gets_trailing_slashes() {
        let html = r#"<a href="/about">About</a><a href="/blog/">Blog</a>"#;
        let (output, _) = rewrite(&site("https://example.com"), "/", html).unwrap();
        assert_eq!(
            output,
            r#"<a href="/about/">About</a><a href="/blog/">Blog</a>"#
        );
    }

    #[test]
    fn redirect_pages_escape_the_location() {
        let page = redirect_page("/a?b=1&c=\"</script>");
        assert!(page.contains(r#"content="0; url=/a?b=1&amp;c=&quot;&lt;/script&gt;""#));
        assert!(
            page.contains(r#"<link rel="canonical" href="/a?b=1&amp;c=&quot;&lt;/script&gt;">"#)
        );
        assert!(
            page.contains(r#"new URL("/a?b=1&c=\"<\/script>", location.href)"#),
            "{page}"
        );
        assert_eq!(page.matches("</script>").count(), 1, "{page}");
    }

    #[test]
    fn detects_noindex_pages() {
        let site = site("https://example.com");
        let (_, links) = rewrite(
            &site,
            "/",
            r#"<meta name="Robots" content="NOINDEX, follow">"#,
        )
        .unwrap();
        assert!(links.noindex);
        let (_, links) =
            rewrite(&site, "/", r#"<meta name="description" content="noindex">"#).unwrap();
        assert!(!links.noindex);
    }
}
