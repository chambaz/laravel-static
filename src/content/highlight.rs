//! Syntax highlighting of code blocks with the grammars and themes of VS Code.
use crate::{BuildError, Result};
use giallo::{HighlightOptions, HtmlRenderer, Registry, RenderOptions, ThemeVariant};
use std::sync::OnceLock;

/// The syntax highlighting of fenced code blocks in Markdown.
///
/// The colors are written as inline styles, so no style sheet is needed. With
/// [`Self::light_dark`], each color uses the CSS function `light-dark()`, which follows the
/// `color-scheme` of the page. Set it with `<meta name="color-scheme" content="light dark">` to
/// follow the system, or with the CSS property `color-scheme` for a theme switch. Without a
/// `color-scheme`, the light theme is used.
///
/// Theme names are the names of the [Shiki themes](https://shiki.style/themes), such as
/// `github-light` and `github-dark`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Highlighting {
    light: String,
    dark: Option<String>,
}

impl Highlighting {
    /// Uses one theme.
    pub fn theme(name: impl Into<String>) -> Self {
        Self {
            light: name.into(),
            dark: None,
        }
    }

    /// Uses one theme for a light color scheme and one for a dark color scheme.
    pub fn light_dark(light: impl Into<String>, dark: impl Into<String>) -> Self {
        Self {
            light: light.into(),
            dark: Some(dark.into()),
        }
    }

    pub(crate) fn validate(&self) -> Result<()> {
        let registry = registry().map_err(BuildError::config)?;
        for theme in [Some(&self.light), self.dark.as_ref()]
            .into_iter()
            .flatten()
        {
            if !registry.contains_theme(theme) {
                return Err(BuildError::config(format!(
                    "unknown syntax highlighting theme {theme}"
                )));
            }
        }
        Ok(())
    }

    /// Returns the highlighted HTML of a code block. An unknown language is shown as plain text.
    pub(crate) fn render(&self, code: &str, language: &str) -> Result<String> {
        let registry = registry().map_err(BuildError::config)?;
        let theme = match &self.dark {
            None => ThemeVariant::Single(self.light.as_str()),
            Some(dark) => ThemeVariant::Dual {
                light: self.light.as_str(),
                dark: dark.as_str(),
            },
        };
        let language = if language.is_empty() {
            "plain"
        } else {
            language
        };
        let options = HighlightOptions::new(language, theme).fallback_to_plain(true);
        let highlighted = registry
            .highlight(code, &options)
            .map_err(|e| BuildError::other(format!("syntax highlighting: {e}")))?;
        // Code blocks inherit the color scheme of the page, so a theme switch also applies to them.
        let renderer = HtmlRenderer {
            add_color_scheme: false,
            ..HtmlRenderer::default()
        };
        Ok(renderer.render(&highlighted, &RenderOptions::default()))
    }
}

/// The built-in grammars and themes. They are loaded on first use.
fn registry() -> std::result::Result<&'static Registry, String> {
    static REGISTRY: OnceLock<std::result::Result<Registry, String>> = OnceLock::new();
    REGISTRY
        .get_or_init(|| {
            // The built-in grammars refer to some grammars that the set does not have, and Giallo
            // logs a warning for each when it links them. They do not affect the result, so they
            // are not shown. The registry is linked when it is loaded.
            let silent = tracing::subscriber::NoSubscriber::default();
            tracing::subscriber::with_default(silent, Registry::builtin).map_err(|e| e.to_string())
        })
        .as_ref()
        .map_err(|e| format!("the syntax highlighting data could not be loaded: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highlights_with_inline_styles() {
        let html = Highlighting::theme("github-dark")
            .render("fn main() {}\n", "rust")
            .unwrap();
        assert!(html.starts_with("<pre"), "{html}");
        assert!(html.contains("style=") && html.contains("main"), "{html}");
    }

    #[test]
    fn light_and_dark_themes_use_light_dark() {
        let html = Highlighting::light_dark("github-light", "github-dark")
            .render("let x = 1;", "js")
            .unwrap();
        assert!(html.contains("light-dark("), "{html}");
        assert!(
            !html.contains("color-scheme"),
            "the page sets the color scheme: {html}"
        );
    }

    #[test]
    fn unknown_languages_are_plain_text_and_escaped() {
        let html = Highlighting::theme("github-dark")
            .render("<b>&</b>", "no-such-language")
            .unwrap();
        assert!(html.contains("&lt;b&gt;&amp;&lt;/b&gt;"), "{html}");
        let html = Highlighting::theme("github-dark").render("x", "").unwrap();
        assert!(html.contains('x'));
    }

    #[test]
    fn unknown_themes_are_a_configuration_error() {
        assert!(Highlighting::theme("github-dark").validate().is_ok());
        let error = Highlighting::light_dark("github-light", "nope")
            .validate()
            .unwrap_err();
        assert!(error.to_string().contains("nope"), "{error}");
    }
}
