//! Publish selected Laravel Rust routes and Markdown collections as static HTML.
//!
//! Register [`RussetServiceProvider`], select routes and collections in
//! [`RussetConfig`], then run the `russet:build` command. Each page is rendered through the
//! application router, so handlers, middleware and views behave as they do on a server.
mod build;
mod config;
mod console;
mod content;
mod dev;
mod error;
mod export;
mod feed;
mod links;
mod paths;
mod plan;
mod provider;
mod publish;
mod site;
mod taxonomy;

pub use build::{
    BrokenLink, BuildContext, BuildOptions, BuildReport, BuildService, BuildStage, BuildTask,
};
pub use config::{MarkdownCollection, RussetConfig};
pub use content::{ContentEntry, ContentRepository, Heading, Highlighting, Metadata};
pub use error::{BuildError, RenderFailure, Result};
pub use feed::Feed;
pub use plan::{ExportSource, ExportTarget, RouteProvider};
pub use provider::RussetServiceProvider;
pub use taxonomy::{Taxonomy, Term, TermLink};
