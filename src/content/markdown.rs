//! Markdown to HTML conversion.
use pulldown_cmark::{CowStr, Event, Options, Parser, Tag, html};

/// Converts Markdown to HTML.
///
/// Raw HTML is escaped unless `raw_html` is true. Links and images with a scheme other than
/// `http`, `https` or `mailto` point to `#`.
pub(super) fn render(markdown: &str, raw_html: bool) -> String {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES;
    let events = Parser::new_ext(markdown, options).map(|event| match event {
        Event::Html(text) | Event::InlineHtml(text) if !raw_html => Event::Text(text),
        Event::Start(Tag::Link {
            link_type,
            dest_url,
            title,
            id,
        }) => Event::Start(Tag::Link {
            link_type,
            dest_url: safe_url(dest_url),
            title,
            id,
        }),
        Event::Start(Tag::Image {
            link_type,
            dest_url,
            title,
            id,
        }) => Event::Start(Tag::Image {
            link_type,
            dest_url: safe_url(dest_url),
            title,
            id,
        }),
        other => other,
    });
    let mut output = String::new();
    html::push_html(&mut output, events);
    output
}

fn safe_url(url: CowStr<'_>) -> CowStr<'_> {
    if is_safe_url(&url) { url } else { "#".into() }
}

/// Returns false for a URL with a scheme that a browser can execute, such as `javascript:`.
fn is_safe_url(url: &str) -> bool {
    let cleaned: String = url
        .chars()
        .filter(|c| !c.is_ascii_control() && !c.is_whitespace())
        .collect();
    match cleaned.split_once(':') {
        Some((scheme, _)) if !scheme.contains('/') => matches!(
            scheme.to_ascii_lowercase().as_str(),
            "http" | "https" | "mailto"
        ),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_the_supported_extensions() {
        let html = render(
            "| a |\n|---|\n| b |\n\n~~gone~~\n\n- [x] done\n\nNote[^1]\n\n[^1]: Text",
            false,
        );
        for expected in ["<table>", "<del>gone</del>", "checkbox", "footnote"] {
            assert!(html.contains(expected), "{expected}: {html}");
        }
    }

    #[test]
    fn escapes_raw_html_by_default() {
        let source = "<div>block</div>\n\nInline <script>bad()</script>";
        let escaped = render(source, false);
        assert!(!escaped.contains("<script>") && !escaped.contains("<div>"));
        assert!(escaped.contains("&lt;script&gt;"));
        let trusted = render(source, true);
        assert!(trusted.contains("<script>") && trusted.contains("<div>"));
    }

    #[test]
    fn neutralizes_unsafe_link_and_image_urls() {
        let html = render(
            "[a](javascript:alert(1)) [b](JavaScript:x) ![c](data:text/html,x) [d](vbscript:x)",
            false,
        );
        assert_eq!(html.matches("href=\"#\"").count(), 3, "{html}");
        assert!(html.contains("src=\"#\""), "{html}");
    }

    #[test]
    fn keeps_safe_urls() {
        for url in [
            "https://example.com",
            "http://example.com:8080/a",
            "mailto:me@example.com",
            "/blog/post/",
            "../relative",
            "#anchor",
            "/path/with:colon",
        ] {
            assert!(is_safe_url(url), "{url}");
        }
    }
}
