//! Markdown to HTML conversion.
use super::Highlighting;
use crate::Result;
use laravel::str::Str;
use pulldown_cmark::{CodeBlockKind, CowStr, Event, Options, Parser, Tag, TagEnd, html};
use serde::Serialize;
use std::collections::HashSet;

/// The reading speed for the reading time, in words per minute.
const WORDS_PER_MINUTE: usize = 200;

/// A heading of a Markdown document, for a table of contents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct Heading {
    /// The heading level, from 1 to 6.
    pub level: u8,
    /// The `id` attribute of the heading, for a link such as `#install`.
    pub id: String,
    /// The text of the heading.
    pub title: String,
}

/// The result of a Markdown conversion.
#[derive(Debug, Default)]
pub(crate) struct Document {
    pub html: String,
    pub headings: Vec<Heading>,
    /// The number of words, without code blocks.
    pub words: usize,
}

impl Document {
    /// The reading time in minutes, rounded up.
    pub(crate) fn reading_time(&self) -> usize {
        self.words.div_ceil(WORDS_PER_MINUTE)
    }
}

/// Options for a Markdown conversion.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Markdown<'a> {
    /// Keeps raw HTML. Otherwise raw HTML is escaped.
    pub raw_html: bool,
    /// Writes typographic quotes, dashes and ellipses: `'` becomes `’`, and `--` becomes `–`.
    pub smart_punctuation: bool,
    pub highlighting: Option<&'a Highlighting>,
}

impl Markdown<'_> {
    /// Converts Markdown to HTML.
    ///
    /// Each heading gets an `id` from its text, unless it has one, such as `## Install {#setup}`.
    /// Links and images with a scheme other than `http`, `https` or `mailto` point to `#`.
    pub(crate) fn render(&self, markdown: &str) -> Result<Document> {
        let mut options = Options::ENABLE_TABLES
            | Options::ENABLE_STRIKETHROUGH
            | Options::ENABLE_TASKLISTS
            | Options::ENABLE_FOOTNOTES
            | Options::ENABLE_HEADING_ATTRIBUTES;
        options.set(Options::ENABLE_SMART_PUNCTUATION, self.smart_punctuation);
        let mut events = Parser::new_ext(markdown, options).map(|event| self.sanitize(event));
        let mut document = Document::default();
        let mut ids = HashSet::new();
        let mut output = Vec::new();
        let mut in_code = false;
        while let Some(event) = events.next() {
            match event {
                Event::Start(Tag::Heading {
                    level,
                    id,
                    classes,
                    attrs,
                }) => {
                    let mut title = String::new();
                    let mut inner = Vec::new();
                    for event in events.by_ref() {
                        match &event {
                            Event::End(TagEnd::Heading(_)) => break,
                            Event::Text(text) | Event::Code(text) => title.push_str(text),
                            _ => {}
                        }
                        inner.push(event);
                    }
                    document.words += count_words(&title);
                    let id = match id {
                        Some(id) => id.to_string(),
                        None => unique_id(&title.slug(), &ids),
                    };
                    ids.insert(id.clone());
                    document.headings.push(Heading {
                        level: level as u8,
                        id: id.clone(),
                        title,
                    });
                    output.push(Event::Start(Tag::Heading {
                        level,
                        id: Some(id.into()),
                        classes,
                        attrs,
                    }));
                    output.extend(inner);
                    output.push(Event::End(TagEnd::Heading(level)));
                }
                Event::Start(Tag::CodeBlock(kind)) => match self.highlighting {
                    Some(highlighting) => {
                        let language = match &kind {
                            CodeBlockKind::Fenced(info) => {
                                info.split([',', ' ']).next().unwrap_or("").to_owned()
                            }
                            CodeBlockKind::Indented => String::new(),
                        };
                        let mut code = String::new();
                        for event in events.by_ref() {
                            match event {
                                Event::End(TagEnd::CodeBlock) => break,
                                Event::Text(text) => code.push_str(&text),
                                _ => {}
                            }
                        }
                        let html = highlighting.render(&code, &language)?;
                        output.push(Event::Html(html.into()));
                    }
                    None => {
                        in_code = true;
                        output.push(Event::Start(Tag::CodeBlock(kind)));
                    }
                },
                Event::End(TagEnd::CodeBlock) => {
                    in_code = false;
                    output.push(event);
                }
                Event::Text(ref text) => {
                    if !in_code {
                        document.words += count_words(text);
                    }
                    output.push(event);
                }
                event => output.push(event),
            }
        }
        html::push_html(&mut document.html, output.into_iter());
        Ok(document)
    }

    /// Escapes raw HTML unless it is allowed, and replaces unsafe link and image URLs.
    fn sanitize<'a>(&self, event: Event<'a>) -> Event<'a> {
        match event {
            Event::Html(text) | Event::InlineHtml(text) if !self.raw_html => Event::Text(text),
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
        }
    }
}

