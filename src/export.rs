//! Renders one route through the application router, without a network listener.
use crate::{BuildError, RenderFailure, Result, StaticSiteConfig, site::SiteUrl};
use axum::{
    body::{Body, to_bytes},
    extract::ConnectInfo,
    http::{Request, StatusCode, header},
};
use laravel::Application;
use std::net::SocketAddr;
use tower::ServiceExt;

/// Sends an anonymous `GET` request for `path` and returns the HTML body.
///
/// The response must have status 200 and the content type `text/html`.
pub(crate) async fn render(
    app: &Application,
    site: &SiteUrl,
    path: &str,
    config: &StaticSiteConfig,
) -> Result<String> {
    let failed = |reason| BuildError::Render {
        path: path.to_owned(),
        reason,
    };
    let request = Request::builder()
        .method("GET")
        .uri(format!("{}{path}", site.origin()))
        .header(header::ACCEPT, "text/html")
        .header(header::HOST, site.authority())
        .extension(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 0))))
        .body(Body::empty())
        .map_err(|e| failed(RenderFailure::Body(e.to_string())))?;
    let response = async {
        let response = app
            .clone()
            .into_router()
            .oneshot(request)
            .await
            .unwrap_or_else(|never| match never {});
        if response.status() != StatusCode::OK {
            return Err(RenderFailure::Status(response.status()));
        }
        let content_type = response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("");
        let media_type = content_type.split(';').next().unwrap_or("").trim();
        if !media_type.eq_ignore_ascii_case("text/html") {
            return Err(RenderFailure::ContentType(content_type.to_owned()));
        }
        let body = to_bytes(response.into_body(), config.max_body)
            .await
            .map_err(|e| RenderFailure::Body(e.to_string()))?;
        String::from_utf8(body.into()).map_err(|_| RenderFailure::InvalidUtf8)
    };
    tokio::time::timeout(config.timeout, response)
        .await
        .unwrap_or(Err(RenderFailure::Timeout(config.timeout)))
        .map_err(failed)
}
