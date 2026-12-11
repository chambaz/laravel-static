use axum::http::StatusCode;
use std::{io, path::PathBuf, time::Duration};

/// The result type of every Laravel Static operation.
pub type Result<T> = std::result::Result<T, BuildError>;

/// An error that stops a build, a check or a preview.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum BuildError {
    /// The static site configuration or `APP_URL` is not valid.
    #[error("invalid configuration: {0}")]
    Config(String),
    /// A URL path or an output path is not safe to export.
    #[error("invalid export path: {0}")]
    InvalidPath(String),
    /// A content file could not be read, parsed or validated.
    #[error("{}: {message}", path.display())]
    Content { path: PathBuf, message: String },
    /// Two sources write the same output file, or a file and a directory share a name.
    #[error(
        "output collision: {} ({origin}) with {} ({existing_origin})",
        path.display(),
        existing_path.display()
    )]
    Collision {
        path: PathBuf,
        origin: String,
        existing_path: PathBuf,
        existing_origin: String,
    },
    /// A route did not return a page that can be published.
    #[error(
        "failed to render {path}{}: {reason}",
        linked_from.as_ref().map(|page| format!(" (linked from {page})")).unwrap_or_default()
    )]
    Render {
        path: String,
        /// The page whose link a crawl followed to find this path.
        linked_from: Option<String>,
        reason: RenderFailure,
    },
    /// A symbolic link was found where only regular files and directories are allowed.
    #[error("symlink not allowed: {}", .0.display())]
    Symlink(PathBuf),
    /// An asset directory contains a hidden file.
    #[error("hidden asset not allowed: {}", .0.display())]
    HiddenAsset(PathBuf),
    /// Another build holds the lock for the same output directory.
    #[error("another build is running for {}", .0.display())]
    Locked(PathBuf),
    /// The output directory has content that Laravel Static did not generate.
    #[error("refusing to replace unmanaged output directory {}", .0.display())]
    UnmanagedOutput(PathBuf),
    /// Pages link to paths that are not in the output, and the configuration does not allow it.
    #[error("{} broken links, such as {} on {}", .0.len(), .0[0].path, .0[0].linked_from)]
    BrokenLinks(Vec<crate::BrokenLink>),
    /// A registered build task failed.
    #[error("build task {name} failed: {error}")]
    Task {
        name: String,
        #[source]
        error: Box<BuildError>,
    },
    /// The new output could not replace the previous output.
    #[error("publication failed: {0}")]
    Publish(String),
    /// The application failed to boot.
    #[error("application error: {0}")]
    Application(String),
    /// A file operation failed.
    #[error("{}: {error}", path.display())]
    File {
        path: PathBuf,
        #[source]
        error: io::Error,
    },
    #[error(transparent)]
    Io(#[from] io::Error),
    /// An error from a route provider or a build task.
    #[error("{0}")]
    Other(String),
}

impl BuildError {
    /// Creates an error from a message, for use in route providers and build tasks.
    pub fn other(message: impl Into<String>) -> Self {
        Self::Other(message.into())
    }

    pub(crate) fn config(message: impl Into<String>) -> Self {
        Self::Config(message.into())
    }

    pub(crate) fn content(path: impl Into<PathBuf>, message: impl ToString) -> Self {
        Self::Content {
            path: path.into(),
            message: message.to_string(),
        }
    }

    pub(crate) fn file(path: impl Into<PathBuf>, error: io::Error) -> Self {
        Self::File {
            path: path.into(),
            error,
        }
    }
}

/// The reason a route could not be published.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum RenderFailure {
    #[error("HTTP {0}, expected 200 OK")]
    Status(StatusCode),
    #[error("expected text/html, received {}", if .0.is_empty() { "no content type" } else { .0 })]
    ContentType(String),
    #[error("request timeout after {0:?}")]
    Timeout(Duration),
    #[error("response body: {0}")]
    Body(String),
    #[error("response is not valid UTF-8")]
    InvalidUtf8,
}