/// Returns `id`, or `id-1`, `id-2` and so on if it is in use. An empty `id` becomes `section`.
fn unique_id(id: &str, used: &HashSet<String>) -> String {
    let base = if id.is_empty() { "section" } else { id };
    (0..)
        .map(|n| match n {
            0 => base.to_owned(),
            n => format!("{base}-{n}"),
        })
        .find(|candidate| !used.contains(candidate))
        .unwrap_or_default()
}

fn count_words(text: &str) -> usize {
    text.split_whitespace().count()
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

    fn render(markdown: &str) -> Document {
        Markdown::default().render(markdown).unwrap()
    }

    #[test]
    fn renders_the_supported_extensions() {
        let html =
            render("| a |\n|---|\n| b |\n\n~~gone~~\n\n- [x] done\n\nNote[^1]\n\n[^1]: Text").html;
        for expected in ["<table>", "<del>gone</del>", "checkbox", "footnote"] {
            assert!(html.contains(expected), "{expected}: {html}");
        }
    }

    #[test]
    fn escapes_raw_html_by_default() {
        let source = "<div>block</div>\n\nInline <script>bad()</script>";
        let escaped = render(source).html;
        assert!(!escaped.contains("<script>") && !escaped.contains("<div>"));
        assert!(escaped.contains("&lt;script&gt;"));
        let trusted = Markdown {
            raw_html: true,
            ..Markdown::default()
        };
        let trusted = trusted.render(source).unwrap().html;
        assert!(trusted.contains("<script>") && trusted.contains("<div>"));
    }

    #[test]
    fn neutralizes_unsafe_link_and_image_urls() {
        let html = render(
            "[a](javascript:alert(1)) [b](JavaScript:x) ![c](data:text/html,x) [d](vbscript:x)",
        )
        .html;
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

    #[test]
    fn headings_get_unique_ids_and_form_a_table_of_contents() {
        let document = render(
            "# Hello World\n\n## Install `cargo`\n\n## Install cargo\n\n### Custom {#mine}\n\n## !!!",
        );
        let ids: Vec<_> = document.headings.iter().map(|h| h.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "hello-world",
                "install-cargo",
                "install-cargo-1",
                "mine",
                "section"
            ]
        );
        assert_eq!(document.headings[1].title, "Install cargo");
        assert_eq!(document.headings[3].level, 3);
        assert!(
            document.html.contains(r#"<h2 id="install-cargo-1">"#),
            "{}",
            document.html
        );
    }

    #[test]
    fn counts_words_without_code_blocks() {
        let document = render("# Two words\n\nThree more words.\n\n```\nnot counted at all\n```\n");
        assert_eq!(document.words, 5);
        assert_eq!(document.reading_time(), 1);
        assert_eq!(render("").reading_time(), 0);
        let long = "word ".repeat(401);
        assert_eq!(render(&long).reading_time(), 3);
    }

    #[test]
    fn smart_punctuation_is_optional() {
        let source = "It's \"quoted\" -- and more...";
        assert!(render(source).html.contains("It's"));
        let smart = Markdown {
            smart_punctuation: true,
            ..Markdown::default()
        };
        let html = smart.render(source).unwrap().html;
        assert!(
            html.contains("It\u{2019}s \u{201c}quoted\u{201d} \u{2013} and more\u{2026}"),
            "{html}"
        );
    }

    #[test]
    fn highlights_fenced_code_blocks_when_enabled() {
        let source = "```rust,linenos\nfn main() {}\n```\n\n```\n<b>\n```";
        let plain = render(source).html;
        assert!(
            plain.contains(r#"<code class="language-rust,linenos">"#),
            "{plain}"
        );
        let theme = Highlighting::theme("github-dark");
        let markdown = Markdown {
            highlighting: Some(&theme),
            ..Markdown::default()
        };
        let highlighted = markdown.render(source).unwrap().html;
        assert_eq!(highlighted.matches("<pre").count(), 2, "{highlighted}");
        assert!(highlighted.contains("style="), "{highlighted}");
        assert!(highlighted.contains("&lt;b&gt;"), "{highlighted}");
    }
}
