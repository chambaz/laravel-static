//! Publish selected Laravel Rust routes and Markdown collections as static HTML.
mod build;
mod config;
mod content;
mod provider;

pub use build::*;
pub use config::*;
pub use content::*;
pub use provider::StaticSiteServiceProvider;

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct BuildError(pub String);
pub type Result<T> = std::result::Result<T, BuildError>;
impl From<std::io::Error> for BuildError {
    fn from(e: std::io::Error) -> Self {
        Self(e.to_string())
    }
}
pub(crate) fn err(message: impl Into<String>) -> BuildError {
    BuildError(message.into())
}
