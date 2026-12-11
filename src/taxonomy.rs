//! Taxonomies: pages that group the entries of a collection by the values of a front matter
//! field, such as one page for each tag.
use crate::{
    BuildError, Result,
    paths::{encode_segment, valid_slug, validate_url_path},
};
use serde::Serialize;

/// A taxonomy of a collection: a front matter field whose values are terms, such as `tags`.
///
/// The taxonomy publishes a list of its terms, such as `/tags/`, and one page for each term,
/// such as `/tags/rust/`. A term page lists the entries with the term, newest first, and has
/// pages of the same size as the listing of the collection.
///
/// ```ignore
/// MarkdownCollection::new("blog")
///     .taxonomy("tags")
///     .taxonomy(Taxonomy::new("categories").path("/topics/").views("blog.topics", "blog.topic"))
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Taxonomy {
    pub(crate) name: String,
    pub(crate) path: String,
    pub(crate) list_view: String,
    pub(crate) term_view: String,
}

impl Taxonomy {
    /// A taxonomy of the front matter field `name`, such as `tags`. The field must be a list of
    /// strings. The pages are at `/<name>/`, with the views `russet::taxonomy` and
    /// `russet::term`.
    pub fn new(name: impl Into<String>) -> Self {
        let name = name.into();
        Self {
            path: format!("/{name}/"),
            name,
            list_view: "russet::taxonomy".into(),
            term_view: "russet::term".into(),
        }
    }

    /// Sets the URL path of the list of terms, such as `/topics/`. Term pages are below it.
    pub fn path(mut self, path: impl Into<String>) -> Self {
        self.path = path.into();
        self
    }

    /// Sets the view of the list of terms, and the view of a term page.
    pub fn views(mut self, list: impl Into<String>, term: impl Into<String>) -> Self {
        self.list_view = list.into();
        self.term_view = term.into();
        self
    }

    /// The URL path of page `page` of the term with the URL segment `slug`, such as
    /// `/tags/rust/` or `/tags/rust/page/2/`.
    pub(crate) fn term_path(&self, slug: &str, page: usize) -> String {
        let term = format!("{}{}/", self.path, encode_segment(slug));
        match page {
            1 => term,
            page => format!("{term}page/{page}/"),
        }
    }

    pub(crate) fn validate(&self, collection: &str) -> Result<()> {
        if !valid_slug(&self.name) {
            return Err(BuildError::config(format!(
                "invalid taxonomy name {:?} in collection {collection}",
                self.name
            )));
        }
        validate_url_path(&self.path)?;
        if !self.path.ends_with('/') {
            return Err(BuildError::config(format!(
                "taxonomy path {} of collection {collection} must end in /",
                self.path
            )));
        }
        Ok(())
    }
}

impl From<&str> for Taxonomy {
    /// A taxonomy of the field, with the default path and views.
    fn from(name: &str) -> Self {
        Self::new(name)
    }
}

impl From<String> for Taxonomy {
    /// A taxonomy of the field, with the default path and views.
    fn from(name: String) -> Self {
        Self::new(name)
    }
}

/// One term of a taxonomy, such as the tag `Laravel Rust`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct Term {
    /// The term as the front matter writes it, such as `Laravel Rust`.
    pub name: String,
    /// The URL segment of the term, such as `laravel-rust`.
    pub slug: String,
    /// The URL path of the term page, such as `/tags/laravel-rust/`.
    pub permalink: String,
    /// The number of entries with the term.
    pub count: usize,
}

/// A term of one entry, with the URL of its page. Views read it from `page.terms`, such as
/// `page.terms.tags`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct TermLink {
    /// The term as the front matter writes it, such as `Laravel Rust`.
    pub name: String,
    /// The URL segment of the term, such as `laravel-rust`.
    pub slug: String,
    /// The URL path of the term page, such as `/tags/laravel-rust/`.
    pub permalink: String,
}

impl Taxonomy {
    /// The links of the terms `names`, in their order, without repeats of one URL segment.
    pub(crate) fn links(&self, names: &[String]) -> Result<Vec<TermLink>> {
        let mut links: Vec<TermLink> = Vec::with_capacity(names.len());
        for name in names {
            let slug = term_slug(name);
            if let Some(link) = links.iter().find(|link| link.slug == slug) {
                if &link.name != name {
                    return Err(spellings(self, &link.name, name, &link.permalink));
                }
                continue;
            }
            let permalink = self.term_path(&slug, 1);
            validate_url_path(&permalink)?;
            links.push(TermLink {
                name: name.clone(),
                slug,
                permalink,
            });
        }
        Ok(links)
    }
}

/// The error for two spellings of one term, such as `Rust` and `rust`.
pub(crate) fn spellings(taxonomy: &Taxonomy, first: &str, second: &str, path: &str) -> BuildError {
    BuildError::Other(format!(
        "the terms {first:?} and {second:?} of {} have the same URL {path}; use one spelling",
        taxonomy.name
    ))
}

/// The URL segment of a term: lowercase, with `-` for each run of white space. `Laravel Rust`
/// becomes `laravel-rust`.
pub(crate) fn term_slug(term: &str) -> String {
    term.split_whitespace()
        .collect::<Vec<_>>()
        .join("-")
        .to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terms_become_lowercase_url_segments() {
        assert_eq!(term_slug("Laravel Rust"), "laravel-rust");
        assert_eq!(term_slug("  C++\tTips "), "c++-tips");
        assert_eq!(term_slug("Café"), "café");
    }

    #[test]
    fn term_paths_are_below_the_taxonomy() {
        let tags = Taxonomy::new("tags");
        assert_eq!(tags.term_path("rust", 1), "/tags/rust/");
        assert_eq!(tags.term_path("rust", 2), "/tags/rust/page/2/");
        assert_eq!(
            Taxonomy::new("tags").path("/topics/").term_path("café", 1),
            "/topics/caf%C3%A9/"
        );
    }

    #[test]
    fn links_keep_the_order_and_drop_repeats() {
        let names = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let tags = Taxonomy::new("tags");
        let links = tags.links(&names(&["Rust", "Axum", "Rust"])).unwrap();
        let paths: Vec<_> = links.iter().map(|l| l.permalink.as_str()).collect();
        assert_eq!(paths, ["/tags/rust/", "/tags/axum/"]);
        let error = tags.links(&names(&["Rust", "rust"])).unwrap_err();
        assert!(error.to_string().contains("/tags/rust/"), "{error}");
        assert!(tags.links(&names(&["a/b"])).is_err());
    }

    #[test]
    fn invalid_taxonomies_are_rejected() {
        assert!(Taxonomy::new("tags").validate("blog").is_ok());
        assert!(Taxonomy::new("a b").validate("blog").is_err());
        assert!(
            Taxonomy::new("tags")
                .path("/tags")
                .validate("blog")
                .is_err()
        );
        assert!(
            Taxonomy::new("tags")
                .path("tags/")
                .validate("blog")
                .is_err()
        );
    }
}
